//! Makes one channel with [`RATE`] samples per second out of what a microphone delivers.

use std::f64::consts::PI;

use crate::RATE;

/// How many zero crossings of the filter lie on each side. More is sharper and slower.
const CROSSINGS: f64 = 24.0;
/// Of half the lower rate. Leaves room for the filter to become silent.
const CUTOFF: f64 = 0.92;
/// Far above what microphones have. It bounds the size of the table.
const RATES: std::ops::RangeInclusive<u32> = 8_000..=384_000;
const MAX_CHANNELS: u16 = 64;

#[derive(Debug, PartialEq)]
pub struct UnsupportedSound;

pub struct Converter {
    channels: usize,
    /// One row for each place that a new sample can have between two old ones.
    filters: Vec<Vec<f32>>,
    /// For every `down` old samples there are `filters.len()` new ones.
    down: usize,
    /// Old samples that are still needed.
    kept: Vec<f32>,
    /// The next new sample: its first old one in `kept`, and its row.
    at: usize,
    row: usize,
}

impl Converter {
    pub fn new(rate: u32, channels: u16) -> Result<Self, UnsupportedSound> {
        if !RATES.contains(&rate) || !(1..=MAX_CHANNELS).contains(&channels) {
            return Err(UnsupportedSound);
        }
        let shared = greatest_common_divisor(rate, RATE);
        let (up, down) = ((RATE / shared) as usize, (rate / shared) as usize);
        // In cycles per old sample.
        let cutoff = CUTOFF * 0.5 * f64::from(rate.min(RATE)) / f64::from(rate);
        let side = (CROSSINGS / (2.0 * cutoff)).ceil() as usize;
        let filters = (0..up).map(|row| filter(row as f64 / up as f64, cutoff, side));
        Ok(Self {
            channels: channels.into(),
            filters: filters.collect(),
            down,
            // Silence, so that the first sound has something on its left.
            kept: vec![0.0; side - 1],
            at: 0,
            row: 0,
        })
    }

    /// Takes whole frames, with the channels next to each other. A part of a frame at the end is
    /// left out.
    pub fn convert(&mut self, sound: &[f32]) -> Vec<f32> {
        self.kept
            .extend(sound.chunks_exact(self.channels).map(|frame| {
                let mean = frame.iter().sum::<f32>() / self.channels as f32;
                // A broken driver must not reach the model.
                if mean.is_finite() {
                    mean.clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            }));
        let mut converted = Vec::new();
        while let Some(old) = (self.kept).get(self.at..self.at + self.filters[self.row].len()) {
            let filter = &self.filters[self.row];
            converted.push(old.iter().zip(filter).map(|(a, b)| a * b).sum());
            self.row += self.down;
            self.at += self.row / self.filters.len();
            self.row %= self.filters.len();
        }
        let done = self.at.min(self.kept.len());
        self.kept.drain(..done);
        self.at -= done;
        converted
    }
}

/// A low pass for a new sample that lies `offset` behind the old one in the middle.
fn filter(offset: f64, cutoff: f64, side: usize) -> Vec<f32> {
    let weights: Vec<f64> = (0..2 * side)
        .map(|index| {
            let distance = index as f64 - (side as f64 - 1.0) - offset;
            let x = 2.0 * PI * cutoff * distance;
            let wave = if x == 0.0 { 1.0 } else { x.sin() / x };
            let place = (distance / side as f64).clamp(-1.0, 1.0);
            // Blackman
            let window = 0.42 + 0.5 * (PI * place).cos() + 0.08 * (2.0 * PI * place).cos();
            wave * window
        })
        .collect();
    let sum: f64 = weights.iter().sum();
    weights.iter().map(|weight| (weight / sum) as f32).collect()
}

fn greatest_common_divisor(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        greatest_common_divisor(b, a % b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hertz: f64, seconds: f64) -> Vec<f32> {
        (0..(f64::from(rate) * seconds) as usize)
            .map(|n| (0.5 * (2.0 * PI * hertz * n as f64 / f64::from(rate)).sin()) as f32)
            .collect()
    }

    fn loudness(samples: &[f32]) -> f32 {
        // Without the ends, where silence meets the tone.
        let middle = &samples[samples.len() / 4..samples.len() * 3 / 4];
        (middle.iter().map(|sample| sample * sample).sum::<f32>() / middle.len() as f32).sqrt()
    }

    #[test]
    fn a_voice_stays_and_what_is_too_high_disappears() {
        let full = 0.5 / 2f32.sqrt();
        for rate in [8_000, 16_000, 22_050, 44_100, 48_000, 96_000, 192_000] {
            let convert = |hertz| {
                let sound = tone(rate, hertz, 1.0);
                let converted = Converter::new(rate, 1).unwrap().convert(&sound);
                let missing = RATE as usize - converted.len();
                assert!(missing < 200, "{rate}: {missing} samples are held back");
                converted
            };
            for hertz in [100.0, 1_000.0, 3_000.0] {
                let change = (loudness(&convert(hertz)) / full - 1.0).abs();
                assert!(change < 0.01, "{hertz} Hz at {rate}: {change}");
            }
            if rate > 22_050 {
                // It would come back as 7 kHz and 4 kHz.
                for hertz in [9_000.0, 12_000.0] {
                    let left = loudness(&convert(hertz)) / full;
                    assert!(left < 0.001, "{hertz} Hz at {rate}: {left}");
                }
            }
        }
    }

    #[test]
    fn a_tone_keeps_its_height() {
        let converted = (Converter::new(44_100, 1).unwrap()).convert(&tone(44_100, 440.0, 1.0));
        let rises = (converted.windows(2)).filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0);
        let rises = rises.count();
        assert!((437..=441).contains(&rises), "{rises}");
    }

    #[test]
    fn it_does_not_matter_how_the_sound_is_cut() {
        let sound = tone(44_100, 300.0, 0.5);
        let whole = Converter::new(44_100, 1).unwrap().convert(&sound);
        let mut converter = Converter::new(44_100, 1).unwrap();
        let mut pieces = Vec::new();
        for (index, piece) in sound.chunks(7).enumerate() {
            pieces.extend(converter.convert(piece));
            if index % 5 == 0 {
                pieces.extend(converter.convert(&[]));
            }
        }
        assert_eq!(whole, pieces);
        assert!(converter.kept.len() < 1000, "old sound is dropped");
    }

    #[test]
    fn channels_are_mixed_and_broken_samples_are_silent() {
        let mut converter = Converter::new(RATE, 2).unwrap();
        let sound: Vec<f32> = (0..RATE).flat_map(|_| [0.75, 0.25]).collect();
        let converted = converter.convert(&sound);
        assert!((converted[8_000] - 0.5).abs() < 0.001);

        let mut converter = Converter::new(RATE, 1).unwrap();
        let mut broken = vec![f32::NAN, f32::INFINITY, 1e30, -1e30];
        broken.extend([0.0; 200]);
        assert!(converter.convert(&broken).iter().all(|s| s.abs() < 2.0));
    }

    #[test]
    fn nonsense_from_a_driver_is_refused() {
        for (rate, channels) in [(0, 1), (7_999, 1), (400_000, 1), (48_000, 0), (48_000, 65)] {
            assert!(Converter::new(rate, channels).is_err(), "{rate} {channels}");
        }
    }
}
