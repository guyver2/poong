use crate::config::{IDLE_TIMEOUT_SECS, NETWORK_EVERY, TICK_MS};
use crate::game::world::GameWorld;
use crate::transport::sse::UiUpdate;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use uuid::Uuid;

pub async fn run_game_loop(
    world: Arc<RwLock<GameWorld>>,
    ui_tx: broadcast::Sender<UiUpdate>,
    kick_tx: broadcast::Sender<Uuid>,
) {
    let mut interval = tokio::time::interval(std::time::Duration::from_millis(TICK_MS));
    let idle_timeout = std::time::Duration::from_secs(IDLE_TIMEOUT_SECS);
    loop {
        interval.tick().await;
        let (goals, kicked) = {
            let mut w = world.write().await;
            let goals = w.tick();
            let kicked = w.take_idle_players(idle_timeout);
            (goals, kicked)
        };

        for id in &kicked {
            let _ = kick_tx.send(*id);
        }
        if !kicked.is_empty() {
            let _ = ui_tx.send(UiUpdate::Join);
        }

        if !goals.goals.is_empty() {
            let _ = ui_tx.send(UiUpdate::Score);
        }

        {
            let w = world.read().await;
            if w.tick % NETWORK_EVERY == 0 {
                let _ = ui_tx.send(UiUpdate::Tick);
            }
        }
    }
}
