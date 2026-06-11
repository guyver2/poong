use crate::game::world::GameWorld;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    response::Response,
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use uuid::Uuid;

use super::sse::UiUpdate;

#[derive(Clone)]
pub struct AppState {
    pub world: Arc<RwLock<GameWorld>>,
    pub ui_tx: broadcast::Sender<UiUpdate>,
    pub tick_tx: broadcast::Sender<GameSnapshot>,
}

#[derive(Deserialize)]
pub struct WsQuery {
    pub player_id: Uuid,
}

#[derive(Deserialize)]
struct InputMsg {
    #[serde(rename = "type")]
    msg_type: String,
    dir: i8,
}

#[derive(Serialize, Clone)]
pub struct GameSnapshot {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub tick: u64,
    pub sides: usize,
    pub self_id: Uuid,
    pub self_edge: usize,
    pub players: Vec<PlayerSnapshot>,
    pub balls: Vec<BallSnapshot>,
    pub paddles: Vec<PaddleSnapshot>,
    pub vertices: Vec<[f64; 2]>,
}

#[derive(Serialize, Clone)]
pub struct PlayerSnapshot {
    pub id: Uuid,
    pub name: String,
    pub color: String,
    pub edge: usize,
    pub score: u32,
}

#[derive(Serialize, Clone)]
pub struct BallSnapshot {
    pub owner_id: Uuid,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
}

#[derive(Serialize, Clone)]
pub struct PaddleSnapshot {
    pub player_id: Uuid,
    pub t: f64,
}

pub fn build_snapshot(world: &GameWorld, self_id: Uuid) -> Option<GameSnapshot> {
    let self_player = world.players.iter().find(|p| p.id == self_id && p.connected)?;
    Some(GameSnapshot {
        msg_type: "state".into(),
        tick: world.tick,
        sides: world.sides(),
        self_id,
        self_edge: self_player.edge,
        players: world
            .connected_players()
            .into_iter()
            .map(|p| PlayerSnapshot {
                id: p.id,
                name: p.name.clone(),
                color: p.color.clone(),
                edge: p.edge,
                score: p.score,
            })
            .collect(),
        balls: world
            .balls
            .iter()
            .filter(|b| world.players.iter().any(|p| p.id == b.owner_id && p.connected))
            .map(|b| BallSnapshot {
                owner_id: b.owner_id,
                x: b.x,
                y: b.y,
                vx: b.vx,
                vy: b.vy,
            })
            .collect(),
        paddles: world
            .connected_players()
            .into_iter()
            .map(|p| PaddleSnapshot {
                player_id: p.id,
                t: p.paddle_t,
            })
            .collect(),
        vertices: world
            .polygon
            .vertices
            .iter()
            .map(|v| [v.x, v.y])
            .collect(),
    })
}

pub async fn ws_handler(
    ws: WebSocketUpgrade,
    State(st): State<AppState>,
    Query(q): Query<WsQuery>,
) -> Response {
    ws.on_upgrade(move |socket| handle_socket(socket, st, q.player_id))
}

async fn handle_socket(socket: WebSocket, st: AppState, player_id: Uuid) {
    let (mut sender, mut receiver) = socket.split();
    let mut tick_rx = st.tick_tx.subscribe();

    if st.world.read().await.players.iter().all(|p| p.id != player_id) {
        return;
    }

    let world = st.world.read().await;
    if let Some(snap) = build_snapshot(&world, player_id) {
        if let Ok(json) = serde_json::to_string(&snap) {
            let _ = sender.send(Message::Text(json.into())).await;
        }
    }

    let world = st.world.clone();
    let ui_tx = st.ui_tx.clone();
    let mut recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            if let Message::Text(text) = msg {
                if let Ok(input) = serde_json::from_str::<InputMsg>(&text) {
                    if input.msg_type == "input" {
                        world
                            .write()
                            .await
                            .set_input(player_id, input.dir);
                    }
                }
            } else if matches!(msg, Message::Close(_)) {
                break;
            }
        }
        world.write().await.leave(player_id);
        let _ = ui_tx.send(UiUpdate::Join);
    });

    loop {
        tokio::select! {
            msg = tick_rx.recv() => {
                match msg {
                    Ok(snap) if snap.self_id == player_id => {
                        if let Ok(json) = serde_json::to_string(&snap) {
                            if sender.send(Message::Text(json.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            _ = &mut recv_task => break,
        }
    }
}
