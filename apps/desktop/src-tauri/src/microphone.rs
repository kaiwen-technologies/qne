//! The only place that opens a microphone (ADR-0019).

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
    mpsc::{Receiver, SyncSender, sync_channel},
};

use cpal::{
    ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig,
    traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _},
};

use windows::Win32::Foundation::E_ACCESSDENIED;

use crate::speech::Error;

/// Pieces of sound that wait, of about 10 ms each. They are fetched at once.
pub const WAITING: usize = 100;

/// An open microphone. It is closed when this is dropped.
pub struct Sound {
    pub rate: u32,
    pub channels: u16,
    pub pieces: Receiver<Vec<f32>>,
    /// The microphone is gone, or a piece is missing.
    pub lost: Arc<AtomicBool>,
    pub _open: Box<dyn std::any::Any>,
}

/// Opens the one that Windows has as its default.
pub fn open() -> Result<Sound, Error> {
    let device = (cpal::default_host().default_input_device()).ok_or(Error::NoMicrophone)?;
    let supported = device.default_input_config().map_err(refused)?;
    let config = supported.config();
    let (send, pieces) = sync_channel(WAITING);
    let lost = Arc::new(AtomicBool::new(false));
    let stream = match supported.sample_format() {
        SampleFormat::F32 => stream::<f32>(&device, config, send, &lost),
        SampleFormat::I16 => stream::<i16>(&device, config, send, &lost),
        SampleFormat::I24 => stream::<cpal::I24>(&device, config, send, &lost),
        SampleFormat::I32 => stream::<i32>(&device, config, send, &lost),
        SampleFormat::U8 => stream::<u8>(&device, config, send, &lost),
        _ => return Err(Error::NoMicrophone),
    };
    let stream = stream.map_err(refused)?;
    stream.play().map_err(refused)?;
    Ok(Sound {
        rate: config.sample_rate,
        channels: config.channels,
        pieces,
        lost,
        _open: Box::new(stream),
    })
}

fn stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    send: SyncSender<Vec<f32>>,
    lost: &Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let (missing, gone) = (lost.clone(), lost.clone());
    device.build_input_stream(
        config,
        move |samples: &[T], _: &_| {
            let piece = samples.iter().map(|sample| sample.to_sample()).collect();
            if send.try_send(piece).is_err() {
                missing.store(true, Relaxed);
            }
        },
        move |error| {
            // `Xrun` is a gap of a few milliseconds. Ending a long dictation for it would be worse.
            let goes_on = [
                ErrorKind::DeviceChanged,
                ErrorKind::RealtimeDenied,
                ErrorKind::Xrun,
            ];
            if !goes_on.contains(&error.kind()) {
                eprintln!("microphone: {:?}", error.kind());
                gone.store(true, Relaxed);
            }
        },
        None,
    )
}

fn refused(error: cpal::Error) -> Error {
    eprintln!("microphone: {:?}", error.kind());
    if is_denied(&error) {
        Error::Denied
    } else {
        Error::NoMicrophone
    }
}

/// CPAL has a kind for this, but does not use it on Windows. The number of the error is only in the
/// message.
fn is_denied(error: &cpal::Error) -> bool {
    let number = format!("(os error {})", E_ACCESSDENIED.0);
    error.kind() == ErrorKind::PermissionDenied || error.to_string().contains(&number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_of_windows_is_recognized() {
        let error = |code| cpal::Error::from(windows::core::Error::from_hresult(code));
        assert!(is_denied(&error(E_ACCESSDENIED)));
        assert!(!is_denied(&error(windows::Win32::Foundation::E_FAIL)));
    }
}
