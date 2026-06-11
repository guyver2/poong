pub fn player_color(index: usize) -> String {
    let hue = (index as f64 * 360.0 / MAX_COLORS as f64) % 360.0;
    format!("hsl({hue:.0}, 75%, 55%)")
}

pub fn player_color_hex(index: usize) -> String {
    let hue = (index as f64 * 360.0 / MAX_COLORS as f64) % 360.0;
    hsl_to_hex(hue, 0.75, 0.55)
}

const MAX_COLORS: usize = 32;

fn hsl_to_hex(h: f64, s: f64, l: f64) -> String {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match h as i32 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    format!(
        "#{:02x}{:02x}{:02x}",
        ((r + m) * 255.0) as u8,
        ((g + m) * 255.0) as u8,
        ((b + m) * 255.0) as u8
    )
}
