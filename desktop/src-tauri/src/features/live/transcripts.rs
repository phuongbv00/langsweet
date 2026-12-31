//! What was said, kept: every talk is a file in the app's local data folder, until the user
//! deletes it. Its minutes, written when the user asks, are a second file beside it, so that
//! saving one never overwrites the other. So are the user's notes, and the sound.

use std::path::{Path, PathBuf};

use langsweet_core::live::Line;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// Milliseconds since 1970 when the talk began, which is also its file's name.
pub type TranscriptId = u64;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Transcript {
    pub id: TranscriptId,
    pub source_language: String,
    pub target_language: String,
    /// The user's note about the talk.
    pub context: String,
    /// Time listened.
    pub duration_ms: u64,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Minutes {
    /// Markdown.
    pub text: String,
    /// How many lines the transcript had: with more now, the talk went on afterwards.
    pub lines: usize,
}

/// An entry of the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptInfo {
    pub id: TranscriptId,
    /// From the minutes, else how the talk begins.
    pub title: String,
    pub duration_ms: u64,
    pub has_minutes: bool,
    /// Still in the popup, so it may go on.
    pub current: bool,
}

/// The folder with the files.
#[derive(Clone)]
pub struct Store(pub PathBuf);

impl Store {
    pub fn save(&self, transcript: &Transcript) -> Result<(), String> {
        self.write(&self.path(transcript.id), transcript)
    }

    pub fn save_minutes(&self, id: TranscriptId, minutes: &Minutes) -> Result<(), String> {
        // It may have been deleted while they were written.
        if !self.path(id).exists() {
            return Err("This session was deleted.".into());
        }
        self.write(&self.minutes_path(id), minutes)
    }

    pub fn load(&self, id: TranscriptId) -> Result<Transcript, String> {
        read(&self.path(id)).ok_or_else(|| "This transcript cannot be read.".into())
    }

    pub fn minutes(&self, id: TranscriptId) -> Option<Minutes> {
        read(&self.minutes_path(id))
    }

    /// Newest first.
    pub fn list(&self, current: Option<TranscriptId>) -> Vec<TranscriptInfo> {
        let Ok(entries) = std::fs::read_dir(&self.0) else { return Vec::new() };
        let mut ids: Vec<TranscriptId> =
            entries.filter_map(|entry| entry.ok()?.file_name().to_str()?.strip_suffix(".json")?.parse().ok()).collect();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        let info = |id| {
            let transcript = self.load(id).ok()?;
            let minutes = self.minutes(id);
            Some(TranscriptInfo {
                id,
                title: title(&transcript, minutes.as_ref(), &self.notes(id)),
                duration_ms: transcript.duration_ms,
                has_minutes: minutes.is_some(),
                current: current == Some(id),
            })
        };
        ids.into_iter().filter_map(info).collect()
    }

    pub fn delete(&self, id: TranscriptId) -> Result<(), String> {
        self.discard(id);
        std::fs::remove_file(self.path(id)).map_err(|e| e.to_string())
    }

    /// Deletes all that belongs to talk `id` besides the transcript.
    pub fn discard(&self, id: TranscriptId) {
        for path in [self.minutes_path(id), self.notes_path(id), self.recording_path(id), self.compressed_path(id)] {
            let _ = std::fs::remove_file(path);
        }
    }

    /// What the user wrote during the talk or afterwards.
    pub fn notes(&self, id: TranscriptId) -> String {
        std::fs::read_to_string(self.notes_path(id)).unwrap_or_default()
    }

    pub fn save_notes(&self, id: TranscriptId, notes: &str) -> Result<(), String> {
        let path = self.notes_path(id);
        if notes.is_empty() {
            let _ = std::fs::remove_file(path);
            return Ok(());
        }
        let partial = path.with_extension("part");
        std::fs::create_dir_all(&self.0)
            .and_then(|()| std::fs::write(&partial, notes))
            .and_then(|()| std::fs::rename(&partial, path))
            .map_err(|e| e.to_string())
    }

    /// The sound of a talk that is over, if it was kept.
    pub fn sound(&self, id: TranscriptId) -> Option<PathBuf> {
        [self.compressed_path(id), self.recording_path(id)].into_iter().find(|path| path.exists())
    }

