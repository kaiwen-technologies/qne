use std::time::Duration;

use crate::{Converter, Detector, RATE, Recognizer, RecognizerFailed, UnsupportedSound};

/// Ends a command after somebody has spoken.
const PAUSE: u64 = RATE as u64 * 3 / 2;
/// Ends a command if nobody speaks.
const NOBODY: u64 = RATE as u64 * 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// Something to do. Ends when the user stops talking.
    Command,
    /// Text. Pauses belong to it.
    Dictation,
}

impl Mode {
    /// How long the microphone may be open at most.
    pub fn limit(self) -> Duration {
        Duration::from_secs(match self {
            Self::Command => 30,
            Self::Dictation => 5 * 60,
        })
    }
}

/// From the first sound to the text. Holds no sound itself.
pub struct Session {
    mode: Mode,
    converter: Converter,
    detector: Detector,
    recognizer: Box<dyn Recognizer>,
    text: String,
}

impl Session {
    pub fn new(
        mode: Mode,
        rate: u32,
        channels: u16,
        recognizer: Box<dyn Recognizer>,
    ) -> Result<Self, UnsupportedSound> {
        Ok(Self {
            mode,
            converter: Converter::new(rate, channels)?,
            detector: Detector::default(),
            recognizer,
            text: String::new(),
        })
    }

    /// Takes sound as the microphone delivers it. False once the user seems to have finished.
    pub fn accept(&mut self, sound: &[f32]) -> Result<bool, RecognizerFailed> {
        let samples = self.converter.convert(sound);
        self.detector.accept(&samples);
        if let Some(text) = self.recognizer.accept(&samples)? {
            self.text = tidy(&text);
        }
        let patience = if self.detector.has_spoken() {
            PAUSE
        } else {
            NOBODY
        };
        Ok(self.mode == Mode::Dictation || self.detector.silent() < patience)
    }

    /// How loud it is now, from 0 to 1.
    pub fn level(&self) -> f32 {
        self.detector.level()
    }

    /// What has been understood so far. May still change.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The whole text. Empty if nothing was understood.
    pub fn finish(self) -> Result<String, RecognizerFailed> {
        Ok(tidy(&self.recognizer.finish()?))
    }
}

/// A model may give anything. Its text goes into fields that the user trusts, so it holds no
/// characters that do something or cannot be seen.
fn tidy(text: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let visible: String = (text.chars())
        .map(|c| if hidden(c) { ' ' } else { c })
        .collect();
    visible.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not a model: it only counts what it got.
    #[derive(Default)]
    struct Counter(usize);

    impl Recognizer for Counter {
        fn accept(&mut self, samples: &[f32]) -> Result<Option<String>, RecognizerFailed> {
            self.0 += samples.len();
            Ok(Some(format!("{}\u{202e}\n s", self.0 / RATE as usize)))
        }

        fn finish(self: Box<Self>) -> Result<String, RecognizerFailed> {
            Ok(format!(" {} samples\u{0} ", self.0))
        }
    }

    const PIECE: usize = 480;

    /// Seconds until it ended by itself.
    fn listen(session: &mut Session, seconds: u32, loudness: f32) -> Option<f32> {
        for piece in 0..seconds * 100 {
            // 200 Hz
            let sound: Vec<f32> = (0..PIECE)
                .map(|n| (n as f32 * std::f32::consts::TAU / 240.0).sin() * loudness)
                .collect();
            if !session.accept(&sound).unwrap() {
                return Some(piece as f32 / 100.0);
            }
        }
        None
    }

    fn session(mode: Mode) -> Session {
        Session::new(mode, 48_000, 1, Box::new(Counter::default())).unwrap()
    }

    #[test]
    fn a_command_ends_with_a_pause() {
        let mut session = session(Mode::Command);
        assert_eq!(listen(&mut session, 2, 0.3), None);
        assert!(session.level() > 0.1);
        let pause = listen(&mut session, 5, 0.0).unwrap();
        assert!((1.4..1.7).contains(&pause), "{pause}");
        assert_eq!(session.text(), "3 s", "hidden characters are gone");
        let text = session.finish().unwrap();
        assert!(text.ends_with("samples"), "{text:?}");
    }

    #[test]
    fn a_command_ends_if_nobody_speaks() {
        let waited = listen(&mut session(Mode::Command), 20, 0.0).unwrap();
        assert!((7.9..8.2).contains(&waited), "{waited}");
    }

    #[test]
    fn dictation_goes_on_through_pauses() {
        let mut session = session(Mode::Dictation);
        assert_eq!(listen(&mut session, 1, 0.3), None);
        assert_eq!(listen(&mut session, 20, 0.0), None);
    }
}
