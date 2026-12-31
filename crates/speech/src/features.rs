//! The picture of the sound that the model was trained with: for every 10 ms, how loud 80 bands
//! are. It follows Kaldi's filter bank, because the model expects exactly that.

use std::f32::consts::PI;

/// Bands per frame.
pub const BANDS: usize = 80;
const SHIFT: usize = 160;
const WINDOW: usize = 400;
const FFT: usize = 512;
/// The first frame begins before the sound does; the missing part is the mirrored beginning.
const LEAD: usize = (WINDOW - SHIFT) / 2;
const LOWEST: f32 = 20.0;
const HIGHEST: f32 = 7600.0;

pub struct Features {
    /// Whether the mirrored lead is there.
    started: bool,
    /// Sound that later frames still need, from the beginning of the next frame on.
    sound: Vec<f32>,
    window: Vec<f32>,
    /// For every band the first FFT bin and the weights from there on.
    bands: Vec<(usize, Vec<f32>)>,
    twiddles: Vec<(f32, f32)>,
}

impl Features {
    pub fn new() -> Self {
        let mel = |hertz: f32| 1127.0 * (1.0 + hertz / 700.0).ln();
        let (low, high) = (mel(LOWEST), mel(HIGHEST));
        let step = (high - low) / (BANDS + 1) as f32;
        let bands = (0..BANDS)
            .map(|band| {
                let left = low + band as f32 * step;
                let (centre, right) = (left + step, left + 2.0 * step);
                let mut weights = (0..FFT / 2)
                    .map(|bin| mel(bin as f32 * 16_000.0 / FFT as f32))
                    .enumerate()
                    .filter(|(_, at)| *at > left && *at < right)
                    .map(|(bin, at)| {
                        let weight = if at <= centre { at - left } else { right - at };
                        (bin, weight / step)
                    })
                    .peekable();
                let first = weights.peek().map_or(0, |(bin, _)| *bin);
                (first, weights.map(|(_, weight)| weight).collect())
            })
            .collect();
        Self {
            started: false,
            sound: Vec::new(),
            window: (0..WINDOW)
                .map(|at| {
                    let turn = 2.0 * PI * at as f32 / (WINDOW - 1) as f32;
                    (0.5 - 0.5 * turn.cos()).powf(0.85)
                })
                .collect(),
            bands,
            twiddles: (0..FFT / 2)
                .map(|at| {
                    let turn = -2.0 * PI * at as f32 / FFT as f32;
                    (turn.cos(), turn.sin())
                })
                .collect(),
        }
    }

    /// Takes sound and appends the frames that are complete with it, [`BANDS`] numbers for each.
    pub fn push(&mut self, samples: &[f32], frames: &mut Vec<f32>) {
        self.sound.extend_from_slice(samples);
        if !self.started {
            if self.sound.len() < LEAD {
                return;
            }
            let lead: Vec<f32> = self.sound[..LEAD].iter().rev().copied().collect();
            self.sound.splice(0..0, lead);
            self.started = true;
        }
        let mut at = 0;
        while at + WINDOW <= self.sound.len() {
            self.frame(at, frames);
            at += SHIFT;
        }
        self.sound.drain(..at);
    }

    fn frame(&self, at: usize, frames: &mut Vec<f32>) {
        let sound = &self.sound[at..at + WINDOW];
        let mean = sound.iter().sum::<f32>() / WINDOW as f32;
        let mut real = [0.0_f32; FFT];
        let mut imaginary = [0.0_f32; FFT];
        let mut before = sound[0] - mean;
        for ((out, sample), window) in real.iter_mut().zip(sound).zip(&self.window) {
            let sample = sample - mean;
            *out = (sample - 0.97 * before) * window;
            before = sample;
        }
        self.fft(&mut real, &mut imaginary);
        for (first, weights) in &self.bands {
            let energy: f32 = weights
                .iter()
                .enumerate()
                .map(|(at, weight)| {
                    let bin = first + at;
                    weight * (real[bin] * real[bin] + imaginary[bin] * imaginary[bin])
                })
                .sum();
            frames.push(energy.max(f32::EPSILON).ln());
        }
    }

    fn fft(&self, real: &mut [f32; FFT], imaginary: &mut [f32; FFT]) {
        let bits = FFT.trailing_zeros();
        for at in 0..FFT {
            let other = at.reverse_bits() >> (usize::BITS - bits);
            if at < other {
                real.swap(at, other);
                imaginary.swap(at, other);
            }
        }
        let mut half = 1;
        while half < FFT {
            let stride = FFT / (2 * half);
            for start in (0..FFT).step_by(2 * half) {
                for at in 0..half {
                    let (cos, sin) = self.twiddles[at * stride];
                    let (even, odd) = (start + at, start + at + half);
                    let r = real[odd] * cos - imaginary[odd] * sin;
                    let i = real[odd] * sin + imaginary[odd] * cos;
                    (real[odd], imaginary[odd]) = (real[even] - r, imaginary[even] - i);
                    real[even] += r;
                    imaginary[even] += i;
                }
            }
            half *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rising tone, 0.1 seconds long.
    fn sound() -> Vec<f32> {
        (0..1600)
            .map(|n| n as f64 / 16_000.0)
            .map(|t| {
                (0.3 * (std::f64::consts::TAU * (300.0 + 20_000.0 * t) * t).sin() + 0.01) as f32
            })
            .collect()
    }

    #[test]
    fn frames_are_those_of_kaldi() {
        let mut frames = Vec::new();
        Features::new().push(&sound(), &mut frames);
        // From kaldi-native-fbank with 80 bands from 20 to 7600 Hz, no dither, and mirrored edges.
        let expected = [
            (0, [-4.937, -0.687, -0.017, -4.453, -5.819, -9.481]),
            (3, [-11.616, -14.606, -9.311, 4.957, -15.93, -15.942]),
            (7, [-15.283, -15.942, -15.942, -13.53, 0.553, -15.942]),
        ];
        for (frame, bands) in expected {
            for (band, expected) in [0, 10, 25, 40, 60, 79].into_iter().zip(bands) {
                let ours = frames[frame * BANDS + band];
                assert!(
                    (ours - expected).abs() < 0.02,
                    "{frame} {band}: {ours} {expected}"
                );
            }
        }
    }

    #[test]
    fn how_the_sound_is_cut_makes_no_difference() {
        let (mut whole, mut cut) = (Vec::new(), Vec::new());
        Features::new().push(&sound(), &mut whole);
        let mut features = Features::new();
        for piece in sound().chunks(77) {
            features.push(piece, &mut cut);
        }
        assert_eq!(whole.len(), 9 * BANDS);
        assert_eq!(whole, cut);
    }
}
