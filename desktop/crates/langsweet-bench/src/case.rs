//! A talk to test with: what is said, and how it should read in the other language.

use std::path::{Path, PathBuf};
use std::process::Command;

use langsweet_core::stt::audio::read_wav;
use serde::Deserialize;

pub const RATE: u32 = 16_000;
/// Between two lines of a spoken case.
const PAUSE_MS: usize = 700;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Case {
    #[serde(skip)]
    pub name: String,
    /// Ids as in `langsweet_core::translate::Language`.
    pub language: String,
    pub target: String,
    /// What makes the case hard, for people.
    #[serde(default)]
    #[allow(dead_code)]
    about: String,
    /// The user's note in the app.
    #[serde(default)]
    pub brief: String,
    pub lines: Vec<Said>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Said {
    pub text: String,
    /// One good translation, for the judge.
    pub translation: String,
    /// Each must be in the translation, in one of the forms separated by "|".
    #[serde(default)]
    pub terms: Vec<String>,
    /// macOS voice, when there is no recording.
    voice: Option<String>,
    /// Where it is in a recording; measured when the text is spoken by the Mac.
    #[serde(default)]
    pub start_ms: u64,
    #[serde(default)]
    pub end_ms: u64,
}

/// Every `*.json` in `folder` whose name contains `only`, with its sound: `<name>.wav` next to
/// it (then each line needs `startMs` and `endMs`), else spoken by the Mac's voices.
pub fn load(folder: &Path, only: &str, cache: &Path) -> Result<Vec<(Case, Vec<i16>)>, String> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)
        .map_err(|e| format!("{}: {e}", folder.display()))?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|e| e == "json") && path.to_string_lossy().contains(only))
        .collect();
    paths.sort();
    let mut cases = Vec::new();
    for path in paths {
        let failed = |e: String| format!("{}: {e}", path.display());
        let mut case: Case = serde_json::from_slice(&std::fs::read(&path).map_err(|e| failed(e.to_string()))?).map_err(|e| failed(e.to_string()))?;
        case.name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let sound = match std::fs::read(path.with_extension("wav")) {
            Ok(wav) if case.lines.iter().any(|l| l.end_ms <= l.start_ms) => {
                let _ = wav;
                return Err(failed("with a recording, every line needs startMs and endMs".into()));
            }
            Ok(wav) => read_wav(&wav, RATE).map_err(|e| failed(e.into()))?,
            Err(_) => speak(&mut case, &cache.join("voices")).map_err(failed)?,
        };
        cases.push((case, sound));
    }
    if cases.is_empty() { Err(format!("no case in {} matches \"{only}\"", folder.display())) } else { Ok(cases) }
}

fn speak(case: &mut Case, cache: &Path) -> Result<Vec<i16>, String> {
    std::fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    let default = match case.language.as_str() {
        "ja" => "Kyoko",
        "vi" => "Linh",
        _ => "Samantha",
    };
    let mut sound = vec![0; RATE as usize / 2];
    for (n, line) in case.lines.iter_mut().enumerate() {
        let voice = line.voice.as_deref().unwrap_or(default);
        let path = cache.join(format!("{}-{n}-{:016x}.wav", case.name, hash(&format!("{voice}\n{}", line.text))));
        if !path.exists() {
            let status = Command::new("say")
                .args(["-v", voice, "--file-format=WAVE", "--data-format=LEI16@16000", "-o"])
                .arg(&path)
                .arg(&line.text)
                .status()
                .map_err(|e| format!("there is no recording, and the voices of macOS are not here: {e}"))?;
            if !status.success() {
                return Err(format!("the voice {voice} did not work"));
            }
        }
        let spoken = read_wav(&std::fs::read(&path).map_err(|e| e.to_string())?, RATE)?;
        // The voices leave silence around the words.
        let loud = |sample: &i16| sample.unsigned_abs() > 300;
        let (Some(first), Some(last)) = (spoken.iter().position(loud), spoken.iter().rposition(loud)) else {
            return Err(format!("the voice {voice} said nothing"));
        };
        line.start_ms = ms(sound.len());
        sound.extend(&spoken[first..=last]);
        line.end_ms = ms(sound.len());
        sound.extend(std::iter::repeat_n(0, PAUSE_MS * RATE as usize / 1000));
    }
    Ok(sound)
}

fn ms(samples: usize) -> u64 {
    samples as u64 * 1000 / u64::from(RATE)
}

/// FNV-1a: stays the same between versions, unlike the standard library's.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_case_can_be_read() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("cases");
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "json") {
                let case: Case = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap_or_else(|e| panic!("{path:?}: {e}"));
                assert!(!case.lines.is_empty());
                // The reference itself must pass.
                for line in &case.lines {
                    assert!(line.terms.iter().all(|t| crate::score::has_term(&line.translation, t)), "{path:?}: {}", line.translation);
                }
            }
        }
    }
}
