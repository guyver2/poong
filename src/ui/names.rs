use rand::seq::SliceRandom;

const ADJECTIVES: &[&str] = &[
    "Swift", "Neon", "Cosmic", "Pixel", "Turbo", "Hyper", "Quantum", "Velvet", "Iron", "Solar",
    "Lunar", "Nova", "Prism", "Echo", "Blaze", "Frost", "Vivid", "Rapid", "Silent", "Bold",
];

const NOUNS: &[&str] = &[
    "Paddle", "Orb", "Edge", "Vertex", "Arc", "Spin", "Rally", "Pulse", "Vector", "Loop",
    "Shard", "Comet", "Drift", "Surge", "Glide", "Spark", "Wedge", "Prism", "Bolt", "Flux",
];

pub fn random_name() -> String {
    let mut rng = rand::thread_rng();
    let adj = ADJECTIVES.choose(&mut rng).unwrap();
    let noun = NOUNS.choose(&mut rng).unwrap();
    format!("{adj} {noun}")
}
