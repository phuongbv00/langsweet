//! How loud a source is, for the meters in the popup: they show what is being heard.

use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_millis(100);
/// Quieter than this is nothing, and louder than this is all of the meter, in dB of full scale.
const QUIET: f32 = -60.0;
const LOUD: f32 = -15.0;

/// Collects sound and tells its level, from 0 to 1, about ten times a second.
pub struct Meter {
    told: Instant,
    sum: f64,
    samples: usize,
}

impl Meter {
    pub fn new() -> Self {
        Self { told: Instant::now(), sum: 0.0, samples: 0 }
    }

    pub fn add(&mut self, samples: &[i16]) -> Option<f32> {
        self.sum += samples.iter().map(|&s| (f64::from(s) / 32768.0).powi(2)).sum::<f64>();
        self.samples += samples.len();
        if self.samples == 0 || self.told.elapsed() < EVERY {
            return None;
        }
        let level = level(self.sum / self.samples as f64);
        *self = Self::new();
        Some(level)
    }
}

/// Of sound with this mean square.
fn level(power: f64) -> f32 {
    let decibels = 10.0 * power.max(1e-12).log10() as f32;
    ((decibels - QUIET) / (LOUD - QUIET)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_is_empty_and_speech_is_seen() {
        let of = |amplitude: f64| level((amplitude / 32768.0).powi(2));
        assert_eq!((of(0.0), of(8.0), of(30000.0)), (0.0, 0.0, 1.0));
        assert!((0.4..0.9).contains(&of(1000.0)), "{}", of(1000.0));
    }
}
