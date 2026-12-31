//! Runs a streaming Zipformer transducer (ADR-0020): an encoder that hears, a decoder that knows the
//! last two pieces of text, and a joiner that picks the next piece from both.

use std::sync::Arc;

use rten::{DataType, Dimension, NodeId, RunOptions, ThreadPool, Value, ValueOrView, ValueType};
use rten_tensor::prelude::*;

use crate::{
    Recognizer, RecognizerFailed,
    features::{BANDS, Features},
};

/// Text pieces that the decoder looks at.
const CONTEXT: usize = 2;
const BLANK: i32 = 0;
/// Says that a word begins.
const WORD: char = '\u{2581}';
/// Far more than any usable model has. They keep a wrong file from asking for all memory.
const MAX_FRAMES: usize = 1000;
const MAX_STATE: usize = 1 << 24;
/// More threads made it no faster in our measurements.
const THREADS: usize = 2;

/// The content of the files that make up a model.
pub struct ModelFiles {
    pub encoder: Vec<u8>,
    pub decoder: Vec<u8>,
    pub joiner: Vec<u8>,
    /// Lines of a text piece and its number.
    pub tokens: Vec<u8>,
}

/// The files do not belong to a model that this can run.
#[derive(Debug)]
pub struct BadModel;

pub struct Model {
    encoder: rten::Model,
    decoder: rten::Model,
    joiner: rten::Model,
    tokens: Vec<String>,
    /// Frames that the encoder looks at in one go.
    window: usize,
    /// Frames until the next look.
    step: usize,
    options: RunOptions,
}

impl Model {
    pub fn load(files: ModelFiles) -> Result<Self, BadModel> {
        let load = |bytes| rten::Model::load(bytes).map_err(bad);
        let encoder = load(files.encoder)?;
        let field = |name: &str| {
            let mut fields = encoder.metadata().fields();
            let (_, value) = fields.find(|(field, _)| *field == name)?;
            value.parse::<usize>().ok()
        };
        let (window, step) = (field("T").ok_or(BadModel)?, field("decode_chunk_len"));
        let step = step.ok_or(BadModel)?;
        if !(1..=MAX_FRAMES).contains(&window) || !(1..=window).contains(&step) {
            return Err(BadModel);
        }
        let mut options = RunOptions::default();
        options.thread_pool = Some(Arc::new(ThreadPool::with_num_threads(THREADS)));
        let model = Self {
            decoder: load(files.decoder)?,
            joiner: load(files.joiner)?,
            encoder,
            tokens: tokens(&files.tokens).ok_or(BadModel)?,
            window,
            step,
            options,
        };
        // So that a model that does not fit is found before the microphone opens.
        model.silence().ok_or(BadModel)?;
        Ok(model)
    }

    /// Listens from the beginning, with nothing heard yet.
    pub fn listen(self: Arc<Self>) -> Result<Box<dyn Recognizer>, RecognizerFailed> {
        Ok(Box::new(Listener {
            state: self.silence().ok_or(RecognizerFailed)?,
            context: self.context([-1, BLANK])?,
            text: Vec::new(),
            features: Features::new(),
            frames: Vec::new(),
            model: self,
        }))
    }

    /// What the encoder remembers before it has heard anything.
    fn silence(&self) -> Option<Vec<Value>> {
        let states = self.encoder.input_ids().get(1..)?;
        (states.iter())
            .map(|id| {
                let info = self.encoder.node_info(*id)?;
                let shape: Vec<usize> = (info.shape()?.iter())
                    .map(|size| match size {
                        Dimension::Fixed(size) => *size,
                        // How many are listened to at once.
                        Dimension::Symbolic(_) => 1,
                    })
                    .collect();
                let count = (shape.iter()).try_fold(1_usize, |all, size| all.checked_mul(*size))?;
                if count > MAX_STATE {
                    return None;
                }
                match info.dtype()? {
                    ValueType::Tensor(DataType::Float) => {
                        Value::from_shape(&shape, vec![0.0_f32; count]).ok()
                    }
                    ValueType::Tensor(DataType::Int32) => {
                        Value::from_shape(&shape, vec![0_i32; count]).ok()
                    }
                    _ => None,
                }
            })
            .collect()
    }

