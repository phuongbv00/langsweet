//! Sound as devices and files give it (any rate, any number of channels) into what speech
//! recognition wants: 16-bit mono at one rate.

use std::collections::VecDeque;

use super::PcmFrame;

/// Zero crossings of the filter on each side. More is sharper and slower; speech needs little.
const LOBES: f64 = 8.0;

/// Mixes the channels and changes the rate of a stream of sound, piece by piece.
pub struct Converter {
    channels: usize,
    /// Input samples per output sample.
    step: f64,
    /// Below both rates' limits, as a fraction of the input's rate.
    cutoff: f64,
    /// Input still needed, and where the next output sample is in it.
    input: VecDeque<f32>,
    position: f64,
    /// Samples of a frame (one per channel) that is not complete yet.
    partial: Vec<f32>,
}

impl Converter {
    pub fn new(from_rate: u32, channels: u16, to_rate: u32) -> Self {
        let (from, to) = (f64::from(from_rate.max(1)), f64::from(to_rate.max(1)));
        let mut converter =
            Self { channels: usize::from(channels.max(1)), step: from / to, cutoff: (to / from).min(1.0), input: VecDeque::new(), position: 0.0, partial: Vec::new() };
        // Silence before the start, so that the first sample has neighbours too.
        let reach = converter.reach();
        converter.input.extend(std::iter::repeat_n(0.0, reach));
        converter.position = reach as f64;
        converter
    }

    /// How many input samples on each side one output sample is made of.
    fn reach(&self) -> usize {
        (LOBES / self.cutoff).ceil() as usize
    }

    /// `samples` are interleaved, from -1 to 1. The end of the sound comes out with the next piece.
    pub fn push(&mut self, samples: &[f32]) -> PcmFrame {
        for &sample in samples {
            self.partial.push(sample);
            if self.partial.len() == self.channels {
                self.input.push_back(self.partial.iter().sum::<f32>() / self.channels as f32);
                self.partial.clear();
            }
        }
        let mut output = Vec::new();
        let reach = self.reach();
        while self.position as usize + reach + 1 < self.input.len() {
            output.push((self.sample(reach).clamp(-1.0, 1.0) * f64::from(i16::MAX)).round() as i16);
            self.position += self.step;
        }
        let used = (self.position as usize).saturating_sub(reach).min(self.input.len());
        self.input.drain(..used);
        self.position -= used as f64;
        output
    }

    /// The input at `position`, without what the new rate cannot hold (a windowed sinc filter).
    fn sample(&self, reach: usize) -> f64 {
        if self.step == 1.0 {
            return f64::from(self.input[self.position as usize]);
        }
        let center = self.position as usize;
        let (mut sum, mut weights) = (0.0, 0.0);
        for i in center.saturating_sub(reach)..=center + reach {
            let distance = i as f64 - self.position;
            let x = std::f64::consts::PI * distance * self.cutoff;
            let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
            let window = 0.5 + 0.5 * (std::f64::consts::PI * distance / (reach as f64 + 1.0)).cos();
            sum += f64::from(self.input[i]) * sinc * window;
            weights += sinc * window;
        }
        sum / weights
    }
}

/// A 16-bit PCM WAV file as 16-bit mono at `rate`.
pub fn read_wav(file: &[u8], rate: u32) -> Result<PcmFrame, &'static str> {
    const BAD: &str = "not a 16-bit PCM WAV file";
    if file.len() < 12 || &file[..4] != b"RIFF" || &file[8..12] != b"WAVE" {
        return Err(BAD);
    }
    let (mut rest, mut converter) = (&file[12..], None);
    while rest.len() >= 8 {
        let size = u32::from_le_bytes([rest[4], rest[5], rest[6], rest[7]]) as usize;
        let body = &rest[8..rest.len().min(size.saturating_add(8))];
        match &rest[..4] {
            b"fmt " if body.len() >= 16 => {
                let number = |at: usize| u16::from_le_bytes([body[at], body[at + 1]]);
                // 1: PCM; 0xFFFE: described further on, which is PCM for 16 bits.
                if !matches!(number(0), 1 | 0xFFFE) || number(14) != 16 {
                    return Err(BAD);
                }
                converter = Some(Converter::new(u32::from_le_bytes([body[4], body[5], body[6], body[7]]), number(2), rate));
            }
            b"data" => {
                let mut converter = converter.ok_or(BAD)?;
                let mut samples: Vec<f32> = body.chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).collect();
                // Pushes the end out.
                samples.extend(std::iter::repeat_n(0.0, converter.channels * 2 * (converter.reach() + 1)));
                return Ok(converter.push(&samples));
            }
            _ => {}
        }
        rest = rest.get(8 + size + size % 2..).unwrap_or_default();
    }
    Err(BAD)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frequency: f64, rate: u32, seconds: f64) -> Vec<f32> {
        (0..(f64::from(rate) * seconds) as usize)
            .map(|i| (0.5 * (std::f64::consts::TAU * frequency * i as f64 / f64::from(rate)).sin()) as f32)
            .collect()
    }

    fn loudness(samples: &[i16]) -> f64 {
        (samples.iter().map(|&s| (f64::from(s) / 32767.0).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
    }

    #[test]
    fn keeps_speech_and_drops_what_is_too_high() {
        for rate in [44_100, 48_000, 96_000, 8_000] {
            let output = Converter::new(rate, 1, 16_000).push(&tone(1000.0, rate, 1.0));
            assert!((output.len() as i64 - 16_000).abs() < 40, "{rate}: {}", output.len());
            assert!((loudness(&output) - 0.3535).abs() < 0.01, "{rate}: {}", loudness(&output));
        }
        // 12 kHz does not fit in 16 kHz: it must not come back as another tone.
        let output = Converter::new(48_000, 1, 16_000).push(&tone(12_000.0, 48_000, 1.0));
        assert!(loudness(&output) < 0.01, "{}", loudness(&output));
    }

    #[test]
    fn pieces_give_the_same_as_the_whole() {
        let mono = tone(440.0, 48_000, 0.2);
        let stereo: Vec<f32> = mono.iter().flat_map(|&s| [s * 2.0, 0.0]).collect();
        let whole = Converter::new(48_000, 1, 16_000).push(&mono);
        let mut converter = Converter::new(48_000, 2, 16_000);
        // 333 is odd: frames are cut in the middle.
        let pieces: Vec<i16> = stereo.chunks(333).flat_map(|piece| converter.push(piece)).collect();
        assert_eq!(whole, pieces);
    }

    #[test]
    fn reads_wav_files() {
        let mut file = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        file.extend(16_000u32.to_le_bytes());
        file.extend(32_000u32.to_le_bytes());
        file.extend([2, 0, 16, 0]);
        file.extend(b"LIST\x03\0\0\0abc\0data\x04\0\0\0");
        file.extend([0x00, 0x10, 0x00, 0xF0]);
        let samples = read_wav(&file, 16_000).unwrap();
        assert!((samples[0] - 0x1000).abs() <= 1 && (samples[1] + 0x1000).abs() <= 1, "{samples:?}");
        assert!(read_wav(b"RIFF", 16_000).is_err());
    }
}
