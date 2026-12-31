//! On-device speech-to-text in pure Rust with tinyasr, behind [`langsweet_core::stt`].
//!
//! tinyasr alone does not cut Japanese into sentences, and may drop one it has shown: it looks
//! for sentence ends at spaces, which Japanese has none of. So [`pauses`] cuts the audio, each
//! piece gets a session of its own, and [`transcript`] keeps sentences that disappear.

pub mod models;
mod pauses;
mod provider;
mod transcript;

pub use provider::TinyAsr;