    fn context(&self, last: [i32; CONTEXT]) -> Result<Vec<f32>, RecognizerFailed> {
        let last = Value::from_shape(&[1, CONTEXT], last.to_vec()).map_err(failed)?;
        let [context] = self
            .run(&self.decoder, vec![last])?
            .try_into()
            .map_err(|_| RecognizerFailed)?;
        Ok(numbers(context)?.1)
    }

    fn run(&self, part: &rten::Model, inputs: Vec<Value>) -> Result<Vec<Value>, RecognizerFailed> {
        if inputs.len() != part.input_ids().len() {
            return Err(RecognizerFailed);
        }
        let inputs: Vec<(NodeId, ValueOrView)> = (part.input_ids().iter().copied())
            .zip(inputs.into_iter().map(ValueOrView::from))
            .collect();
        (part.run(inputs, part.output_ids(), Some(self.options.clone()))).map_err(failed)
    }
}

struct Listener {
    model: Arc<Model>,
    /// What the encoder remembers.
    state: Vec<Value>,
    /// What the decoder makes of the last pieces.
    context: Vec<f32>,
    /// Pieces of text so far.
    text: Vec<i32>,
    features: Features,
    /// Not worked on yet.
    frames: Vec<f32>,
}

impl Listener {
    /// Works on every complete window. True if there is more text now.
    fn listen(&mut self) -> Result<bool, RecognizerFailed> {
        let before = self.text.len();
        let (window, step) = (self.model.window, self.model.step);
        while self.frames.len() >= window * BANDS {
            let sound = self.frames[..window * BANDS].to_vec();
            self.frames.drain(..step * BANDS);
            let sound = Value::from_shape(&[1, window, BANDS], sound).map_err(failed)?;
            let inputs = std::iter::once(sound).chain(self.state.drain(..)).collect();
            let mut results = self.model.run(&self.model.encoder, inputs)?.into_iter();
            let (shape, heard) = numbers(results.next().ok_or(RecognizerFailed)?)?;
            self.state = results.collect();
            let width = *shape
                .last()
                .filter(|width| **width > 0)
                .ok_or(RecognizerFailed)?;
            for heard in heard.chunks_exact(width) {
                self.pick(heard)?;
            }
        }
        Ok(self.text.len() > before)
    }

    fn pick(&mut self, heard: &[f32]) -> Result<(), RecognizerFailed> {
        let row = |numbers: &[f32]| {
            Value::from_shape(&[1, numbers.len()], numbers.to_vec()).map_err(failed)
        };
        let inputs = vec![row(heard)?, row(&self.context)?];
        let results = self.model.run(&self.model.joiner, inputs)?;
        let scores = numbers(results.into_iter().next().ok_or(RecognizerFailed)?)?.1;
        let best = (scores.iter().enumerate())
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .ok_or(RecognizerFailed)?;
        let piece = self.model.tokens.get(best.0).ok_or(RecognizerFailed)?;
        // Names in angle brackets, such as `<blk>` and `<unk>`, are no text.
        if piece.starts_with('<') && piece.len() > 1 {
            return Ok(());
        }
        let before = self.text.last().copied().unwrap_or(BLANK);
        let piece = i32::try_from(best.0).map_err(failed)?;
        self.text.push(piece);
        self.context = self.model.context([before, piece])?;
        Ok(())
    }

    fn text(&self) -> String {
        let pieces = (self.text.iter()).filter_map(|piece| self.model.tokens.get(*piece as usize));
        pieces
            .map(String::as_str)
            .collect::<String>()
            .replace(WORD, " ")
    }
}

impl Recognizer for Listener {
    fn accept(&mut self, samples: &[f32]) -> Result<Option<String>, RecognizerFailed> {
        self.features.push(samples, &mut self.frames);
        Ok(self.listen()?.then(|| self.text()))
    }

