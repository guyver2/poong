mod config;
mod game;
mod transport;
mod ui;

use axum::{
    extract::State,
    http::StatusCode,
    response::{Html, IntoResponse, Json},
    routing::{get, post},
    Router,
};
use game::world::GameWorld;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tower_http::services::ServeDir;
use tracing_subscriber::EnvFilter;
use transport::sse::{events_handler, UiUpdate};
use transport::ws::{build_snapshot, ws_handler, AppState, GameSnapshot};
use uuid::Uuid;

#[derive(Deserialize)]
struct JoinRequest {
    player_id: Option<Uuid>,
}

#[derive(Serialize)]
struct JoinResponse {
    player_id: Uuid,
    name: String,
    color: String,
    edge: usize,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: String,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("poong=info".parse().unwrap()))
        .init();

    let world = Arc::new(RwLock::new(GameWorld::new()));
    let (ui_tx, _) = broadcast::channel(256);
    let (tick_tx, _) = broadcast::channel(256);
    let (kick_tx, _) = broadcast::channel(256);

    let state = AppState {
        world: world.clone(),
        ui_tx: ui_tx.clone(),
        tick_tx: tick_tx.clone(),
        kick_tx: kick_tx.clone(),
    };

    tokio::spawn(game::run_game_loop(
        world.clone(),
        ui_tx.clone(),
        kick_tx.clone(),
    ));
    tokio::spawn(tick_broadcaster(world.clone(), tick_tx));

    let app = Router::new()
        .route("/", get(index))
        .route("/join", post(join))
        .route("/events", get(sse_route))
        .route("/ws", get(ws_handler))
        .nest_service("/static", ServeDir::new("static"))
        .with_state(state);

    let addr = format!("0.0.0.0:{}", config::LISTEN_PORT);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("bind");
    tracing::info!("p∞ng listening on http://0.0.0.0:{}", config::LISTEN_PORT);
    axum::serve(listener, app).await.expect("serve");
}

async fn tick_broadcaster(world: Arc<RwLock<GameWorld>>, tick_tx: broadcast::Sender<GameSnapshot>) {
    let mut interval = tokio::time::interval(std::time::Duration::from_millis(
        config::TICK_MS * config::NETWORK_EVERY,
    ));
    loop {
        interval.tick().await;
        let snapshots = {
            let w = world.read().await;
            w.connected_players()
                .into_iter()
                .filter_map(|p| build_snapshot(&w, p.id))
                .collect::<Vec<_>>()
        };
        for snap in snapshots {
            let _ = tick_tx.send(snap);
        }
    }
}

async fn index() -> Html<&'static str> {
    Html(include_str!("../static/index.html"))
}

async fn join(
    State(st): State<AppState>,
    Json(body): Json<JoinRequest>,
) -> Result<Json<JoinResponse>, (StatusCode, Json<ErrorResponse>)> {
    let player = {
        let mut w = st.world.write().await;
        w.join(body.player_id).map_err(|e| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(ErrorResponse {
                    error: e.message().into(),
                }),
            )
        })?
    };
    let _ = st.ui_tx.send(UiUpdate::Join);
    Ok(Json(JoinResponse {
        player_id: player.id,
        name: player.name,
        color: player.color,
        edge: player.edge,
    }))
}

async fn sse_route(State(st): State<AppState>) -> impl IntoResponse {
    events_handler(st.world.clone(), st.ui_tx.subscribe()).await
}
