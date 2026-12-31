//! The speech model on this computer (ADR-0020). It is not part of Qne: the user loads it, sees what
//! it is and how large, and can remove it. Only exactly the files named here are ever used.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
};

use qne_core::ModuleId;
use qne_speech::{BadModel, Model, ModelFiles};
use reqwest::Url;
use sha2::{Digest as _, Sha256};
use tauri::State;

use crate::{download::Downloads, library::Error, network::Route};

/// A model that may be loaded.
#[derive(Clone)]
#[cfg_attr(feature = "dev-modules", derive(serde::Deserialize))]
pub struct Offer {
    name: String,
    /// Who made it.
    author: String,
    license: String,
    /// Where the files are. Ends in a slash, and names one fixed version.
    url: Url,
    /// Encoder, decoder, joiner and tokens, in this order.
    files: [File; 4],
}

#[derive(Clone)]
#[cfg_attr(feature = "dev-modules", derive(serde::Deserialize))]
struct File {
    name: String,
    size: u64,
    sha256: String,
}

impl Offer {
    /// Chosen by measuring (ADR-0020).
    pub fn chosen() -> Self {
        let file = |name: &str, size, sha256: &str| File {
            name: name.into(),
            size,
            sha256: sha256.into(),
        };
        Self {
            name: "zipformer-asr-turkish-v2".into(),
            author: "Ömer Aykılıç".into(),
            license: "Apache-2.0".into(),
            url: Url::parse(
                "https://huggingface.co/oayk/zipformer-asr-turkish-v2/resolve/\
                 555093f5506d3cb11d99f39e1bc947ea6d21a218/streaming-640ms/",
            )
            .expect("the address is valid"),
            files: [
                file(
                    "encoder.int8.onnx",
                    23_081_809,
                    "1befb2aff721cc0742d9fb10c628934b5559b39bc09379dd009f1dea5d4d740e",
                ),
                file(
                    "decoder.int8.onnx",
                    445_711,
                    "b338c2db65f6d204c6f64932b3ea7eeaf49e10983273100c2b9e3413fac32892",
                ),
                file(
                    "joiner.int8.onnx",
                    333_193,
                    "67bf0bb41dc2768e4ca5f2826e1a3c8153ac7ebcface1ac8c38c3b373528b197",
                ),
                file(
                    "tokens.txt",
                    12_592,
                    "c36bbc904e5578de3af599b0c713622205c488862be98cebe094e1c4c9906600",
                ),
            ],
        }
    }

    fn size(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }
}

pub struct SpeechModel {
    offer: Offer,
    folder: PathBuf,
    downloads: Downloads,
    /// Bytes of the files that are complete, while the others are loaded.
    loading: Mutex<Option<Arc<AtomicU64>>>,
    stopped: AtomicBool,
}

#[derive(serde::Serialize)]
pub struct Overview {
    name: String,
    author: String,
    license: String,
    /// The host that the files come from.
    host: String,
    /// Bytes on the disk, and to load.
    size: u64,
    installed: bool,
    /// Bytes that are here while it is being loaded.
    received: Option<u64>,
}

#[tauri::command]
pub fn speech_model(model: State<'_, Arc<SpeechModel>>) -> Overview {
    model.overview()
}

#[tauri::command]
pub async fn load_speech_model(model: State<'_, Arc<SpeechModel>>) -> Result<(), Error> {
    model.load().await
}

/// What was loaded stays, and the next attempt goes on from there.
#[tauri::command]
pub fn cancel_speech_model(model: State<'_, Arc<SpeechModel>>) {
    model.cancel();
}

#[tauri::command]
pub fn remove_speech_model(model: State<'_, Arc<SpeechModel>>) -> Result<(), Error> {
    model.remove()
}

/// Forgets that it is loading, also after a panic.
struct Done<'a>(&'a SpeechModel);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        *self.0.loading() = None;
    }
}

impl SpeechModel {
    pub fn new(offer: Offer, directory: &Path, route: Route) -> Self {
        Self {
            offer,
            folder: directory.join("speech-model"),
            downloads: Downloads::new(route),
            loading: Mutex::default(),
            stopped: AtomicBool::new(false),
        }
    }

