use crate::config::{BALL_RADIUS, PADDLE_HALF_FRAC, PADDLE_THICKNESS_FRAC};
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
    pub kick_tx: broadcast::Sender<Uuid>,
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
    pub paddle_half_frac: f64,
    pub paddle_thickness_frac: f64,
    pub ball_radius: f64,
    pub score_log: Vec<ScoreLogEntry>,
}

#[derive(Serialize, Clone)]
pub struct ScoreLogEntry {
    pub tick: u64,
    pub scorer_name: String,
    pub scorer_color: String,
    pub defender_name: String,
    pub defender_color: String,
    pub scorer_score: i32,
    pub defender_score: i32,
}

#[derive(Serialize, Clone)]
pub struct PlayerSnapshot {
    pub id: Uuid,
    pub name: String,
    pub color: String,
    pub edge: usize,
    pub score: i32,
}

#[derive(Serialize, Clone)]
pub struct BallSnapshot {
    pub id: Uuid,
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
                id: b.id,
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
        paddle_half_frac: PADDLE_HALF_FRAC,
        paddle_thickness_frac: PADDLE_THICKNESS_FRAC,
        ball_radius: BALL_RADIUS,
        score_log: world
            .activity
            .iter()
            .map(|e| ScoreLogEntry {
                tick: e.tick,
                scorer_name: e.scorer_name.clone(),
                scorer_color: e.scorer_color.clone(),
                defender_name: e.defender_name.clone(),
                defender_color: e.defender_color.clone(),
                scorer_score: e.scorer_score,
                defender_score: e.defender_score,
            })
            .collect(),
    })
}

async fn send_snapshot(
    sender: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    world: &GameWorld,
    player_id: Uuid,
) {
    if let Some(snap) = build_snapshot(world, player_id) {
        if let Ok(json) = serde_json::to_string(&snap) {
            let _ = sender.send(Message::Text(json.into())).await;
        }
    }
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
    let mut kick_rx = st.kick_tx.subscribe();

    let ws_token = {
        let mut world = st.world.write().await;
        match world.register_ws(player_id) {
            Some(token) => token,
            None => return,
        }
    };
    let _ = st.ui_tx.send(UiUpdate::Join);

    {
        let world = st.world.read().await;
        send_snapshot(&mut sender, &world, player_id).await;
    }

    let world = st.world.clone();
    let ui_tx = st.ui_tx.clone();
    let mut disconnected = false;
    let mut kicked = false;

    loop {
        tokio::select! {
            msg = receiver.next() => {
                match msg {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(input) = serde_json::from_str::<InputMsg>(&text) {
                            if input.msg_type == "input" {
                                world.write().await.set_input(player_id, input.dir);
                            }
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        let _ = sender.send(Message::Pong(payload)).await;
                    }
                    Some(Ok(Message::Pong(_))) | Some(Ok(Message::Binary(_))) => {}
                    Some(Ok(Message::Close(_))) | None => {
                        disconnected = true;
                        break;
                    }
                    Some(Err(_)) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            tick = tick_rx.recv() => {
                match tick {
                    Ok(snap) if snap.self_id == player_id => {
                        if let Ok(json) = serde_json::to_string(&snap) {
                            if sender.send(Message::Text(json.into())).await.is_err() {
                                disconnected = true;
                                break;
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let world = st.world.read().await;
                        send_snapshot(&mut sender, &world, player_id).await;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            kick = kick_rx.recv() => {
                match kick {
                    Ok(id) if id == player_id => {
                        let _ = sender.send(Message::Text(
                            "{\"type\":\"kicked\",\"reason\":\"idle\"}".to_string().into(),
                        )).await;
                        kicked = true;
                        break;
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }

    if disconnected && !kicked {
        let left = world.write().await.unregister_ws(player_id, ws_token);
        if left {
            let _ = ui_tx.send(UiUpdate::Join);
        }
    }
}
