use crate::config::{ACTIVITY_LOG_MAX, MAX_PLAYERS, MIN_SIDES, RECONNECT_TTL_SECS};
use crate::game::physics::{spawn_ball, tick_balls, tick_players, PhysicsResult};
use crate::game::player::{Ball, Player};
use crate::game::polygon::Polygon;
use crate::ui::names::random_name;
use crate::ui::palette::player_color_hex;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct ActivityEvent {
    pub tick: u64,
    pub scorer_name: String,
    pub scorer_color: String,
    pub defender_name: String,
    pub defender_color: String,
    pub scorer_score: i32,
    pub defender_score: i32,
}

pub struct GameWorld {
    pub players: Vec<Player>,
    pub balls: Vec<Ball>,
    pub polygon: Polygon,
    pub tick: u64,
    pub activity: Vec<ActivityEvent>,
    disconnected: HashMap<Uuid, Instant>,
    last_input: HashMap<Uuid, Instant>,
    next_color_index: usize,
}

impl GameWorld {
    pub fn new() -> Self {
        Self {
            players: Vec::new(),
            balls: Vec::new(),
            polygon: Polygon::new(MIN_SIDES),
            tick: 0,
            activity: Vec::new(),
            disconnected: HashMap::new(),
            last_input: HashMap::new(),
            next_color_index: 0,
        }
    }

    pub fn sides(&self) -> usize {
        self.polygon.sides
    }

    pub fn active_edges(&self) -> usize {
        self.players.iter().filter(|p| p.connected).count()
    }

    pub fn join(&mut self, reconnect_id: Option<Uuid>) -> Result<Player, JoinError> {
        if let Some(id) = reconnect_id {
            if let Some(player) = self.players.iter().find(|p| p.id == id) {
                if player.connected {
                    return Ok(player.clone());
                }
                if let Some(disconnected_at) = self.disconnected.remove(&id) {
                    if disconnected_at.elapsed() < Duration::from_secs(RECONNECT_TTL_SECS) {
                        if let Some(player) = self.players.iter_mut().find(|p| p.id == id) {
                            player.connected = true;
                        }
                        self.last_input.insert(id, Instant::now());
                        self.reshape();
                        if let Some(player) = self.players.iter().find(|p| p.id == id) {
                            return Ok(player.clone());
                        }
                    }
                }
            }
        }

        let connected = self.players.iter().filter(|p| p.connected).count();
        if connected >= MAX_PLAYERS {
            return Err(JoinError::ArenaFull);
        }

        let id = Uuid::new_v4();
        let color_index = self.next_color_index % MAX_PLAYERS;
        self.next_color_index += 1;
        let color = player_color_hex(color_index);
        let name = random_name();
        let player = Player::new(id, name, color, color_index, connected);
        self.players.push(player);
        self.last_input.insert(id, Instant::now());
        self.reshape();
        let player = self
            .players
            .iter()
            .find(|p| p.id == id)
            .expect("player just joined")
            .clone();
        self.balls
            .push(spawn_ball(id, &self.polygon, player.edge, player.paddle_t));
        Ok(player)
    }

    pub fn leave(&mut self, id: Uuid) {
        if let Some(player) = self.players.iter_mut().find(|p| p.id == id) {
            player.connected = false;
            self.disconnected.insert(id, Instant::now());
        }
        self.purge_stale();
        self.reassign_edges();
        self.reshape();
    }

    pub fn register_ws(&mut self, id: Uuid) -> Option<u64> {
        if let Some(player) = self.players.iter_mut().find(|p| p.id == id) {
            player.connected = true;
            player.ws_token += 1;
            self.disconnected.remove(&id);
            self.last_input.insert(id, Instant::now());
            return Some(player.ws_token);
        }
        None
    }

    pub fn unregister_ws(&mut self, id: Uuid, token: u64) -> bool {
        let Some(player) = self.players.iter_mut().find(|p| p.id == id) else {
            return false;
        };
        if player.ws_token != token {
            return false;
        }
        player.connected = false;
        self.disconnected.insert(id, Instant::now());
        self.purge_stale();
        self.reassign_edges();
        self.reshape();
        true
    }

    pub fn reconnect_ws(&mut self, id: Uuid) -> bool {
        self.register_ws(id).is_some()
    }

    pub fn set_input(&mut self, id: Uuid, dir: i8) {
        if let Some(player) = self.players.iter_mut().find(|p| p.id == id && p.connected) {
            player.input = dir.clamp(-1, 1);
            if dir != 0 {
                self.last_input.insert(id, Instant::now());
            }
        }
    }