    /// Whether every file is there. Whether they are the right ones is checked when they are read.
    pub fn is_installed(&self) -> bool {
        self.offer
            .files
            .iter()
            .all(|file| fs::metadata(self.path(file)).is_ok_and(|found| found.len() == file.size))
    }

    /// Reads the model. What is used is what was checked, whatever happens to the files meanwhile.
    pub fn open(&self) -> Result<Arc<Model>, BadModel> {
        let [encoder, decoder, joiner, tokens] = self.offer.files.each_ref().map(|file| {
            let path = self.path(file);
            let bytes = fs::read(&path).map_err(|error| {
                eprintln!("speech model: {error}");
                BadModel
            })?;
            if !file.is(&bytes) {
                eprintln!("speech model: {} was changed", file.name);
                // Now it can be loaded again.
                let _ = fs::remove_file(path);
                return Err(BadModel);
            }
            Ok(bytes)
        });
        let files = ModelFiles {
            encoder: encoder?,
            decoder: decoder?,
            joiner: joiner?,
            tokens: tokens?,
        };
        Model::load(files).map(Arc::new)
    }

    fn overview(&self) -> Overview {
        let complete = self.loading().clone();
        let offer = self.offer.clone();
        Overview {
            size: offer.size(),
            host: offer.url.host_str().unwrap_or_default().to_owned(),
            installed: complete.is_none() && self.is_installed(),
            received: complete.map(|complete| {
                let now = self.downloads.progress();
                complete.load(Relaxed) + now.map_or(0, |progress| progress.received())
            }),
            name: offer.name,
            author: offer.author,
            license: offer.license,
        }
    }

    async fn load(&self) -> Result<(), Error> {
        let complete = Arc::new(AtomicU64::new(0));
        {
            let mut loading = self.loading();
            if loading.is_some() {
                return Err(Error::Failed);
            }
            self.stopped.store(false, Relaxed);
            *loading = Some(complete.clone());
        }
        let _done = Done(self);
        // The downloads know what they load by the name of a module.
        let id: ModuleId = "kaiwen.speech".parse().map_err(failed)?;
        for file in &self.offer.files {
            // It may come between two files, when there is no download that it could stop.
            if self.stopped.load(Relaxed) {
                return Err(Error::Cancelled);
            }
            let path = self.path(file);
            if !fs::read(&path).is_ok_and(|bytes| file.is(&bytes)) {
                let url = self.offer.url.join(&file.name).map_err(failed)?;
                let part = self.folder.join(format!("{}.part", file.sha256));
                let finish = || file.move_into_place(&part, &path);
                (self.downloads.package(&id, &url, file.size, &part, finish)).await??;
            }
            complete.fetch_add(file.size, Relaxed);
        }
        Ok(())
    }

    fn cancel(&self) {
        self.stopped.store(true, Relaxed);
        self.downloads.cancel();
    }

    fn remove(&self) -> Result<(), Error> {
        let loading = self.loading();
        if loading.is_some() {
            return Err(Error::Failed);
        }
        match fs::remove_dir_all(&self.folder) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(failed(error)),
            _ => Ok(()),
        }
    }

    /// Named by its content, so that a file of another version is never taken for this one.
    fn path(&self, file: &File) -> PathBuf {
        self.folder.join(&file.sha256)
    }

    fn loading(&self) -> MutexGuard<'_, Option<Arc<AtomicU64>>> {
        self.loading.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl File {
    fn is(&self, bytes: &[u8]) -> bool {
        let digest: String = (Sha256::digest(bytes).iter())
            .map(|byte| format!("{byte:02x}"))
            .collect();
        digest == self.sha256
    }

    fn move_into_place(&self, part: &Path, path: &Path) -> Result<(), Error> {
        if !self.is(&fs::read(part).map_err(failed)?) {
            // Going on with it would never work.
            let _ = fs::remove_file(part);
            return Err(Error::Rejected);
        }
        fs::rename(part, path).map_err(failed)
    }
}

