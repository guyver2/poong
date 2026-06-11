// 32 visually distinct player colors (WordSoup-style saturated hues)
const PLAYER_COLORS: [&str; 32] = [
    "#ff1744", "#2979ff", "#00e676", "#ffc400", "#7c5ce0", "#00bcd4", "#ff5722", "#8bc34a",
    "#e040fb", "#18ffff", "#ff6d00", "#69f0ae", "#536dfe", "#ff4081", "#64ffda", "#ffd740",
    "#b388ff", "#40c4ff", "#ff9e80", "#ccff90", "#82b1ff", "#ea80fc", "#a7ffeb", "#ffe57f",
    "#8c9eff", "#ff80ab", "#84ffff", "#ffd180", "#b9f6ca", "#448aff", "#ce93d8", "#a5d6a7",
];

pub fn player_color(index: usize) -> String {
    PLAYER_COLORS[index % PLAYER_COLORS.len()].to_string()
}

pub fn player_color_hex(index: usize) -> String {
    player_color(index)
}
