pub mod check;
pub mod key;
pub mod openrouter;
pub mod panel;
pub mod write;

/// Writes the essays. Must not be the same model as [`EDITOR`], so nothing grades its own work.
pub const WRITER: &str = "deepseek/deepseek-v4.1-flash";
/// Researches, outlines, checks and reviews.
pub const EDITOR: &str = "xiaomi/mimo-v2.6-pro";