fn failed(error: impl std::fmt::Display) -> Error {
    eprintln!("speech model: {error}");
    Error::Failed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::tests::{Server, block, server};

    struct Setup {
        model: SpeechModel,
        server: Server,
        root: tempfile::TempDir,
    }

    const CONTENT: [&[u8]; 4] = [
        include_bytes!("../../../../crates/speech/tests/model/encoder.onnx"),
        include_bytes!("../../../../crates/speech/tests/model/decoder.onnx"),
        include_bytes!("../../../../crates/speech/tests/model/joiner.onnx"),
        include_bytes!("../../../../crates/speech/tests/model/tokens.txt"),
    ];

    /// Offers the toy of the speech crate.
    fn setup() -> Setup {
        let server = server(None);
        let root = tempfile::tempdir().unwrap();
        let offer = Offer {
            url: "https://api.example.com/v1/".parse().unwrap(),
            files: CONTENT.map(|bytes| File {
                name: format!("part-{}", bytes.len()),
                size: bytes.len() as u64,
                sha256: (Sha256::digest(bytes).iter())
                    .map(|byte| format!("{byte:02x}"))
                    .collect(),
            }),
            ..Offer::chosen()
        };
        Setup {
            model: SpeechModel::new(offer, root.path(), server.route.clone()),
            server,
            root,
        }
    }

    impl Setup {
        fn answer(&self, body: &[u8]) {
            let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n", body.len());
            let answer = [head.as_bytes(), body].concat();
            self.server.answers.send(answer).unwrap();
        }

        fn install(&self) {
            CONTENT.iter().for_each(|bytes| self.answer(bytes));
            assert_eq!(block(self.model.load()), Ok(()));
        }
    }

    #[test]
    fn it_is_loaded_checked_used_and_removed() {
        let setup = setup();
        assert!(!setup.model.is_installed());
        assert!(setup.model.open().is_err());
        setup.install();
        assert!(setup.server.request().starts_with("GET /v1/part-"));
        assert!(setup.model.overview().installed);
        assert!(setup.model.open().is_ok());

        setup.model.remove().unwrap();
        assert!(!setup.model.is_installed());
        assert!(!setup.root.path().join("speech-model").exists());
        setup.model.remove().unwrap();
    }

    #[test]
    fn a_wrong_file_is_refused_and_the_right_ones_stay() {
        let setup = setup();
        setup.answer(CONTENT[0]);
        let mut wrong = CONTENT[1].to_vec();
        wrong[100] ^= 1;
        setup.answer(&wrong);
        assert_eq!(block(setup.model.load()), Err(Error::Rejected));
        assert!(!setup.model.is_installed());
        // The first file is not loaded again.
        CONTENT[1..].iter().for_each(|bytes| setup.answer(bytes));
        assert_eq!(block(setup.model.load()), Ok(()));
        assert!(setup.model.is_installed());
    }

    #[test]
    fn a_file_that_was_changed_later_is_not_used() {
        let setup = setup();
        setup.install();
        let encoder = setup.model.path(&setup.model.offer.files[0]);
        let mut bytes = fs::read(&encoder).unwrap();
        bytes[2000] ^= 1;
        fs::write(&encoder, bytes).unwrap();
        assert!(setup.model.is_installed(), "the size is the same");
        assert!(setup.model.open().is_err());
        assert!(
            !setup.model.is_installed(),
            "so that it can be loaded again"
        );
    }

    #[test]
    fn the_chosen_model_names_one_version_and_its_content() {
        let offer = Offer::chosen();
        assert_eq!(offer.size(), 23_873_305);
        assert!(
            offer
                .url
                .join("tokens.txt")
                .unwrap()
                .path()
                .ends_with("/streaming-640ms/tokens.txt")
        );
        for file in offer.files {
            assert_eq!(file.sha256.len(), 64);
        }
    }

    /// Not on CI, which loads no models. Set `QNE_TEST_SPEECH_MODEL` to a folder with the chosen one.
    #[test]
    #[ignore = "needs the real model"]
    fn the_chosen_model_can_be_used() {
        let from = PathBuf::from(std::env::var_os("QNE_TEST_SPEECH_MODEL").unwrap());
        let root = tempfile::tempdir().unwrap();
        let model = SpeechModel::new(Offer::chosen(), root.path(), Route::default());
        fs::create_dir(&model.folder).unwrap();
        for file in &model.offer.files {
            fs::copy(from.join(&file.name), model.path(file)).unwrap();
        }
        let started = std::time::Instant::now();
        let mut listener = model.open().unwrap().listen().unwrap();
        println!("ready after {:?}", started.elapsed());
        listener.accept(&[0.0; 32_000]).unwrap();
        assert_eq!(listener.finish().unwrap(), "");
    }
}
