use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ball {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Player {
    pub id: Uuid,
    pub name: String,
    pub color: String,
    pub color_index: usize,
    pub edge: usize,
    pub score: i32,
    pub paddle_t: f64,
    pub prev_paddle_t: f64,
    pub input: i8,
    pub connected: bool,
    pub ws_token: u64,
}

impl Player {
    pub fn new(id: Uuid, name: String, color: String, color_index: usize, edge: usize) -> Self {
        Self {
            id,
            name,
            color,
            color_index,
            edge,
            score: 0,
            paddle_t: 0.5,
            prev_paddle_t: 0.5,
            input: 0,
            connected: true,
            ws_token: 1,
        }
    }
}
