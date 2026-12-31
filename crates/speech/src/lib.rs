//! Turns sound into text (ADR-0019, ADR-0020). No model is included. Nothing here opens a microphone or
//! writes a file, and sound and text are never logged.

mod converter;
mod detector;
mod features;
mod model;
mod session;

pub use converter::{Converter, UnsupportedSound};
pub use detector::Detector;
pub use model::{BadModel, Model, ModelFiles};
pub use session::{Mode, Session};

/// Samples per second that a [`Recognizer`] gets, of one channel, between -1 and 1.
pub const RATE: u32 = 16_000;

/// The slot for a speech model. One is made for every time that Qne listens.
pub trait Recognizer: Send {
    /// Takes the next sound. Gives everything understood so far if that has changed; it is only a
    /// preview.
    fn accept(&mut self, samples: &[f32]) -> Result<Option<String>, RecognizerFailed>;

    /// There is no more sound. Gives the whole text.
    fn finish(self: Box<Self>) -> Result<String, RecognizerFailed>;
}

/// Carries no reason, because one could contain what was said.
#[derive(Debug, PartialEq)]
pub struct RecognizerFailed;
