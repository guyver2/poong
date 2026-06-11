use crate::config::{
    BALL_RADIUS, BALL_SPEED, PADDLE_HALF_FRAC, PADDLE_MAX_DEFLECT, PADDLE_SPEED,
    PADDLE_THICKNESS_FRAC,
};
use crate::game::player::{Ball, Player};
use crate::game::polygon::{project_point_segment, reflect_velocity, Polygon, Vec2};
use rand::Rng;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct GoalEvent {
    pub ball_index: usize,
    pub scorer_id: Uuid,
    pub defender_id: Uuid,
}

pub struct PhysicsResult {
    pub goals: Vec<GoalEvent>,
}

pub fn tick_players(players: &mut [Player], polygon: &Polygon) {
    for player in players.iter_mut() {
        if !player.connected {
            continue;
        }
        let edge_len = polygon.edge_length(player.edge);
        if edge_len < 1e-6 {
            continue;
        }
        let dt = PADDLE_SPEED / edge_len;
        let min_t = PADDLE_HALF_FRAC;
        let max_t = 1.0 - PADDLE_HALF_FRAC;
        player.paddle_t = (player.paddle_t + player.input as f64 * dt).clamp(min_t, max_t);
    }
}

pub fn tick_balls(
    balls: &mut [Ball],
    players: &[Player],
    polygon: &Polygon,
    active_edges: usize,
) -> PhysicsResult {
    let mut goals = Vec::new();
    let mut prevs = Vec::with_capacity(balls.len());

    for ball in balls.iter_mut() {
        prevs.push(Vec2::new(ball.x, ball.y));
        ball.x += ball.vx;
        ball.y += ball.vy;
    }

    for i in 0..balls.len() {
        let prev = prevs[i];
        let pos = Vec2::new(balls[i].x, balls[i].y);
        let owner_id = balls[i].owner_id;

        // The only way a ball leaves the arena is by crossing an opponent's open
        // gap: that is a goal. Everything else is a solid surface.
        let mut scored = false;
        for edge in 0..active_edges {
            let Some(defender) = players.iter().find(|p| p.edge == edge && p.connected) else {
                continue;
            };
            if defender.id == owner_id {
                continue;
            }
            if crossed_edge_goal(prev, pos, polygon, edge, defender.paddle_t) {
                goals.push(GoalEvent {
                    ball_index: i,
                    scorer_id: owner_id,
                    defender_id: defender.id,
                });
                scored = true;
                break;
            }
        }
        if scored {
            continue;
        }

        // Resolve solid surfaces. Two passes settle corner cases where bouncing
        // off one edge pushes the ball into a neighbouring edge.
        for _ in 0..2 {
            for edge in 0..polygon.sides {
                if edge >= active_edges {
                    collide_wall(&mut balls[i], polygon, edge);
                    continue;
                }

                let Some(defender) = players.iter().find(|p| p.edge == edge && p.connected) else {
                    // Active slot without a live defender: keep it solid.
                    collide_wall(&mut balls[i], polygon, edge);
                    continue;
                };

                let e = &polygon.edges[edge];
                let p = Vec2::new(balls[i].x, balls[i].y);
                let closest = project_point_segment(p, e.a, e.b);
                let t = edge_t(e, closest);

                if paddle_blocks(edge, polygon, defender.paddle_t, t) {
                    if collide_paddle(
                        &mut balls[i],
                        polygon,
                        edge,
                        defender.paddle_t,
                        defender.prev_paddle_t,
                        prev,
                    ) {
                        balls[i].owner_id = defender.id;
                    } else {
                        // Within the paddle's span but not a clean face hit: keep
                        // the ball contained on the arena side of the edge.
                        collide_wall(&mut balls[i], polygon, edge);
                    }
                } else if defender.id == owner_id {
                    // A ball cannot score on its owner's own goal, so that open gap
                    // behaves like a wall and the ball stays in play.
                    collide_wall(&mut balls[i], polygon, edge);
                }
                // Otherwise this is an opponent's open gap: let the ball pass so it
                // can be counted as a goal (handled above on the crossing tick).
            }
        }

        // Final safety net: a ball must never be left outside the arena.
        let pos = Vec2::new(balls[i].x, balls[i].y);
        if !polygon.contains(pos) {
            let clamped = polygon.clamp_inside(pos, BALL_RADIUS);
            balls[i].x = clamped.x;
            balls[i].y = clamped.y;
        }

        normalize_ball_speed(&mut balls[i]);
    }

    PhysicsResult { goals }
}