    pub fn tick(&mut self) -> PhysicsResult {
        self.tick += 1;
        for player in self.players.iter_mut() {
            player.prev_paddle_t = player.paddle_t;
        }
        tick_players(&mut self.players, &self.polygon);
        let active = self.active_edges();
        let result = tick_balls(&mut self.balls, &self.players, &self.polygon, active);

        let connected = self.players.iter().filter(|p| p.connected).count();
        let mut vanish_ids: Vec<Uuid> = Vec::new();

        for goal in &result.goals {
            if let Some(scorer) = self.players.iter_mut().find(|p| p.id == goal.scorer_id) {
                scorer.score += 1;
            }
            if let Some(defender) = self.players.iter_mut().find(|p| p.id == goal.defender_id) {
                defender.score -= 1;
            }
            let scorer = self.players.iter().find(|p| p.id == goal.scorer_id).cloned();
            let defender = self.players.iter().find(|p| p.id == goal.defender_id).cloned();
            if let (Some(s), Some(d)) = (scorer, defender) {
                self.activity.push(ActivityEvent {
                    tick: self.tick,
                    scorer_name: s.name.clone(),
                    scorer_color: s.color.clone(),
                    defender_name: d.name.clone(),
                    defender_color: d.color.clone(),
                    scorer_score: s.score,
                    defender_score: d.score,
                });
                if self.activity.len() > ACTIVITY_LOG_MAX {
                    self.activity.remove(0);
                }
            }
            // Use the scored ball to regulate the total: when there are already
            // more balls than connected players, let it vanish instead of resetting.
            let effective = self.balls.len() - vanish_ids.len();
            if effective > connected {
                if let Some(ball) = self.balls.get(goal.ball_index) {
                    vanish_ids.push(ball.id);
                }
            } else if let Some(ball) = self.balls.get_mut(goal.ball_index) {
                if let Some(scorer) = self.players.iter().find(|p| p.id == goal.scorer_id) {
                    let ball_id = ball.id;
                    let fresh =
                        spawn_ball(goal.scorer_id, &self.polygon, scorer.edge, scorer.paddle_t);
                    *ball = fresh;
                    ball.id = ball_id;
                }
            }
        }

        if !vanish_ids.is_empty() {
            self.balls.retain(|b| !vanish_ids.contains(&b.id));
        }

        self.purge_stale();
        result
    }

    fn purge_stale(&mut self) {
        let ttl = Duration::from_secs(RECONNECT_TTL_SECS);
        let stale: Vec<Uuid> = self
            .disconnected
            .iter()
            .filter(|(_, t)| t.elapsed() >= ttl)
            .map(|(id, _)| *id)
            .collect();
        for id in stale {
            self.disconnected.remove(&id);
            self.last_input.remove(&id);
            self.players.retain(|p| p.id != id);
            self.balls.retain(|b| b.owner_id != id);
        }
    }

    pub fn take_idle_players(&mut self, timeout: Duration) -> Vec<Uuid> {
        let idle: Vec<Uuid> = self
            .players
            .iter()
            .filter(|p| p.connected)
            .filter(|p| {
                self.last_input
                    .get(&p.id)
                    .map(|t| t.elapsed() >= timeout)
                    .unwrap_or(true)
            })
            .map(|p| p.id)
            .collect();
        for id in &idle {
            self.players.retain(|p| p.id != *id);
            self.balls.retain(|b| b.owner_id != *id);
            self.last_input.remove(id);
            self.disconnected.remove(id);
        }
        if !idle.is_empty() {
            self.reassign_edges();
            self.reshape();
        }
        idle
    }

    fn reassign_edges(&mut self) {
        let mut connected: Vec<_> = self.players.iter_mut().filter(|p| p.connected).collect();
        connected.sort_by_key(|p| p.edge);
        for (i, player) in connected.into_iter().enumerate() {
            player.edge = i;
        }
    }

    fn reshape(&mut self) {
        let count = self.players.iter().filter(|p| p.connected).count();
        let new_sides = count.max(MIN_SIDES).min(MAX_PLAYERS);
        if new_sides != self.polygon.sides {
            let old_sides = self.polygon.sides;
            self.polygon = Polygon::new(new_sides);
            for player in self.players.iter_mut().filter(|p| p.connected) {
                let frac = if old_sides > 0 {
                    player.edge as f64 / old_sides as f64
                } else {
                    0.5
                };
                player.edge = ((frac * new_sides as f64).round() as usize).min(new_sides - 1);
            }
        }
        self.reassign_edges();
    }

