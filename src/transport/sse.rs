use crate::game::world::GameWorld;
use crate::ui::fragments::{announcement_html, build_ui_patches};
use async_stream::stream;
use axum::response::sse::{Event, KeepAlive, Sse};
use core::convert::Infallible;
use datastar::prelude::{ElementPatchMode, PatchElements};
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};

#[derive(Clone, Debug)]
pub enum UiUpdate {
    Score,
    Tick,
    Join,
}

pub fn patch_inner(selector: &str, html: String) -> Event {
    PatchElements::new(html)
        .selector(selector)
        .mode(ElementPatchMode::Inner)
        .write_as_axum_sse_event()
}

pub async fn events_handler(
    world: Arc<RwLock<GameWorld>>,
    mut ui_rx: broadcast::Receiver<UiUpdate>,
) -> Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>> {
    let stream = stream! {
        {
            let w = world.read().await;
            let (scoreboard, activity, count) = build_ui_patches(&w);
            yield Ok(patch_inner("#scoreboard", scoreboard));
            yield Ok(patch_inner("#activity-feed", activity));
            yield Ok(patch_inner("#player-count", count));
        }

        loop {
            match ui_rx.recv().await {
                Ok(UiUpdate::Score) | Ok(UiUpdate::Join) => {
                    let w = world.read().await;
                    let (scoreboard, activity, count) = build_ui_patches(&w);
                    yield Ok(patch_inner("#scoreboard", scoreboard));
                    yield Ok(patch_inner("#activity-feed", activity));
                    yield Ok(patch_inner("#player-count", count));

                    if let Some(last) = w.activity.last() {
                        if last.scorer_score > 0 && last.scorer_score % 5 == 0 {
                            yield Ok(patch_inner(
                                "#announcement",
                                announcement_html(&last.scorer_name, &last.scorer_color, last.scorer_score),
                            ));
                        }
                    }
                }
                Ok(UiUpdate::Tick) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    };

    Sse::new(stream).keep_alive(KeepAlive::default())
}