fn edge_t(e: &crate::game::polygon::Edge, point: Vec2) -> f64 {
    let ab = e.b.sub(e.a);
    let len_sq = ab.dot(ab);
    if len_sq < 1e-12 {
        return 0.5;
    }
    (point.sub(e.a).dot(ab) / len_sq).clamp(0.0, 1.0)
}

fn paddle_half_width(edge_len: f64) -> f64 {
    edge_len * PADDLE_HALF_FRAC
}

fn paddle_thickness(edge_len: f64) -> f64 {
    edge_len * PADDLE_THICKNESS_FRAC
}

fn paddle_blocks(edge: usize, polygon: &Polygon, paddle_t: f64, t: f64) -> bool {
    let edge_len = polygon.edge_length(edge);
    if edge_len < 1e-6 {
        return true;
    }
    let half_frac = PADDLE_HALF_FRAC;
    (t - paddle_t).abs() <= half_frac + BALL_RADIUS / edge_len
}

fn crossed_edge_goal(
    prev: Vec2,
    curr: Vec2,
    polygon: &Polygon,
    edge: usize,
    paddle_t: f64,
) -> bool {
    let e = &polygon.edges[edge];
    // Signed distance to the edge line along the inward normal (+ = inside arena).
    let prev_d = prev.sub(e.a).dot(e.inward);
    let curr_d = curr.sub(e.a).dot(e.inward);

    // The ball must end up on the outside of the edge line...
    if curr_d >= 0.0 {
        return false;
    }
    // ...and either have crossed this tick or still be travelling outward.
    if prev_d < 0.0 && curr_d >= prev_d {
        return false;
    }

    let crossing = segment_edge_intersection(prev, curr, e.a, e.b);
    let t = edge_t(e, crossing);
    !paddle_blocks(edge, polygon, paddle_t, t)
}

fn segment_edge_intersection(p0: Vec2, p1: Vec2, ea: Vec2, eb: Vec2) -> Vec2 {
    let d = p1.sub(p0);
    let edge = eb.sub(ea);
    let denom = d.x * edge.y - d.y * edge.x;
    if denom.abs() < 1e-12 {
        return project_point_segment(p1, ea, eb);
    }
    let t = ((ea.x - p0.x) * edge.y - (ea.y - p0.y) * edge.x) / denom;
    let u = ((ea.x - p0.x) * d.y - (ea.y - p0.y) * d.x) / denom;
    if t >= 0.0 && t <= 1.0 && u >= 0.0 && u <= 1.0 {
        return p0.add(d.scale(t));
    }
    project_point_segment(p1, ea, eb)
}

/// Solid wall for a convex arena edge.
///
/// The arena is convex, so the inward normal half-plane of each edge fully
/// describes the inside for that edge. The ball is kept on the inside (its
/// centre at least `BALL_RADIUS` from the edge line) and is only reflected when
/// it is actually driving into the wall — never when it is moving away or
/// grazing past, so a ball is never hit "from behind".
fn collide_wall(ball: &mut Ball, polygon: &Polygon, edge: usize) {
    let e = &polygon.edges[edge];
    let p = Vec2::new(ball.x, ball.y);
    let v = Vec2::new(ball.vx, ball.vy);

    // Signed distance to the edge line along the inward normal (+ = inside).
    let d = p.sub(e.a).dot(e.inward);
    if d >= BALL_RADIUS {
        return;
    }

    let approaching = v.dot(e.inward) < 0.0;
    if approaching {
        // Hitting the wall head-on: push out to the contact distance and bounce.
        let push = BALL_RADIUS - d;
        ball.x = p.x + e.inward.x * push;
        ball.y = p.y + e.inward.y * push;
        let rv = reflect_velocity(v, e.inward);
        ball.vx = rv.x;
        ball.vy = rv.y;
    } else if d < 0.0 {
        // Already past the line but recovering inward: just nudge it back inside.
        let push = BALL_RADIUS - d;
        ball.x = p.x + e.inward.x * push;
        ball.y = p.y + e.inward.y * push;
    }
}

