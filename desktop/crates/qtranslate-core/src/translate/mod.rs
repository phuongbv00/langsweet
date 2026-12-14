//! Translation on top of [`crate::llm`].

pub mod language;
pub mod prompt;
mod translator;

pub use language::{Language, TranslationTarget, detect, secondary_for, target_for};
pub use prompt::PromptStyle;
pub use translator::{TranslateEvent, TranslateJob, translate};
