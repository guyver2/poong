use crate::game::player::Player;
use crate::game::world::{ActivityEvent, GameWorld};

pub fn scoreboard_html(players: &[&Player]) -> String {
    let mut sorted: Vec<_> = players.iter().copied().collect();
    sorted.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.name.cmp(&b.name)));

    let rows: String = sorted
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let rank_class = if i == 0 { " score-row--first" } else { "" };
            format!(
                r#"<div class="score-row{rank_class}"><span class="score-dot" style="background:{color}"></span><span class="score-name">{name}</span><span class="score-val">{score}</span></div>"#,
                color = p.color,
                name = html_escape(&p.name),
                score = p.score,
            )
        })
        .collect();

    if rows.is_empty() {
        "<div class=\"score-empty\">No players yet</div>".to_string()
    } else {
        rows
    }
}

pub fn activity_html(events: &[ActivityEvent]) -> String {
    if events.is_empty() {
        return "<div class=\"activity-empty\">No goals yet</div>".to_string();
    }
    events
        .iter()
        .rev()
        .map(|e| {
            format!(
                r#"<div class="activity-row log-row"><span class="log-player" style="color:{scorer_color}">{scorer}</span><span class="log-delta log-delta--plus">+1</span><span class="log-sep">/</span><span class="log-player" style="color:{defender_color}">{defender}</span><span class="log-delta log-delta--minus">−1</span></div>"#,
                scorer_color = e.scorer_color,
                defender_color = e.defender_color,
                scorer = html_escape(&e.scorer_name),
                defender = html_escape(&e.defender_name),
            )
        })
        .collect()
}

pub fn player_count_html(connected: usize) -> String {
    format!("{connected}/32")
}

pub fn announcement_html(scorer_name: &str, scorer_color: &str, score: i32) -> String {
    format!(
        r#"<div class="announcement-toast" style="--actor-color:{color}"><strong>{name}</strong> reached {score} points!</div>"#,
        color = scorer_color,
        name = html_escape(scorer_name),
        score = score,
    )
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn build_ui_patches(world: &GameWorld) -> (String, String, String) {
    let players = world.connected_players();
    (
        scoreboard_html(&players),
        activity_html(&world.activity),
        player_count_html(players.len()),
    )
}