fn normalize_ball_speed(ball: &mut Ball) {
    let speed_sq = ball.vx * ball.vx + ball.vy * ball.vy;
    if speed_sq < 1e-12 {
        let angle = rand::thread_rng().gen_range(0.0..std::f64::consts::TAU);
        ball.vx = angle.cos() * BALL_SPEED;
        ball.vy = angle.sin() * BALL_SPEED;
        return;
    }
    let scale = BALL_SPEED / speed_sq.sqrt();
    ball.vx *= scale;
    ball.vy *= scale;
}

fn paddle_along_norm(along: f64, half_w: f64) -> f64 {
    if half_w > 1e-9 {
        (along / half_w).clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

fn resolve_paddle_face_hit(
    ball: &mut Ball,
    face: Vec2,
    inward: Vec2,
    along_norm: f64,
) {
    ball.x = face.x + inward.x * BALL_RADIUS;
    ball.y = face.y + inward.y * BALL_RADIUS;
    let v = Vec2::new(ball.vx, ball.vy);
    let speed = v.len().max(BALL_SPEED);
    let flat = reflect_velocity(v, inward);
    let angle = flat.y.atan2(flat.x) - along_norm * PADDLE_MAX_DEFLECT;
    ball.vx = angle.cos() * speed;
    ball.vy = angle.sin() * speed;
}

struct PaddleZoneSample {
    face_sep: f64,
    prev_face_sep: f64,
    along_norm: f64,
    face: Vec2,
    inward: Vec2,
}

fn sample_paddle_zone(
    p: Vec2,
    prev_ball: Vec2,
    polygon: &Polygon,
    edge: usize,
    paddle_t: f64,
    prev_paddle_t: f64,
) -> Option<PaddleZoneSample> {
    let e = &polygon.edges[edge];
    let edge_len = e.a.sub(e.b).len();
    let half_w = paddle_half_width(edge_len);
    let thick = paddle_thickness(edge_len);
    let paddle_center = polygon.point_on_edge(edge, paddle_t);
    let prev_center = polygon.point_on_edge(edge, prev_paddle_t);
    let edge_dir = e.b.sub(e.a).norm();
    let inward = e.inward;
    let rel = p.sub(paddle_center);
    let along = rel.dot(edge_dir);

    if along.abs() > half_w + BALL_RADIUS {
        return None;
    }

    let along_clamped = along.clamp(-half_w, half_w);
    let along_norm = paddle_along_norm(along_clamped, half_w);
    let face = paddle_center
        .add(edge_dir.scale(along_clamped))
        .add(inward.scale(thick));
    let prev_along = prev_ball
        .sub(prev_center)
        .dot(edge_dir)
        .clamp(-half_w, half_w);
    let prev_face = prev_center
        .add(edge_dir.scale(prev_along))
        .add(inward.scale(thick));

    Some(PaddleZoneSample {
        face_sep: p.sub(face).dot(inward),
        prev_face_sep: prev_ball.sub(prev_face).dot(inward),
        along_norm,
        face,
        inward,
    })
}

/// True when the ball should pass through the paddle zone without any collision.
fn paddle_zone_pass_through(sample: &PaddleZoneSample, v: Vec2) -> bool {
    sample.prev_face_sep < 0.0
        || sample.face_sep < 0.0
        || v.dot(sample.inward) >= 0.0
}

fn collide_paddle(
    ball: &mut Ball,
    polygon: &Polygon,
    edge: usize,
    paddle_t: f64,
    prev_paddle_t: f64,
    prev_ball: Vec2,
) -> bool {
    let p = Vec2::new(ball.x, ball.y);
    let v = Vec2::new(ball.vx, ball.vy);
    let Some(sample) = sample_paddle_zone(p, prev_ball, polygon, edge, paddle_t, prev_paddle_t)
    else {
        return false;
    };

    if paddle_zone_pass_through(&sample, v) {
        return false;
    }

    // Ball must be driving into the face — not coasting away or sitting still while
    // the paddle slides underneath (paddle sweep capture).
    let approach = -v.dot(sample.inward);
    if approach < BALL_SPEED * 0.2 {
        return false;
    }

    // Must overlap the front face from the arena side.
    if sample.face_sep > BALL_RADIUS * 2.0 {
        return false;
    }

    // Must be closing on the face (crossed toward it this tick).
    if sample.face_sep >= sample.prev_face_sep {
        return false;
    }

    resolve_paddle_face_hit(ball, sample.face, sample.inward, sample.along_norm);
    true
}

pub fn spawn_ball(owner_id: Uuid, polygon: &Polygon, edge: usize, paddle_t: f64) -> Ball {
    let edge = edge.min(polygon.sides.saturating_sub(1));
    let e = &polygon.edges[edge];
    let inward = e.inward;
    let edge_len = e.a.sub(e.b).len();
    let thick = paddle_thickness(edge_len);
    let min_t = PADDLE_HALF_FRAC;
    let max_t = 1.0 - PADDLE_HALF_FRAC;
    let t = paddle_t.clamp(min_t, max_t);
    let paddle_center = polygon.point_on_edge(edge, t);
    let pos = paddle_center.add(inward.scale(thick + BALL_RADIUS * 1.5));
    let mut rng = rand::thread_rng();
    let base_angle = inward.y.atan2(inward.x);
    let angle = base_angle + rng.gen_range(-0.35..0.35);
    Ball {
        id: Uuid::new_v4(),
        owner_id,
        x: pos.x,
        y: pos.y,
        vx: angle.cos() * BALL_SPEED,
        vy: angle.sin() * BALL_SPEED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wall_ignores_ball_moving_away() {
        let poly = Polygon::new(4);
        let edge = 2;
        let e = &poly.edges[edge];
        let inward = e.inward;
        let mid = poly.point_on_edge(edge, 0.5);
        // Just inside the wall but travelling inward (away from it): no bounce.
        let inside = mid.add(inward.scale(BALL_RADIUS * 0.5));

        let mut ball = Ball {
            id: Uuid::new_v4(),
            owner_id: Uuid::new_v4(),
            x: inside.x,
            y: inside.y,
            vx: inward.x * BALL_SPEED,
            vy: inward.y * BALL_SPEED,
        };
        let vx = ball.vx;
        let vy = ball.vy;
        collide_wall(&mut ball, &poly, edge);
        assert!((ball.vx - vx).abs() < 1e-12 && (ball.vy - vy).abs() < 1e-12);
    }

    #[test]
    fn wall_bounces_ball_approaching_from_inside() {
        let poly = Polygon::new(4);
        let edge = 2;
        let e = &poly.edges[edge];
        let inward = e.inward;
        let mid = poly.point_on_edge(edge, 0.5);
        let inside = mid.add(inward.scale(BALL_RADIUS * 0.5));

        let mut ball = Ball {
            id: Uuid::new_v4(),
            owner_id: Uuid::new_v4(),
            x: inside.x,
            y: inside.y,
            vx: -inward.x * BALL_SPEED,
            vy: -inward.y * BALL_SPEED,
        };
        let in_vx = ball.vx;
        collide_wall(&mut ball, &poly, edge);
        assert!((ball.vx - in_vx).abs() > 1e-6);
        // And it must be repositioned safely inside the wall line.
        let d = Vec2::new(ball.x, ball.y).sub(e.a).dot(inward);
        assert!(d >= BALL_RADIUS - 1e-9);
    }

    #[test]
    fn wall_contains_ball_that_tunneled_outside() {
        let poly = Polygon::new(4);
        let edge = 2;
        let e = &poly.edges[edge];
        let inward = e.inward;
        let mid = poly.point_on_edge(edge, 0.5);
        // Ball already past the wall line, still driving outward.
        let outside = mid.add(inward.scale(-BALL_RADIUS * 2.0));

        let mut ball = Ball {
            id: Uuid::new_v4(),
            owner_id: Uuid::new_v4(),
            x: outside.x,
            y: outside.y,
            vx: -inward.x * BALL_SPEED,
            vy: -inward.y * BALL_SPEED,
        };
        collide_wall(&mut ball, &poly, edge);
        let d = Vec2::new(ball.x, ball.y).sub(e.a).dot(inward);
        assert!(d >= BALL_RADIUS - 1e-9, "ball must be pulled back inside");
        assert!(ball.vx * inward.x + ball.vy * inward.y > 0.0, "must rebound inward");
    }

    #[test]
    fn goal_detected_through_open_gap() {
        let poly = Polygon::new(4);
        let prev = Vec2::new(0.0, -0.85);
        let curr = Vec2::new(0.0, -1.1);
        assert!(crossed_edge_goal(prev, curr, &poly, 3, 0.05));
    }

    #[test]
    fn goal_blocked_by_paddle() {
        let poly = Polygon::new(4);
        let e = &poly.edges[3];
        let prev = Vec2::new(0.0, -0.85);
        let curr = Vec2::new(0.0, -1.1);
        let crossing = segment_edge_intersection(prev, curr, e.a, e.b);
        let t = edge_t(e, crossing);
        assert!(!crossed_edge_goal(prev, curr, &poly, 3, t));
    }

    #[test]
    fn paddle_blocks_center_of_gap() {
        let poly = Polygon::new(4);
        assert!(paddle_blocks(0, &poly, 0.5, 0.5));
        assert!(!paddle_blocks(0, &poly, 0.1, 0.9));
    }

    #[test]
    fn paddle_hit_transfers_ownership() {
        let poly = Polygon::new(4);
        let owner = Uuid::new_v4();
        let hitter = Uuid::new_v4();
        let edge = 3;
        let paddle_t = 0.5;
        let e = &poly.edges[edge];
        let inward = e.inward;
        let edge_len = poly.edge_length(edge);
        let thick = paddle_thickness(edge_len);
        let paddle_center = poly.point_on_edge(edge, paddle_t);
        let face = paddle_center.add(inward.scale(thick));

        let prev_pos = face.add(inward.scale(BALL_RADIUS * 4.0));
        let curr_pos = face.add(inward.scale(BALL_RADIUS * 1.5));
        let mut ball = Ball {
            id: Uuid::new_v4(),
            owner_id: owner,
            x: curr_pos.x,
            y: curr_pos.y,
            vx: -inward.x * BALL_SPEED,
            vy: -inward.y * BALL_SPEED,
        };

        assert!(collide_paddle(
            &mut ball, &poly, edge, paddle_t, paddle_t, prev_pos
        ));
        ball.owner_id = hitter;
        assert_eq!(ball.owner_id, hitter);
    }

    #[test]
    fn owner_paddle_deflects_more_at_lip_than_center() {
        let mut world = crate::game::world::GameWorld::new();
        let player = world.join(None).expect("join");
        let edge = world.players.iter().find(|p| p.id == player.id).expect("p").edge;
        if let Some(p) = world.players.iter_mut().find(|p| p.id == player.id) {
            p.paddle_t = 0.5;
        }

        let poly = &world.polygon;
        let e = &poly.edges[edge];
        let inward = e.inward;
        let edge_dir = e.b.sub(e.a).norm();
        let edge_len = poly.edge_length(edge);
        let half_w = paddle_half_width(edge_len);
        let thick = paddle_thickness(edge_len);
        let paddle_center = poly.point_on_edge(edge, 0.5);

        let place_and_tick = |world: &mut crate::game::world::GameWorld, along: f64| -> Vec2 {
            let hit = paddle_center.add(edge_dir.scale(along));
            let face = hit.add(inward.scale(thick));
            let ball = world.balls.iter_mut().find(|b| b.owner_id == player.id).expect("ball");
            ball.x = face.x + inward.x * BALL_RADIUS * 1.5;
            ball.y = face.y + inward.y * BALL_RADIUS * 1.5;
            ball.vx = -inward.x * BALL_SPEED;
            ball.vy = -inward.y * BALL_SPEED;
            world.tick();
            let ball = world.balls.iter().find(|b| b.owner_id == player.id).expect("ball");
            Vec2::new(ball.vx, ball.vy)
        };

        let center_out = place_and_tick(&mut world, 0.0);
        let right_out = place_and_tick(&mut world, half_w * 0.85);
        assert!(
            right_out.dot(edge_dir) > center_out.dot(edge_dir) + 0.002,
            "right lip should deflect toward the struck side"
        );
    }

    #[test]
    fn paddle_ignores_ball_approaching_from_behind() {
        let poly = Polygon::new(4);
        let edge = 3;
        let paddle_t = 0.5;
        let e = &poly.edges[edge];
        let inward = e.inward;
        let edge_dir = e.b.sub(e.a).norm();
        let edge_len = poly.edge_length(edge);
        let half_w = paddle_half_width(edge_len);
        let thick = paddle_thickness(edge_len);
        let paddle_center = poly.point_on_edge(edge, paddle_t);
        let behind = paddle_center.add(inward.scale(thick * 0.3));

        let mut ball = Ball {
            id: Uuid::new_v4(),
            owner_id: Uuid::new_v4(),
            x: behind.x,
            y: behind.y,
            vx: inward.x * BALL_SPEED,
            vy: inward.y * BALL_SPEED,
        };
        let vx = ball.vx;
        let vy = ball.vy;
        let behind_pos = Vec2::new(behind.x, behind.y);
        assert!(!collide_paddle(
            &mut ball, &poly, edge, paddle_t, paddle_t, behind_pos
        ));
        assert!((ball.vx - vx).abs() < 1e-12 && (ball.vy - vy).abs() < 1e-12);

        // Behind the face but moving toward the edge (wall rebound) — still no contact.
        ball.vx = -inward.x * BALL_SPEED;
        ball.vy = -inward.y * BALL_SPEED;
        assert!(!collide_paddle(
            &mut ball, &poly, edge, paddle_t, paddle_t, behind_pos
        ));

        let front = paddle_center
            .add(edge_dir.scale(half_w * 0.5))
            .add(inward.scale(thick + BALL_RADIUS * 1.5));
        let prev_front = front.add(inward.scale(BALL_RADIUS * 3.0));
        ball.x = front.x;
        ball.y = front.y;
        ball.vx = -inward.x * BALL_SPEED;
        ball.vy = -inward.y * BALL_SPEED;
        assert!(collide_paddle(
            &mut ball, &poly, edge, paddle_t, paddle_t, prev_front
        ));
    }

    #[test]
    fn paddle_sweep_over_stationary_ball_does_not_capture() {
        let poly = Polygon::new(4);
        let edge = 3;
        let prev_paddle_t = 0.2;
        let paddle_t = 0.5;
        let e = &poly.edges[edge];
        let inward = e.inward;
        let edge_len = poly.edge_length(edge);
        let thick = paddle_thickness(edge_len);
        let paddle_center = poly.point_on_edge(edge, paddle_t);
        let pos = paddle_center
            .add(inward.scale(thick + BALL_RADIUS * 0.5));

        let mut ball = Ball {
            id: Uuid::new_v4(),
            owner_id: Uuid::new_v4(),
            x: pos.x,
            y: pos.y,
            vx: 0.0,
            vy: 0.0,
        };
        assert!(!collide_paddle(
            &mut ball,
            &poly,
            edge,
            paddle_t,
            prev_paddle_t,
            pos,
        ));

        // Same spot, ball drifting away from the face after a wall rebound.
        ball.vx = inward.x * BALL_SPEED;
        ball.vy = inward.y * BALL_SPEED;
        assert!(!collide_paddle(
            &mut ball,
            &poly,
            edge,
            paddle_t,
            prev_paddle_t,
            pos,
        ));
    }

    #[test]
    fn off_center_paddle_hit_deflects_more_than_center() {
        let poly = Polygon::new(4);
        let edge = 3;
        let paddle_t = 0.5;
        let e = &poly.edges[edge];
        let inward = e.inward;
        let edge_dir = e.b.sub(e.a).norm();
        let edge_len = poly.edge_length(edge);
        let half_w = paddle_half_width(edge_len);
        let thick = paddle_thickness(edge_len);
        let paddle_center = poly.point_on_edge(edge, paddle_t);

        let place_ball = |along: f64| -> (Ball, Vec2) {
            let hit = paddle_center.add(edge_dir.scale(along));
            let face = hit.add(inward.scale(thick));
            let prev = face.add(inward.scale(BALL_RADIUS * 4.0));
            let ball = Ball {
                id: Uuid::new_v4(),
                owner_id: Uuid::new_v4(),
                x: face.x + inward.x * BALL_RADIUS * 1.5,
                y: face.y + inward.y * BALL_RADIUS * 1.5,
                vx: -inward.x * BALL_SPEED,
                vy: -inward.y * BALL_SPEED,
            };
            (ball, prev)
        };

        let (mut center_ball, center_prev) = place_ball(0.0);
        let (mut lip_ball, lip_prev) = place_ball(half_w * 0.9);

        assert!(collide_paddle(
            &mut center_ball, &poly, edge, paddle_t, paddle_t, center_prev
        ));
        assert!(collide_paddle(
            &mut lip_ball, &poly, edge, paddle_t, paddle_t, lip_prev
        ));

        let center_out = Vec2::new(center_ball.vx, center_ball.vy);
        let lip_out = Vec2::new(lip_ball.vx, lip_ball.vy);

        assert!(
            lip_out.dot(edge_dir) > center_out.dot(edge_dir) + 0.002,
            "right lip should deflect toward the struck side"
        );
    }
}
