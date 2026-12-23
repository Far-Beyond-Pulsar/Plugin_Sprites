//! What a 2D world is drawn on by default.

/// What a 2D world is cleared to before it draws (a dark slate, in linear light) when the
/// level holds no `World2DComponent`; its background replaces it (drawn by the
/// grid pass).
pub const WORLD_BACKGROUND: [f32; 4] = [0.0075, 0.0090, 0.0120, 1.0];
