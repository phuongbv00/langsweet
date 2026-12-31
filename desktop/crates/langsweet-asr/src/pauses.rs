//! Where to cut the audio, from how likely each chunk is speech.

/// Samples per chunk, as the voice detector wants them (32 ms).
pub const CHUNK: usize = 512;
const CHUNK_MS: usize = 32;

/// Speech starts above `ON` and lasts until the probability falls to `OFF`.
const ON: f32 = 0.5;
const OFF: f32 = 0.35;

/// Silence that ends a piece.
const PAUSE_MS: usize = 500;
/// After `LONG_MS` a shorter silence will do, and at `MAX_MS` it is cut in any case: a piece is
/// decoded again and again as a whole, so long ones cost more and more.
const LONG_MS: usize = 10_000;
const SHORT_PAUSE_MS: usize = 200;
const MAX_MS: usize = 25_000;
/// Silence within a piece after which another person may be speaking.
const TURN_MS: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    /// Nothing is being said.
    Silence,
    /// The first chunk of a piece.
    Start,
    Continue,
    /// Speech goes on after a short silence: perhaps someone else, in another language.
    Resume,
    /// The last chunk of a piece.
    End,
}

#[derive(Debug, Default)]
pub struct Pauses {
    voiced: bool,
    /// Length of the current piece; 0 outside one.
    length_ms: usize,
    quiet_ms: usize,
}

impl Pauses {
    pub fn next(&mut self, probability: f32) -> Cut {
        self.voiced = probability > ON || (self.voiced && probability > OFF);
        if self.length_ms == 0 {
            if !self.voiced {
                return Cut::Silence;
            }
            self.length_ms = CHUNK_MS;
            self.quiet_ms = 0;
            return Cut::Start;
        }
        self.length_ms += CHUNK_MS;
        let quiet_before = self.quiet_ms;
        self.quiet_ms = if self.voiced { 0 } else { self.quiet_ms + CHUNK_MS };
        let enough = if self.length_ms >= LONG_MS { SHORT_PAUSE_MS } else { PAUSE_MS };
        if self.quiet_ms >= enough || self.length_ms >= MAX_MS {
            self.length_ms = 0;
            return Cut::End;
        }
        if self.voiced && quiet_before >= TURN_MS { Cut::Resume } else { Cut::Continue }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Milliseconds at which pieces end, for stretches of (probability, ms).
    fn ends(stretches: &[(f32, usize)]) -> Vec<usize> {
        let mut pauses = Pauses::default();
        let mut now = 0;
        let mut ends = Vec::new();
        for &(probability, ms) in stretches {
            for _ in 0..ms / CHUNK_MS {
                now += CHUNK_MS;
                if pauses.next(probability) == Cut::End {
                    ends.push(now);
                }
            }
        }
        ends
    }

    #[test]
    fn cuts_at_a_pause_but_not_at_a_breath() {
        assert_eq!(ends(&[(0.0, 960), (0.9, 1920), (0.1, 320), (0.9, 960), (0.1, 960)]).len(), 1);
        assert_eq!(ends(&[(0.9, 960), (0.1, 960), (0.9, 960), (0.1, 960)]).len(), 2);
        assert!(ends(&[(0.1, 5000)]).is_empty());
        // Between the two thresholds, speech goes on but does not start.
        assert!(ends(&[(0.4, 2000)]).is_empty());
        assert!(ends(&[(0.9, 320), (0.4, 2000)]).is_empty());
    }

    #[test]
    fn long_speech_is_cut_sooner() {
        let long = ends(&[(0.9, 12_800), (0.1, 256), (0.9, 320)]);
        assert_eq!(long.len(), 1);
        assert_eq!(ends(&[(0.9, 60_000)]).len(), 2);
    }
}
