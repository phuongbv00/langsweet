//! LangSweet core: LLM providers and translation logic, independent of any UI.
//!
//! - [`llm`]: a generic streaming chat interface ([`llm::ChatProvider`]) with Claude and
//!   OpenAI-compatible implementations. Nothing in it is translation-specific, so other
//!   features (e.g. live meeting translation) can reuse it with multi-turn context.
//! - [`translate`]: languages, language detection, prompts and the [`translate::Translator`]
//!   that turns a [`translate::TranslateJob`] into a stream of events.
//! - [`screenshot`]: OCR lines → paragraphs, colours and the numbered-segment protocol used
//!   to translate a screenshot with text-only requests.
//! - [`stt`]: one interface to streaming speech-to-text providers, a scripted one for tests, and
//!   the checks every adapter must pass.
//! - [`live`]: a running talk: speech events in, lines with translations out, with the whole talk
//!   as context.

pub mod live;
pub mod llm;
pub mod screenshot;
pub mod stt;
pub mod translate;
