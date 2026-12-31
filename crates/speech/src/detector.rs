//! Tells a voice from silence by how loud it is compared to the noise around it. This is a rule and
//! not a model: it takes any sound that suddenly gets louder for a voice.

use crate::RATE;

/// 20 ms.
const PIECE: usize = RATE as usize / 50;
/// A voice is this much louder than the noise.
const LOUDER: f32 = 3.0;
/// Below this nothing is a voice.
const QUIET: f32 = 0.004;
/// Until the noise is known.
const FIRST_NOISE: f32 = 0.01;
/// Part of the way that the noise moves up in one piece. Slow, or a long word would become noise.
const RISE: f32 = 0.002;
/// So many loud pieces in a row are a voice; fewer are a click.
const START: u32 = 5;

pub struct Detector {
    noise: f32,
    loud: u32,
    sum: f32,
    filled: usize,
    spoken: bool,
    silent: u64,
    level: f32,
}

impl Default for Detector {
    fn default() -> Self {
        Self {
            noise: FIRST_NOISE,
            loud: 0,
            sum: 0.0,
            filled: 0,
            spoken: false,
            silent: 0,
            level: 0.0,
        }
    }
}

impl Detector {
    pub fn accept(&mut self, samples: &[f32]) {
        for sample in samples {
            self.sum += sample * sample;
            self.filled += 1;
            if self.filled == PIECE {
                self.piece((self.sum / PIECE as f32).sqrt());
                (self.sum, self.filled) = (0.0, 0);
            }
        }
    }

    fn piece(&mut self, level: f32) {
        self.level = level;
        let voice = level > (self.noise * LOUDER).max(QUIET);
        self.noise = if level < self.noise {
            level
        } else {
            self.noise + (level - self.noise) * RISE
        };
        self.loud = if voice { self.loud + 1 } else { 0 };
        if self.loud >= START {
            self.spoken = true;
            self.silent = 0;
        } else {
            self.silent += PIECE as u64;
        }
    }

    /// Somebody has spoken since the beginning.
    pub fn has_spoken(&self) -> bool {
        self.spoken
    }

    /// Samples since the last voice, or since the beginning.
    pub fn silent(&self) -> u64 {
        self.silent
    }

    /// How loud it is now, from 0 to 1.
    pub fn level(&self) -> f32 {
        self.level.min(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noise that is the same every time.
    fn noise(seconds: f32, loudness: f32) -> Vec<f32> {
        let mut state = 1u32;
        (0..(RATE as f32 * seconds) as usize)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state as f32 / u32::MAX as f32 * 2.0 - 1.0) * loudness
            })
            .collect()
    }

    #[test]
    fn a_voice_is_heard_above_quiet_and_loud_surroundings() {
        for around in [0.0, 0.002, 0.03] {
            let mut detector = Detector::default();
            detector.accept(&noise(1.0, around));
            assert!(!detector.has_spoken(), "{around}");
            detector.accept(&noise(1.0, 0.3));
            assert!(detector.has_spoken(), "{around}");
            assert_eq!(detector.silent(), 0);
            detector.accept(&noise(1.5, around));
            assert_eq!(detector.silent(), 24_000, "{around}");
        }
    }

    #[test]
    fn a_click_is_no_voice() {
        let mut detector = Detector::default();
        detector.accept(&noise(1.0, 0.002));
        detector.accept(&noise(0.05, 0.9));
        detector.accept(&noise(1.0, 0.002));
        assert!(!detector.has_spoken());
    }

    #[test]
    fn a_long_sentence_does_not_become_noise() {
        let mut detector = Detector::default();
        for _ in 0..20 {
            // Words with short gaps.
            detector.accept(&noise(0.8, 0.2));
            assert_eq!(detector.silent(), 0);
            detector.accept(&noise(0.2, 0.002));
        }
    }

    #[test]
    fn a_fan_that_starts_does_not_keep_the_microphone_open() {
        let mut detector = Detector::default();
        detector.accept(&noise(1.0, 0.002));
        detector.accept(&noise(15.0, 0.1));
        assert!(detector.silent() > 0, "{}", detector.silent());
    }
}
