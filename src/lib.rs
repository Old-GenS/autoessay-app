pub mod check;
pub mod key;
pub mod openrouter;
pub mod panel;
pub mod write;

/// Write the essays unless the person picks a model. Shares no model with [`EDITOR`], so nothing
/// grades its own work.
///
/// All free. Free models are often busy, and OpenRouter then moves on to the next one in the list.
pub const WRITER: &[&str] = &["nvidia/nemotron-3-ultra-550b-a55b:free", "recursive/flint-v1.1:free"];
/// Research, outline, check and review unless the person picks a model.
pub const EDITOR: &[&str] =
    &["prime-intellect/intellect-4:free", "particle-ai/particle-1:free", "nvidia/nemotron-3.5-super-vl:free"];
