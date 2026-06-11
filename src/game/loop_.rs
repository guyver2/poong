use crate::config::{NETWORK_EVERY, TICK_MS};
use crate::game::world::GameWorld;
use crate::transport::sse::UiUpdate;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};

pub async fn run_game_loop(world: Arc<RwLock<GameWorld>>, ui_tx: broadcast::Sender<UiUpdate>) {
    let mut interval = tokio::time::interval(std::time::Duration::from_millis(TICK_MS));
    loop {
        interval.tick().await;
        let goals = {
            let mut w = world.write().await;
            w.tick()
        };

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