    pub fn connected_players(&self) -> Vec<&Player> {
        self.players.iter().filter(|p| p.connected).collect()
    }
}

#[derive(Debug)]
pub enum JoinError {
    ArenaFull,
}

impl JoinError {
    pub fn message(&self) -> &'static str {
        match self {
            JoinError::ArenaFull => "Arena is full (32 players max).",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifth_player_does_not_panic() {
        let mut world = GameWorld::new();
        for _ in 0..5 {
            world.join(None).expect("join should succeed");
        }
        assert_eq!(world.sides(), 5);
        assert_eq!(world.connected_players().len(), 5);
        for player in world.connected_players() {
            assert!(player.edge < world.sides());
        }
        world.tick();
    }

    #[test]
    fn goal_awards_scorer_and_penalizes_defender() {
        let mut world = GameWorld::new();
        let a = world.join(None).expect("join a");
        let b = world.join(None).expect("join b");

        if let Some(defender) = world.players.iter_mut().find(|p| p.id == b.id) {
            defender.paddle_t = 0.1;
        }

        let b_edge = world.players.iter().find(|p| p.id == b.id).expect("b").edge;
        let mid = world.polygon.point_on_edge(b_edge, 0.5);
        let inward = world.polygon.edges[b_edge].inward;
        let prev = mid.add(inward.scale(0.05));
        let curr = mid.add(inward.scale(-0.15));

        let ball = world
            .balls
            .iter_mut()
            .find(|ball| ball.owner_id == a.id)
            .expect("a's ball");
        ball.x = prev.x;
        ball.y = prev.y;
        ball.vx = curr.x - prev.x;
        ball.vy = curr.y - prev.y;

        world.tick();

        assert_eq!(
            world.players.iter().find(|p| p.id == a.id).expect("a").score,
            1
        );
        assert_eq!(
            world.players.iter().find(|p| p.id == b.id).expect("b").score,
            -1
        );
    }

    #[test]
    fn ball_keeps_speed_after_inactive_wall_bounce_two_players() {
        use crate::config::BALL_SPEED;

        let mut world = GameWorld::new();
        let _p0 = world.join(None).expect("p0");
        let p1 = world.join(None).expect("p1");
        let p1_edge = world.players.iter().find(|p| p.id == p1.id).expect("p1").edge;

        let inactive_edge = if p1_edge < 2 { 2 } else { 3 };
        let mid = world.polygon.point_on_edge(inactive_edge, 0.5);
        let inward = world.polygon.edges[inactive_edge].inward;

        let ball = &mut world.balls[0];
        ball.x = mid.x + inward.x * 0.35;
        ball.y = mid.y + inward.y * 0.35;
        ball.vx = -inward.x * BALL_SPEED;
        ball.vy = -inward.y * BALL_SPEED;

        for tick in 0..120 {
            world.tick();
            let ball = &world.balls[0];
            let speed = (ball.vx * ball.vx + ball.vy * ball.vy).sqrt();
            if speed < BALL_SPEED * 0.5 {
                panic!(
                    "ball slowed to {speed} at tick {tick} pos=({}, {})",
                    ball.x, ball.y
                );
            }
        }
    }

    #[test]
    fn ball_into_second_player_paddle_zone_after_wall_rebound() {
        use crate::config::BALL_SPEED;

        let mut world = GameWorld::new();
        let _p0 = world.join(None).expect("p0");
        let p1 = world.join(None).expect("p1");
        let p1_edge = world.players.iter().find(|p| p.id == p1.id).expect("p1").edge;

        // Bounce off inactive edge toward p1's paddle edge
        let inactive = if p1_edge == 1 { 3 } else { 2 };
        let p1_mid = world.polygon.point_on_edge(p1_edge, 0.5);
        let inactive_mid = world.polygon.point_on_edge(inactive, 0.5);

        let ball = &mut world.balls[0];
        ball.x = inactive_mid.x + world.polygon.edges[inactive].inward.x * 0.2;
        ball.y = inactive_mid.y + world.polygon.edges[inactive].inward.y * 0.2;
        // Aim roughly toward p1 paddle edge
        let dx = p1_mid.x - ball.x;
        let dy = p1_mid.y - ball.y;
        let len = (dx * dx + dy * dy).sqrt().max(1e-6);
        ball.vx = dx / len * BALL_SPEED;
        ball.vy = dy / len * BALL_SPEED;

        let mut min_speed = BALL_SPEED;
        let mut stuck_ticks = 0;
        for tick in 0..200 {
            world.tick();
            let ball = &world.balls[0];
            let speed = (ball.vx * ball.vx + ball.vy * ball.vy).sqrt();
            min_speed = min_speed.min(speed);
            if speed < BALL_SPEED * 0.15 {
                stuck_ticks += 1;
            }
            if stuck_ticks > 30 {
                panic!(
                    "ball stuck near ({:.3},{:.3}) at tick {tick} speed {speed}",
                    ball.x, ball.y
                );
            }
        }
        assert!(
            min_speed > BALL_SPEED * 0.5,
            "ball speed dropped to {min_speed}"
        );
    }

    #[test]
    fn balls_stay_inside_arena_over_many_ticks() {
        use crate::config::BALL_SPEED;

        let mut world = GameWorld::new();
        for _ in 0..3 {
            world.join(None).expect("join");
        }

        // Aim every ball in a different direction, including straight at walls.
        let dirs: [(f64, f64); 3] = [(1.0, 0.3), (-0.7, 1.0), (0.2, -1.0)];
        for (ball, (dx, dy)) in world.balls.iter_mut().zip(dirs.iter()) {
            let len = (dx * dx + dy * dy).sqrt();
            ball.vx = dx / len * BALL_SPEED;
            ball.vy = dy / len * BALL_SPEED;
        }

        for tick in 0..2000 {
            world.tick();
            for ball in &world.balls {
                let p = crate::game::polygon::Vec2::new(ball.x, ball.y);
                assert!(
                    world.polygon.contains(p),
                    "ball escaped arena at tick {tick}: ({}, {})",
                    ball.x,
                    ball.y
                );
                let speed = (ball.vx * ball.vx + ball.vy * ball.vy).sqrt();
                assert!(
                    (speed - BALL_SPEED).abs() < 1e-6,
                    "ball speed drifted to {speed} at tick {tick}"
                );
            }
        }
    }

    #[test]
    fn ball_started_outside_is_brought_back_in() {
        use crate::config::BALL_SPEED;

        let mut world = GameWorld::new();
        world.join(None).expect("p0");
        world.join(None).expect("p1");

        // Force a ball well outside the arena, moving further out.
        let edge = 2; // an inactive wall edge with two players
        let inward = world.polygon.edges[edge].inward;
        let mid = world.polygon.point_on_edge(edge, 0.5);
        let outside = mid.add(inward.scale(-0.3));
        world.balls[0].x = outside.x;
        world.balls[0].y = outside.y;
        world.balls[0].vx = -inward.x * BALL_SPEED;
        world.balls[0].vy = -inward.y * BALL_SPEED;

        // Within a few ticks the ball must be back inside and stay there.
        for _ in 0..10 {
            world.tick();
        }
        let p = crate::game::polygon::Vec2::new(world.balls[0].x, world.balls[0].y);
        assert!(world.polygon.contains(p), "ball was not recovered into the arena");
    }

    #[test]
    fn stolen_ball_scores_for_current_owner() {
        let mut world = GameWorld::new();
        let a = world.join(None).expect("join a");
        let b = world.join(None).expect("join b");

        let a_ball_idx = world
            .balls
            .iter()
            .position(|ball| ball.owner_id == a.id)
            .expect("a's ball");
        world.balls[a_ball_idx].owner_id = b.id;

        if let Some(defender) = world.players.iter_mut().find(|p| p.id == a.id) {
            defender.paddle_t = 0.1;
        }

        let a_edge = world.players.iter().find(|p| p.id == a.id).expect("a").edge;
        let mid = world.polygon.point_on_edge(a_edge, 0.5);
        let inward = world.polygon.edges[a_edge].inward;
        let prev = mid.add(inward.scale(0.05));
        let curr = mid.add(inward.scale(-0.15));

        world.balls[a_ball_idx].x = prev.x;
        world.balls[a_ball_idx].y = prev.y;
        world.balls[a_ball_idx].vx = curr.x - prev.x;
        world.balls[a_ball_idx].vy = curr.y - prev.y;

        world.tick();

        assert_eq!(
            world.players.iter().find(|p| p.id == b.id).expect("b").score,
            1
        );
        assert_eq!(
            world.players.iter().find(|p| p.id == a.id).expect("a").score,
            -1
        );
        assert_eq!(world.balls[a_ball_idx].owner_id, b.id);
    }
}
