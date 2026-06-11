use crate::config::{
    BALL_RADIUS, BALL_SPEED, PADDLE_HALF_FRAC, PADDLE_SPEED, PADDLE_THICKNESS_FRAC,
};
use crate::game::player::{Ball, Player};
use crate::game::polygon::{project_point_segment, reflect_velocity, Polygon, Vec2};
use rand::Rng;
use uuid::Uuid;

pub struct PhysicsResult {
    pub goals: Vec<(Uuid, Uuid)>,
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

    for (ball, prev) in balls.iter_mut().zip(prevs) {
        let owner_id = ball.owner_id;
        let pos = Vec2::new(ball.x, ball.y);
        let was_inside = polygon.contains(prev);
        let now_inside = polygon.contains(pos);

        if was_inside && !now_inside {
            for edge in 0..active_edges {
                let Some(defender) = players.iter().find(|p| p.edge == edge && p.connected) else {
                    continue;
                };
                if defender.id == owner_id {
                    continue;
                }
                if crossed_edge_goal(prev, pos, polygon, edge, defender.paddle_t) {
                    goals.push((owner_id, defender.id));
                    break;
                }
            }
        }

        if goals.iter().any(|(scorer, _)| *scorer == owner_id) {
            continue;
        }

        for edge in 0..polygon.sides {
            let is_active = edge < active_edges;
            if !is_active {
                collide_wall(ball, polygon, edge);
                continue;
            }

            let Some(defender) = players.iter().find(|p| p.edge == edge && p.connected) else {
                continue;
            };

            if defender.id == owner_id {
                collide_wall(ball, polygon, edge);
            } else {
                collide_paddle(ball, polygon, edge, defender.paddle_t);
                collide_active_edge_walls(ball, polygon, edge, defender.paddle_t);
            }
        }

        let pos = Vec2::new(ball.x, ball.y);
        if !polygon.contains(pos) {
            let clamped = polygon.clamp_inside(pos, BALL_RADIUS * 2.0);
            ball.x = clamped.x;
            ball.y = clamped.y;
        }

        normalize_ball_speed(ball);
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
    let prev_dist = signed_distance_to_edge(prev, e);
    let curr_dist = signed_distance_to_edge(curr, e);

    // Crossed from inside (negative) to outside (positive) relative to inward normal
    if !(prev_dist <= 0.0 && curr_dist > 0.0) {
        return false;
    }

    let crossing = segment_edge_intersection(prev, curr, e.a, e.b);
    let t = edge_t(e, crossing);
    !paddle_blocks(edge, polygon, paddle_t, t)
}

fn signed_distance_to_edge(p: Vec2, e: &crate::game::polygon::Edge) -> f64 {
    let closest = project_point_segment(p, e.a, e.b);
    p.sub(closest).dot(e.inward.scale(-1.0))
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

fn collide_wall(ball: &mut Ball, polygon: &Polygon, edge: usize) {
    let e = &polygon.edges[edge];
    let p = Vec2::new(ball.x, ball.y);
    let closest = project_point_segment(p, e.a, e.b);
    let diff = p.sub(closest);
    let dist = diff.len();
    if dist >= BALL_RADIUS || dist < 1e-9 {
        return;
    }
    let normal = diff.scale(1.0 / dist);
    ball.x = closest.x + normal.x * BALL_RADIUS;
    ball.y = closest.y + normal.y * BALL_RADIUS;
    let v = Vec2::new(ball.vx, ball.vy);
    let rv = reflect_velocity(v, normal);
    ball.vx = rv.x;
    ball.vy = rv.y;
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

fn collide_active_edge_walls(ball: &mut Ball, polygon: &Polygon, edge: usize, paddle_t: f64) {
    let e = &polygon.edges[edge];
    let p = Vec2::new(ball.x, ball.y);
    let closest = project_point_segment(p, e.a, e.b);
    let t = edge_t(e, closest);

    if !paddle_blocks(edge, polygon, paddle_t, t) {
        return;
    }

    let diff = p.sub(closest);
    let dist = diff.len();
    if dist >= BALL_RADIUS || dist < 1e-9 {
        return;
    }

    if diff.dot(e.inward) > 0.0 {
        return;
    }

    let normal = diff.scale(1.0 / dist);
    ball.x = closest.x + normal.x * BALL_RADIUS;
    ball.y = closest.y + normal.y * BALL_RADIUS;
    let v = Vec2::new(ball.vx, ball.vy);
    let rv = reflect_velocity(v, normal);
    ball.vx = rv.x;
    ball.vy = rv.y;
}

fn collide_paddle(ball: &mut Ball, polygon: &Polygon, edge: usize, paddle_t: f64) -> bool {
    let e = &polygon.edges[edge];
    let edge_len = e.a.sub(e.b).len();
    let half_w = paddle_half_width(edge_len);
    let thick = paddle_thickness(edge_len);
    let paddle_center = polygon.point_on_edge(edge, paddle_t);
    let edge_dir = e.b.sub(e.a).norm();
    let inward = e.inward;

    let p = Vec2::new(ball.x, ball.y);
    let rel = p.sub(paddle_center);
    let along = rel.dot(edge_dir);
    let perp = rel.dot(inward);

    if along.abs() > half_w + BALL_RADIUS {
        return false;
    }

    if perp < thick + BALL_RADIUS && perp > -BALL_RADIUS * 2.0 {
        let normal = inward;
        ball.x = paddle_center.x + normal.x * (thick + BALL_RADIUS);
        ball.y = paddle_center.y + normal.y * (thick + BALL_RADIUS);
        let v = Vec2::new(ball.vx, ball.vy);
        let rv = reflect_velocity(v, normal);
        ball.vx = rv.x;
        ball.vy = rv.y;
        return true;
    }

    false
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
}
