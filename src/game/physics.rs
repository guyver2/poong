use crate::config::{
    ARENA_RADIUS, BALL_RADIUS, BALL_SPEED, PADDLE_HALF_WIDTH, PADDLE_SPEED, PADDLE_THICKNESS,
    RESTITUTION,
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
        player.paddle_t = (player.paddle_t + player.input as f64 * dt).clamp(0.05, 0.95);
    }
}

pub fn tick_balls(
    balls: &mut [Ball],
    players: &[Player],
    polygon: &Polygon,
    active_edges: usize,
) -> PhysicsResult {
    let mut goals = Vec::new();

    for ball in balls.iter_mut() {
        ball.x += ball.vx;
        ball.y += ball.vy;

        let speed = (ball.vx * ball.vx + ball.vy * ball.vy).sqrt();
        if speed < BALL_SPEED * 0.5 {
            let angle = rand::thread_rng().gen_range(0.0..std::f64::consts::TAU);
            ball.vx = angle.cos() * BALL_SPEED;
            ball.vy = angle.sin() * BALL_SPEED;
        } else if speed > BALL_SPEED * 1.5 {
            let scale = BALL_SPEED * 1.2 / speed;
            ball.vx *= scale;
            ball.vy *= scale;
        }
    }

    let len = balls.len();
    for i in 0..len {
        for j in (i + 1)..len {
            let (a, b) = if j < len {
                let (left, right) = balls.split_at_mut(j);
                (&mut left[i], &mut right[0])
            } else {
                continue;
            };
            resolve_ball_ball(a, b);
        }
    }

    for ball_idx in 0..balls.len() {
        let owner_id = balls[ball_idx].owner_id;
        for edge in 0..polygon.sides {
            let is_active = edge < active_edges;
            if is_active {
                if let Some(defender) = players.iter().find(|p| p.edge == edge && p.connected) {
                    if collide_paddle(&mut balls[ball_idx], polygon, edge, defender.paddle_t) {
                        continue;
                    }
                    if defender.id != owner_id && check_goal(&balls[ball_idx], polygon, edge, defender.paddle_t) {
                        goals.push((owner_id, defender.id));
                    }
                }
            } else {
                collide_wall(&mut balls[ball_idx], polygon, edge);
            }
        }

        for edge in 0..active_edges {
            if let Some(defender) = players.iter().find(|p| p.edge == edge && p.connected) {
                if defender.id == owner_id {
                    collide_wall(&mut balls[ball_idx], polygon, edge);
                }
            }
        }

        let pos = Vec2::new(balls[ball_idx].x, balls[ball_idx].y);
        if !polygon.contains(pos) {
            let clamped = polygon.clamp_inside(pos, BALL_RADIUS * 2.0);
            balls[ball_idx].x = clamped.x;
            balls[ball_idx].y = clamped.y;
        }
    }

    PhysicsResult { goals }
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
    let rv = reflect_velocity(v, normal).scale(RESTITUTION);
    ball.vx = rv.x;
    ball.vy = rv.y;
}

fn collide_paddle(ball: &mut Ball, polygon: &Polygon, edge: usize, paddle_t: f64) -> bool {
    let e = &polygon.edges[edge];
    let paddle_center = polygon.point_on_edge(edge, paddle_t);
    let edge_dir = e.b.sub(e.a).norm();
    let inward = e.inward;

    let p = Vec2::new(ball.x, ball.y);
    let rel = p.sub(paddle_center);
    let along = rel.dot(edge_dir);
    let perp = rel.dot(inward);

    if along.abs() > PADDLE_HALF_WIDTH + BALL_RADIUS {
        collide_wall(ball, polygon, edge);
        return false;
    }

    if perp < PADDLE_THICKNESS + BALL_RADIUS && perp > -BALL_RADIUS {
        let normal = inward;
        ball.x = paddle_center.x + normal.x * (PADDLE_THICKNESS + BALL_RADIUS);
        ball.y = paddle_center.y + normal.y * (PADDLE_THICKNESS + BALL_RADIUS);
        let v = Vec2::new(ball.vx, ball.vy);
        let rv = reflect_velocity(v, normal).scale(RESTITUTION);
        ball.vx = rv.x;
        ball.vy = rv.y;
        return true;
    }

    if perp <= 0.0 {
        collide_wall(ball, polygon, edge);
    }
    false
}

fn check_goal(ball: &Ball, polygon: &Polygon, edge: usize, paddle_t: f64) -> bool {
    let e = &polygon.edges[edge];
    let p = Vec2::new(ball.x, ball.y);
    let closest = project_point_segment(p, e.a, e.b);
    let diff = p.sub(closest);
    let outward = diff.dot(e.inward.scale(-1.0));
    if outward < BALL_RADIUS * 0.5 {
        return false;
    }

    let edge_len = e.a.sub(e.b).len();
    let half_frac = PADDLE_HALF_WIDTH / edge_len;
    let t = ((closest.sub(e.a).dot(e.b.sub(e.a))) / (edge_len * edge_len)).clamp(0.0, 1.0);
    (t - paddle_t).abs() > half_frac + BALL_RADIUS / edge_len
}

fn resolve_ball_ball(a: &mut Ball, b: &mut Ball) {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let dist_sq = dx * dx + dy * dy;
    let min_dist = BALL_RADIUS * 2.0;
    if dist_sq >= min_dist * min_dist || dist_sq < 1e-12 {
        return;
    }
    let dist = dist_sq.sqrt();
    let nx = dx / dist;
    let ny = dy / dist;

    let overlap = min_dist - dist;
    a.x -= nx * overlap * 0.5;
    a.y -= ny * overlap * 0.5;
    b.x += nx * overlap * 0.5;
    b.y += ny * overlap * 0.5;

    let dvx = a.vx - b.vx;
    let dvy = a.vy - b.vy;
    let dv_dot_n = dvx * nx + dvy * ny;
    if dv_dot_n > 0.0 {
        a.vx -= dv_dot_n * nx * RESTITUTION;
        a.vy -= dv_dot_n * ny * RESTITUTION;
        b.vx += dv_dot_n * nx * RESTITUTION;
        b.vy += dv_dot_n * ny * RESTITUTION;
    }
}

pub fn spawn_ball(owner_id: Uuid, polygon: &Polygon, edge: usize) -> Ball {
    let inward = polygon.edges[edge].inward;
    let center = polygon.point_on_edge(edge, 0.5);
    let pos = center.add(inward.scale(ARENA_RADIUS * 0.35));
    let mut rng = rand::thread_rng();
    let angle = rng.gen_range(-0.6..0.6) + inward.y.atan2(inward.x) + std::f64::consts::PI;
    Ball {
        owner_id,
        x: pos.x,
        y: pos.y,
        vx: angle.cos() * BALL_SPEED,
        vy: angle.sin() * BALL_SPEED,
    }
}
