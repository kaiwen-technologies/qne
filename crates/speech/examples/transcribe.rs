//! Writes down recordings, to measure a model (ADR-0020). Usage:
//! `transcribe <folder of the model> <list of recordings> <text file to write>`
//! A recording holds nothing but 32-bit numbers, 16,000 for a second. The list names one per line.

use std::{env, error::Error, fs, sync::Arc, time::Instant};

use qne_speech::{Model, ModelFiles, RATE};

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [folder, list, output] = arguments.as_slice() else {
        return Err("needs a model, a list and an output".into());
    };
    let read = |name: &str| fs::read(format!("{folder}/{name}"));
    let started = Instant::now();
    let model = Model::load(ModelFiles {
        encoder: read("encoder.int8.onnx")?,
        decoder: read("decoder.int8.onnx")?,
        joiner: read("joiner.int8.onnx")?,
        tokens: read("tokens.txt")?,
    })
    .map_err(|_| "not a usable model")?;
    println!("ready after {:?}", started.elapsed());

    let model = Arc::new(model);
    let (mut text, mut samples) = (String::new(), 0);
    let started = Instant::now();
    for recording in fs::read_to_string(list)?.lines() {
        let sound: Vec<f32> = (fs::read(recording)?.chunks_exact(4))
            .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            .collect();
        samples += sound.len();
        let mut listener = model.clone().listen().map_err(|_| "it cannot listen")?;
        // As it comes from a microphone.
        for piece in sound.chunks(160) {
            listener.accept(piece).map_err(|_| "it failed")?;
        }
        text += listener.finish().map_err(|_| "it failed")?.trim();
        text.push('\n');
    }
    let sound = samples as f64 / f64::from(RATE);
    let work = started.elapsed().as_secs_f64();
    println!(
        "{sound:.0} s of sound in {work:.0} s, {:.3} of real time",
        work / sound
    );
    Ok(fs::write(output, text)?)
}
