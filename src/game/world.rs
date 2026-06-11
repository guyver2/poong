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
        }
    }

    pub fn tick(&mut self) -> PhysicsResult {
        self.tick += 1;
        tick_players(&mut self.players, &self.polygon);
        let active = self.active_edges();
        let result = tick_balls(&mut self.balls, &self.players, &self.polygon, active);

        for (scorer_id, defender_id) in &result.goals {
            if let Some(scorer) = self.players.iter_mut().find(|p| p.id == *scorer_id) {
                scorer.score += 1;
            }
            if let Some(defender) = self.players.iter_mut().find(|p| p.id == *defender_id) {
                defender.score -= 1;
            }
            let scorer = self.players.iter().find(|p| p.id == *scorer_id).cloned();
            let defender = self.players.iter().find(|p| p.id == *defender_id).cloned();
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
            if let Some(ball) = self.balls.iter_mut().find(|b| b.owner_id == *scorer_id) {
                if let Some(owner) = self.players.iter().find(|p| p.id == *scorer_id) {
                    let fresh = spawn_ball(*scorer_id, &self.polygon, owner.edge, owner.paddle_t);
                    ball.x = fresh.x;
                    ball.y = fresh.y;
                    ball.vx = fresh.vx;
                    ball.vy = fresh.vy;
                }
            }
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
            self.players.retain(|p| p.id != id);
            self.balls.retain(|b| b.owner_id != id);
        }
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
}
