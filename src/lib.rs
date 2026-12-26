pub mod check;
pub mod key;
pub mod mend;
pub mod openrouter;
pub mod panel;
pub mod papers;
pub mod request;
pub mod slop;
pub mod write;

/// Writes the essays unless the person picks a model. Never the same as [`EDITOR`], so nothing grades
/// its own work.
pub const WRITER: &str = "deepseek/deepseek-v4.1-flash-1214";
/// Researches, outlines, checks and reviews unless the person picks a model.
pub const EDITOR: &str = "xiaomi/mimo-v2.6-flash";

/// What the pick "free" stands for. Free models are often busy, and OpenRouter then moves on to the
/// next one in the list.
pub const FREE_WRITERS: &[&str] =
    &["nvidia/nemotron-3-ultra-550b-a55b:free", "z-ai/glm-5.3:free", "nvidia/nemotron-3.5-lightning:free"];
pub const FREE_EDITORS: &[&str] =
    &["prime-intellect/intellect-4:free", "particle-ai/particle-1:free", "nvidia/nemotron-3.5-super-vl:free"];
