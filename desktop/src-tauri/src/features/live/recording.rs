//! The sound of a talk, kept on this computer beside its transcript: everything that is listened
//! to, mixed into one track. It is written as WAV while the talk goes on, so that a crash costs
//! nothing, and becomes a small AAC file afterwards.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Samples a second; the recognizer's rate, which is plenty for speech.
pub const RATE: u32 = 16_000;
const HEADER: usize = 44;
/// A track may be this far behind the others (a device that is being opened again); what it
/// brings later than that is left out.
const LATEST: usize = RATE as usize * 5;

pub struct Recorder(Mutex<State>);

struct State {
    file: BufWriter<File>,
    /// Samples in the file.
    written: u64,
    /// The sum of what the tracks brought after those.
    mix: VecDeque<i32>,
    /// How far each track is, in samples since the talk began.
    tracks: HashMap<u64, u64>,
    next: u64,
}

/// One thing that is listened to. Dropping it ends it.
pub struct Track {
    recorder: Arc<Recorder>,
    id: u64,
}

impl Recorder {
    pub fn create(path: &Path) -> io::Result<Arc<Self>> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut file = BufWriter::new(File::create(path)?);
        file.write_all(&header(0))?;
        Ok(Arc::new(Self(Mutex::new(State { file, written: 0, mix: VecDeque::new(), tracks: HashMap::new(), next: 0 }))))
    }

    /// A track that begins `offset_ms` after the beginning of the talk.
    pub fn track(self: &Arc<Self>, offset_ms: u64) -> Track {
        let mut state = self.0.lock().unwrap();
        let id = state.next;
        state.next += 1;
        state.tracks.insert(id, offset_ms * u64::from(RATE) / 1000);
        Track { recorder: self.clone(), id }
    }

    /// Makes the file complete as far as it is.
    pub fn sync(&self) -> io::Result<()> {
        let mut state = self.0.lock().unwrap();
        let written = state.written;
        state.file.seek(SeekFrom::Start(0))?;
        state.file.write_all(&header(written))?;
        state.file.seek(SeekFrom::End(0))?;
        state.file.flush()
    }
}

impl Track {
    pub fn add(&self, samples: &[i16]) {
        let mut state = self.recorder.0.lock().unwrap();
        let written = state.written;
        let Some(position) = state.tracks.get_mut(&self.id) else { return };
        let start = *position;
        *position += samples.len() as u64;
        // What is before `written` comes too late.
        let samples = &samples[(written.saturating_sub(start) as usize).min(samples.len())..];
        let at = start.saturating_sub(written) as usize;
        if state.mix.len() < at + samples.len() {
            state.mix.resize(at + samples.len(), 0);
        }
        for (sum, sample) in state.mix.range_mut(at..).zip(samples) {
            *sum += i32::from(*sample);
        }
        state.write();
    }
}

impl Drop for Track {
    fn drop(&mut self) {
        let mut state = self.recorder.0.lock().unwrap();
        state.tracks.remove(&self.id);
        state.write();
    }
}

impl State {
    /// Writes what every track has brought its part of.
    fn write(&mut self) {
        let ready = self.tracks.values().min().map_or(self.mix.len(), |&slowest| slowest.saturating_sub(self.written) as usize);
        let ready = ready.min(self.mix.len()).max(self.mix.len().saturating_sub(LATEST));
        let bytes: Vec<u8> =
            self.mix.drain(..ready).flat_map(|sum| (sum.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16).to_le_bytes()).collect();
        self.written += ready as u64;
        if let Err(error) = self.file.write_all(&bytes) {
            log::error!("could not write the recording: {error}");
        }
    }
}

/// Of a 16-bit mono WAV file.
fn header(samples: u64) -> [u8; HEADER] {
    let data = u32::try_from(samples * 2).unwrap_or(u32::MAX - 36);
    let mut header = [0; HEADER];
    let mut put = |at: usize, bytes: &[u8]| header[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"RIFF");
    put(4, &(data + 36).to_le_bytes());
    put(8, b"WAVEfmt ");
    put(16, &16u32.to_le_bytes());
    put(20, &1u16.to_le_bytes()); // PCM
    put(22, &1u16.to_le_bytes()); // mono
    put(24, &RATE.to_le_bytes());
    put(28, &(RATE * 2).to_le_bytes());
    put(32, &2u16.to_le_bytes());
    put(34, &16u16.to_le_bytes());
    put(36, b"data");
    put(40, &data.to_le_bytes());
    header
}

/// Makes `wav` into the much smaller `compressed` (about 15 MB an hour instead of 115), and
/// deletes it. If that fails, it stays as it is.
pub fn compress(wav: &Path, compressed: &Path) -> Result<(), String> {
    let partial = compressed.with_extension("part");
    let output = std::process::Command::new("/usr/bin/afconvert")
        .args(["-f", "m4af", "-d", "aac", "-b", "32000"])
        .arg(wav)
        .arg(&partial)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&partial);
        return Err(String::from_utf8_lossy(&output.stderr).trim().into());
    }
    std::fs::rename(&partial, compressed).and_then(|()| std::fs::remove_file(wav)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use langsweet_core::stt::audio::read_wav;

    use super::*;

    #[test]
    fn mixes_tracks_at_their_time() {
        let path = std::env::temp_dir().join(format!("langsweet-recording-{}.wav", std::process::id()));
        let recorder = Recorder::create(&path).unwrap();
        let (a, b) = (recorder.track(0), recorder.track(0));
        a.add(&[100; 1600]);
        a.add(&[i16::MAX; 1600]);
        recorder.sync().unwrap();
        // Nothing yet: the other track may still bring its part.
        assert_eq!(std::fs::metadata(&path).unwrap().len(), HEADER as u64);
        b.add(&[10; 800]);
        b.add(&[20; 2400]);
        drop((a, b));
        // Stopped, and started again at 300 ms.
        recorder.track(300).add(&[5; 160]);
        recorder.sync().unwrap();

        let file = std::fs::read(&path).unwrap();
        let samples: Vec<i16> = file[HEADER..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        assert_eq!((samples[0], samples[800], samples[1600]), (110, 120, i16::MAX));
        assert_eq!((samples[3200], samples[4799], samples[4800], samples.len()), (0, 0, 5, 4960));
        assert!(read_wav(&file, RATE).unwrap().len() >= 4960);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_track_that_hangs_does_not_hold_up_the_rest() {
        let path = std::env::temp_dir().join(format!("langsweet-recording-hang-{}.wav", std::process::id()));
        let recorder = Recorder::create(&path).unwrap();
        let (a, b) = (recorder.track(0), recorder.track(0));
        (0..100).for_each(|_| a.add(&[1; 1600]));
        assert_eq!(recorder.0.lock().unwrap().written as usize, 160_000 - LATEST);
        b.add(&[7; 1600]); // too late
        drop((a, b));
        recorder.sync().unwrap();
        assert!(std::fs::read(&path).unwrap()[HEADER..].chunks_exact(2).all(|sample| sample == [1, 0]));
        std::fs::remove_file(&path).unwrap();
    }
}
