pub const MAX_PLAYERS: usize = 32;
pub const MIN_SIDES: usize = 4;
pub const ARENA_RADIUS: f64 = 1.0;
pub const BALL_RADIUS: f64 = 0.014;
pub const PADDLE_HALF_FRAC: f64 = 0.125;
pub const PADDLE_THICKNESS_FRAC: f64 = 0.03;
/// Extra bounce angle (radians) at the paddle lip; 0 at center, full value at ±lip.
pub const PADDLE_MAX_DEFLECT: f64 = 0.9;
pub const BALL_SPEED: f64 = 0.009;
pub const PADDLE_SPEED: f64 = 0.013;
pub const TICK_MS: u64 = 16;
pub const NETWORK_EVERY: u64 = 2;
pub const RECONNECT_TTL_SECS: u64 = 30;
pub const IDLE_TIMEOUT_SECS: u64 = 60;
pub const ACTIVITY_LOG_MAX: usize = 200;
pub const LISTEN_PORT: u16 = 8197;