    /// The sound while the talk goes on.
    pub fn recording_path(&self, id: TranscriptId) -> PathBuf {
        self.0.join(format!("{id}.wav"))
    }

    pub fn compressed_path(&self, id: TranscriptId) -> PathBuf {
        self.0.join(format!("{id}.m4a"))
    }

    /// Talks whose sound is still as it was recorded.
    pub fn uncompressed(&self) -> Vec<TranscriptId> {
        let Ok(entries) = std::fs::read_dir(&self.0) else { return Vec::new() };
        entries.filter_map(|entry| entry.ok()?.file_name().to_str()?.strip_suffix(".wav")?.parse().ok()).collect()
    }

    fn notes_path(&self, id: TranscriptId) -> PathBuf {
        self.0.join(format!("{id}.notes.txt"))
    }

    fn path(&self, id: TranscriptId) -> PathBuf {
        self.0.join(format!("{id}.json"))
    }

    fn minutes_path(&self, id: TranscriptId) -> PathBuf {
        self.0.join(format!("{id}.minutes.json"))
    }

    fn write(&self, path: &Path, value: &impl Serialize) -> Result<(), String> {
        // Written aside first, so a file under its own name is always whole.
        let partial = path.with_extension("part");
        std::fs::create_dir_all(&self.0)
            .and_then(|()| std::fs::write(&partial, serde_json::to_vec(value)?))
            .and_then(|()| std::fs::rename(&partial, path))
            .map_err(|e| e.to_string())
    }
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn title(transcript: &Transcript, minutes: Option<&Minutes>, notes: &str) -> String {
    const LONGEST: usize = 80;
    let heading = minutes.and_then(|m| m.text.lines().find_map(|line| line.strip_prefix("# ")));
    let said = || transcript.lines.iter().map(|l| l.translation.as_deref().unwrap_or(&l.source)).find(|text| !text.is_empty());
    let noted = || notes.lines().find(|line| !line.trim().is_empty());
    let title = heading.or_else(said).or_else(noted).unwrap_or_default().trim();
    if title.chars().count() > LONGEST { title.chars().take(LONGEST).chain(['…']).collect() } else { title.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_lists_and_deletes() {
        let folder = std::env::temp_dir().join(format!("langsweet-transcripts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let store = Store(folder.clone());
        assert!(store.list(None).is_empty());

        let line = |source: &str, translation: Option<&str>| Line { source: source.into(), translation: translation.map(Into::into), ..Line::default() };
        let old = Transcript { id: 5, lines: vec![line("はい", None), line("x", Some("y"))], duration_ms: 9, ..Transcript::default() };
        let new = Transcript { id: 40, lines: vec![line("こんにちは", Some("Xin chào"))], ..Transcript::default() };
        store.save(&old).unwrap();
        store.save(&new).unwrap();
        store.save_minutes(5, &Minutes { text: "# Họp tiến độ\n\nx".into(), lines: 2 }).unwrap();
        std::fs::write(folder.join("7.json"), "{").unwrap(); // damaged: not listed

        assert_eq!(store.load(5).unwrap(), old);
        let list = store.list(Some(40));
        let short: Vec<_> = list.iter().map(|t| (t.id, t.title.as_str(), t.has_minutes, t.current)).collect();
        assert_eq!(short, [(40, "Xin chào", false, true), (5, "Họp tiến độ", true, false)]);

        store.save_notes(5, "Hỏi lại deadline").unwrap();
        std::fs::write(store.recording_path(5), "").unwrap();
        assert_eq!((store.notes(5).as_str(), store.uncompressed()), ("Hỏi lại deadline", vec![5]));
        assert_eq!(store.sound(5), Some(store.recording_path(5)));
        // Only notes: they are its title.
        store.save(&Transcript { id: 50, ..Transcript::default() }).unwrap();
        store.save_notes(50, "\nGọi cho Linh\nx").unwrap();
        assert_eq!(store.list(None)[0].title, "Gọi cho Linh");

        store.delete(5).unwrap();
        assert!(store.load(5).is_err() && store.minutes(5).is_none() && store.notes(5).is_empty() && store.sound(5).is_none());
        assert!(store.save_minutes(5, &Minutes::default()).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
