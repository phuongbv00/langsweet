//! qTranslate core: LLM providers and translation logic, independent of any UI.
//!
//! - [`llm`]: a generic streaming chat interface ([`llm::ChatProvider`]) with Claude and
//!   OpenAI-compatible implementations. Nothing in it is translation-specific, so other
//!   features (e.g. live meeting translation) can reuse it with multi-turn context.
//! - [`translate`]: languages, language detection, prompts and the [`translate::Translator`]
//!   that turns a [`translate::TranslateJob`] into a stream of events.

pub mod llm;
pub mod translate;