    fn finish(mut self: Box<Self>) -> Result<String, RecognizerFailed> {
        // The encoder only works on whole windows, so silence fills the last one.
        let missing = self.model.window + self.model.step;
        self.features
            .push(&vec![0.0; missing * 160], &mut self.frames);
        self.listen()?;
        Ok(self.text())
    }
}

fn numbers(value: Value) -> Result<(Vec<usize>, Vec<f32>), RecognizerFailed> {
    match value {
        Value::FloatTensor(tensor) => Ok((tensor.shape().to_vec(), tensor.to_vec())),
        _ => Err(RecognizerFailed),
    }
}

/// The numbers must count up from zero, because they are the places of the model's scores.
fn tokens(file: &[u8]) -> Option<Vec<String>> {
    let lines = std::str::from_utf8(file).ok()?.lines().enumerate();
    lines
        .map(|(at, line)| {
            let (piece, number) = line.rsplit_once(' ')?;
            (number.parse() == Ok(at)).then(|| piece.to_owned())
        })
        .collect()
}

fn bad(error: impl std::fmt::Display) -> BadModel {
    eprintln!("speech: the model cannot be used: {error}");
    BadModel
}

/// The errors of the runtime name parts and shapes of the model, never what was said.
fn failed(error: impl std::fmt::Display) -> RecognizerFailed {
    eprintln!("speech: {error}");
    RecognizerFailed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A toy that knows two tones. `tests/model/make.py` says how it works.
    fn files() -> ModelFiles {
        ModelFiles {
            encoder: include_bytes!("../tests/model/encoder.onnx").to_vec(),
            decoder: include_bytes!("../tests/model/decoder.onnx").to_vec(),
            joiner: include_bytes!("../tests/model/joiner.onnx").to_vec(),
            tokens: include_bytes!("../tests/model/tokens.txt").to_vec(),
        }
    }

    fn tone(hertz: f32, seconds: f32) -> Vec<f32> {
        (0..(seconds * 16_000.0) as usize)
            .map(|n| (n as f32 * std::f32::consts::TAU * hertz / 16_000.0).sin() * 0.3)
            .collect()
    }

    fn listen(sound: &[f32], piece: usize) -> (Vec<String>, String) {
        let model = Arc::new(Model::load(files()).unwrap());
        let mut listener = model.listen().unwrap();
        let previews = (sound.chunks(piece))
            .filter_map(|piece| listener.accept(piece).unwrap())
            .collect();
        (previews, listener.finish().unwrap())
    }

    #[test]
    fn sound_becomes_text_step_by_step() {
        let mut sound = tone(250.0, 0.5);
        sound.extend(tone(3000.0, 0.5));
        sound.extend(vec![0.0; 8000]);
        let (previews, text) = listen(&sound, 480);
        assert_eq!(previews.first().unwrap(), " evet mer");
        assert_eq!(text, " evet merhaba dünya");
        assert_eq!(previews.last(), Some(&text));
        assert_eq!(listen(&sound, 5000).1, text, "however the sound is cut");
    }

    #[test]
    fn the_last_words_need_no_silence_after_them() {
        let mut sound = tone(250.0, 0.5);
        sound.extend(tone(3000.0, 0.06));
        assert_eq!(listen(&sound, 480).1, " evet merhaba dünya");
        assert_eq!(listen(&[], 480).1, " evet", "the toy says that to silence");
    }

    #[test]
    fn what_is_no_model_is_refused() {
        let broken: [fn(&mut ModelFiles); 5] = [
            |files| files.encoder.truncate(500),
            |files| files.encoder = files.joiner.clone(),
            |files| files.decoder = b"not a model".to_vec(),
            |files| files.tokens = b"<blk> 0\na 2\n".to_vec(),
            |files| files.tokens = vec![0xff],
        ];
        for (at, breaks) in broken.into_iter().enumerate() {
            let mut files = files();
            breaks(&mut files);
            assert!(Model::load(files).is_err(), "{at}");
        }
    }

    #[test]
    fn parts_that_do_not_fit_fail_without_a_panic() {
        let mut files = files();
        files.decoder = files.joiner.clone();
        let model = Arc::new(Model::load(files).unwrap());
        assert!(model.listen().is_err());
    }
}
