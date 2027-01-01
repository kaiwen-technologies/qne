//! Listens to the user (ADR-0019, ADR-0020). The microphone is open only while the main window shows it.
//! Neither sound nor text is stored or logged.

use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use qne_speech::{Mode, Recognizer, RecognizerFailed, Session};
use serde::{Deserialize, Serialize};
use tauri::{State, WebviewWindow};

use crate::{
    commands::Language,
    microphone::{self, Sound},
    speech_model::SpeechModel,
};

/// How long the interface may be silent before the microphone is closed.
const SHOWN: Duration = Duration::from_secs(5);
/// Between two looks at whether to stop.
const LOOK: Duration = Duration::from_millis(50);

/// Pieces of sound that wait for the model, about four seconds. More means that the computer is too
/// slow.
const WAITING: usize = 400;

/// Makes what turns sound into text, for one time of listening.
type Engine = Arc<dyn Fn(Language) -> Result<Box<dyn Recognizer>, RecognizerFailed> + Send + Sync>;
/// Whether there is a model. Without one nothing opens the microphone.
type Ready = Box<dyn Fn() -> bool + Send + Sync>;
type Microphone = Box<dyn Fn() -> Result<Sound, Error> + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Error {
    /// The user has not loaded a speech model.
    NoModel,
    /// It is listening already, or still works on what was said before.
    Busy,
    NoMicrophone,
    /// Windows keeps desktop apps from using the microphone.
    Denied,
    /// The microphone went away, or this computer is too slow.
    Interrupted,
    Cancelled,
    Failed,
}

impl From<RecognizerFailed> for Error {
    fn from(_: RecognizerFailed) -> Self {
        Self::Failed
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    Command,
    Dictation,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    /// The microphone is not open yet.
    #[default]
    Starting,
    Listening,
    /// The microphone is closed, and the last words are worked on.
    Finishing,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Progress {
    stage: Stage,
    seconds: u64,
    /// The longest that it will listen.
    limit: u64,
    /// How loud it is, from 0 to 1.
    level: f32,
    /// What was understood so far. It may still change.
    text: String,
}

/// One time of listening.
struct Turn {
    stop: AtomicBool,
    cancelled: AtomicBool,
    progress: Mutex<Progress>,
    asked: Mutex<Instant>,
}

pub struct Speech {
    ready: Ready,
    engine: Engine,
    microphone: Microphone,
    turn: Mutex<Option<Arc<Turn>>>,
    /// The thread of the model. It may outlive its turn, because nobody can stop a model.
    model: Mutex<Option<JoinHandle<()>>>,
}

/// Opens the microphone and returns what was said once it is closed again. The text is empty if
/// nothing was understood.
#[tauri::command]
pub async fn listen(
    speech: State<'_, Arc<Speech>>,
    purpose: Purpose,
    language: Language,
) -> Result<String, Error> {
    let speech = Arc::clone(&speech);
    let mode = match purpose {
        Purpose::Command => Mode::Command,
        Purpose::Dictation => Mode::Dictation,
    };
    let turn = speech.begin()?;
    let listening =
        tauri::async_runtime::spawn_blocking(move || speech.run(&turn, mode, language, SHOWN));
    listening.await.map_err(|_| Error::Failed)?
}

/// None while it is not listening. Asking keeps the microphone open: who does not ask does not
/// show it either.
#[tauri::command]
pub fn listening(window: WebviewWindow, speech: State<'_, Arc<Speech>>) -> Option<Progress> {
    if window.is_minimized().unwrap_or(true) {
        speech.stop();
    }
    speech.progress()
}

/// Closes the microphone and keeps what was said.
#[tauri::command]
pub fn stop_listening(speech: State<'_, Arc<Speech>>) {
    speech.stop();
}

/// Closes the microphone and forgets what was said.
#[tauri::command]
pub fn cancel_listening(speech: State<'_, Arc<Speech>>) {
    speech.cancel();
}

/// Forgets the turn, also after a panic.
struct Ended<'a>(&'a Speech);

impl Drop for Ended<'_> {
    fn drop(&mut self) {
        *self.0.turn() = None;
    }
}

impl Speech {
    pub fn new(model: Arc<SpeechModel>) -> Self {
        let shared = model.clone();
        // Read every time, so that it costs no memory while nobody speaks. The chosen model knows both
        // languages of Qne.
        let engine = move |_| (shared.open()).map_err(|_| RecognizerFailed)?.listen();
        Self::with(
            Box::new(move || model.is_installed()),
            Arc::new(engine),
            Box::new(microphone::open),
        )
    }

    fn with(ready: Ready, engine: Engine, microphone: Microphone) -> Self {
        Self {
            ready,
            engine,
            microphone,
            turn: Mutex::new(None),
            model: Mutex::new(None),
        }
    }

    fn turn(&self) -> MutexGuard<'_, Option<Arc<Turn>>> {
        lock(&self.turn)
    }

    fn stop(&self) {
        if let Some(turn) = &*self.turn() {
            turn.stop.store(true, Relaxed);
        }
    }

    pub fn cancel(&self) {
        if let Some(turn) = &*self.turn() {
            turn.cancelled.store(true, Relaxed);
        }
    }

    fn progress(&self) -> Option<Progress> {
        let turn = self.turn().clone()?;
        *lock(&turn.asked) = Instant::now();
        let progress = lock(&turn.progress).clone();
        Some(progress)
    }

    fn begin(&self) -> Result<Arc<Turn>, Error> {
        if !(self.ready)() {
            return Err(Error::NoModel);
        }
        let mut current = self.turn();
        let model = lock(&self.model);
        if current.is_some() || model.as_ref().is_some_and(|model| !model.is_finished()) {
            return Err(Error::Busy);
        }
        let turn = Arc::new(Turn {
            stop: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            progress: Mutex::default(),
            asked: Mutex::new(Instant::now()),
        });
        *current = Some(turn.clone());
        Ok(turn)
    }

    /// Owns the microphone and nothing that could take long. So it can close it at any moment, whatever
    /// the model does on its own thread.
    fn run(
        &self,
        turn: &Arc<Turn>,
        mode: Mode,
        language: Language,
        shown: Duration,
    ) -> Result<String, Error> {
        let _ended = Ended(self);
        lock(&turn.progress).limit = mode.limit().as_secs();
        let engine = self.engine.clone();
        let (events, news) = sync_channel(3);
        let (start, begin) = sync_channel(1);
        let (forward, pieces) = sync_channel(WAITING);
        let shared = turn.clone();
        *lock(&self.model) = Some(thread::spawn(move || {
            let work = || {
                // Before the microphone, because it may take a while, and nobody should speak to a
                // closed one.
                let recognizer = engine(language)?;
                let _ = events.send(Event::Ready);
                let Ok((rate, channels)) = begin.recv() else {
                    return Err(Error::Cancelled);
                };
                let session = Session::new(mode, rate, channels, recognizer)
                    .map_err(|_| Error::NoMicrophone)?;
                understand(session, &pieces, &shared, &events)
            };
            let _ = events.send(Event::Result(work()));
        }));

        // The microphone is not open yet.
        loop {
            turn.goes_on()?;
            if turn.stop.load(Relaxed) || !turn.is_shown(shown) {
                return Err(Error::Cancelled);
            }
            match news.recv_timeout(LOOK) {
                Ok(Event::Ready) => break,
                Ok(Event::Result(result)) => return result,
                Ok(Event::Pause) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Error::Failed),
            }
        }

        let sound = (self.microphone)()?;
        let started = Instant::now();
        let _ = start.send((sound.rate, sound.channels));
        lock(&turn.progress).stage = Stage::Listening;
        // If nobody shows it, what was said is kept: perhaps the window only hung for a moment.
        while !turn.stop.load(Relaxed) && started.elapsed() < mode.limit() && turn.is_shown(shown) {
            turn.goes_on()?;
            match news.try_recv() {
                Ok(Event::Pause) => break,
                Ok(Event::Result(result)) => return result,
                Ok(Event::Ready) | Err(_) => {}
            }
            match sound.pieces.recv_timeout(LOOK) {
                Ok(piece) => pass_on(&forward, piece)?,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Error::Interrupted),
            }
            // A gap would give wrong text.
            if sound.lost.load(Relaxed) {
                return Err(Error::Interrupted);
            }
            lock(&turn.progress).seconds = started.elapsed().as_secs();
        }
        let Sound {
            pieces: last,
            lost,
            _open,
            ..
        } = sound;
        drop(_open);
        {
            let mut progress = lock(&turn.progress);
            progress.stage = Stage::Finishing;
            progress.level = 0.0;
        }
        // Said before the microphone was closed.
        for piece in last.try_iter() {
            pass_on(&forward, piece)?;
        }
        if lost.load(Relaxed) {
            return Err(Error::Interrupted);
        }
        drop(forward);
        loop {
            turn.goes_on()?;
            match news.recv_timeout(LOOK) {
                Ok(Event::Result(result)) => return result,
                Ok(Event::Ready | Event::Pause) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Error::Failed),
            }
        }
    }
}

/// What the thread of the model tells.
enum Event {
    /// It can begin.
    Ready,
    /// The user seems to have finished.
    Pause,
    Result(Result<String, Error>),
}

fn pass_on(forward: &SyncSender<Vec<f32>>, piece: Vec<f32>) -> Result<(), Error> {
    match forward.try_send(piece) {
        Err(TrySendError::Full(_)) => Err(Error::Interrupted),
        // The model has given up. Its result says why.
        Ok(()) | Err(TrySendError::Disconnected(_)) => Ok(()),
    }
}

/// Works on the sound until there is no more.
fn understand(
    mut session: Session,
    pieces: &Receiver<Vec<f32>>,
    turn: &Turn,
    events: &SyncSender<Event>,
) -> Result<String, Error> {
    let mut paused = false;
    for piece in pieces {
        if turn.cancelled.load(Relaxed) {
            return Err(Error::Cancelled);
        }
        if !session.accept(&piece)? && !paused {
            paused = true;
            let _ = events.send(Event::Pause);
        }
        let mut progress = lock(&turn.progress);
        if progress.stage == Stage::Listening {
            progress.level = session.level();
        }
        if progress.text != session.text() {
            progress.text = session.text().to_owned();
        }
    }
    Ok(session.finish()?)
}

impl Turn {
    fn is_shown(&self, shown: Duration) -> bool {
        lock(&self.asked).elapsed() <= shown
    }

    fn goes_on(&self) -> Result<(), Error> {
        if self.cancelled.load(Relaxed) {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// With `QNE_DEV_SPEECH`, something stands in for the model and the microphone. It understands nothing:
/// whatever it gets, it answers with that text. The files of a model must be there all the same.
#[cfg(feature = "dev-modules")]
pub fn for_development(model: Arc<SpeechModel>) -> Speech {
    let Ok(text) = std::env::var("QNE_DEV_SPEECH") else {
        return Speech::new(model);
    };
    Speech::with(
        Box::new(move || model.is_installed()),
        Arc::new(move |_| Ok(Box::new(stand_in::Echo::new(text.clone())))),
        Box::new(|| Ok(stand_in::sound())),
    )
}

#[cfg(any(test, feature = "dev-modules"))]
mod stand_in {
    use std::{
        sync::{Arc, mpsc::sync_channel},
        thread,
        time::Duration,
    };

    use qne_speech::{Recognizer, RecognizerFailed};

    use crate::microphone::{Sound, WAITING};

    /// Gives the next word for every quarter of a second that it got.
    pub struct Echo {
        words: Vec<String>,
        heard: usize,
        shown: usize,
    }

    impl Echo {
        pub fn new(text: String) -> Self {
            Self {
                words: text.split_whitespace().map(str::to_owned).collect(),
                heard: 0,
                shown: 0,
            }
        }
    }

    impl Recognizer for Echo {
        fn accept(&mut self, samples: &[f32]) -> Result<Option<String>, RecognizerFailed> {
            self.heard += samples.len();
            let words = (self.heard / 4000).min(self.words.len());
            let news = words > self.shown;
            self.shown = words;
            Ok(news.then(|| self.words[..words].join(" ")))
        }

        fn finish(self: Box<Self>) -> Result<String, RecognizerFailed> {
            Ok(self.words.join(" "))
        }
    }

    /// A tone for a second and then silence, as fast as a microphone would give it.
    pub fn sound() -> Sound {
        let (send, pieces) = sync_channel(WAITING);
        thread::spawn(move || {
            for piece in 0.. {
                let loudness = if piece < 100 { 0.3 } else { 0.0 };
                let piece = (0..480)
                    .flat_map(|n| [(n as f32 * 0.026_18).sin() * loudness; 2])
                    .collect();
                if send.send(piece).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        });
        Sound {
            rate: 48_000,
            channels: 2,
            pieces,
            lost: Arc::default(),
            _open: Box::new(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not a model. While `stuck`, it does not return.
    struct Fake {
        open: Arc<AtomicBool>,
        stuck: Arc<AtomicBool>,
    }

    impl Recognizer for Fake {
        fn accept(&mut self, samples: &[f32]) -> Result<Option<String>, RecognizerFailed> {
            while self.stuck.load(Relaxed) {
                thread::sleep(Duration::from_millis(1));
            }
            Ok((!samples.is_empty()).then(|| "so far".into()))
        }

        fn finish(self: Box<Self>) -> Result<String, RecognizerFailed> {
            assert!(!self.open.load(Relaxed), "the microphone is still open");
            Ok("all of it".into())
        }
    }

    /// Tells whether a microphone is open.
    struct Open(Arc<AtomicBool>);

    impl Drop for Open {
        fn drop(&mut self) {
            self.0.store(false, Relaxed);
        }
    }

    struct Fixture {
        speech: Arc<Speech>,
        open: Arc<AtomicBool>,
        stuck: Arc<AtomicBool>,
        lost: Arc<AtomicBool>,
        speak: Arc<Mutex<Option<SyncSender<Vec<f32>>>>>,
    }

    fn fixture() -> Fixture {
        let [open, stuck, lost]: [Arc<AtomicBool>; 3] = Default::default();
        let speak = Arc::new(Mutex::new(None));
        let (seen, held) = (open.clone(), stuck.clone());
        let (opened, missing, given) = (open.clone(), lost.clone(), speak.clone());
        let speech = Speech::with(
            Box::new(|| true),
            Arc::new(move |_| {
                Ok(Box::new(Fake {
                    open: seen.clone(),
                    stuck: held.clone(),
                }))
            }),
            Box::new(move || {
                let (send, pieces) = sync_channel(10);
                *lock(&given) = Some(send);
                opened.store(true, Relaxed);
                Ok(Sound {
                    rate: 16_000,
                    channels: 1,
                    pieces,
                    lost: missing.clone(),
                    _open: Box::new(Open(opened.clone())),
                })
            }),
        );
        Fixture {
            speech: Arc::new(speech),
            open,
            stuck,
            lost,
            speak,
        }
    }

    fn wait(what: &str, mut test: impl FnMut() -> bool) {
        let started = Instant::now();
        while !test() {
            assert!(started.elapsed() < Duration::from_secs(10), "{what}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    impl Fixture {
        fn start(&self, shown: Duration) -> JoinHandle<Result<String, Error>> {
            let turn = self.speech.begin().unwrap();
            let speech = self.speech.clone();
            let listening =
                thread::spawn(move || speech.run(&turn, Mode::Dictation, Language::Tr, shown));
            wait("the microphone opens", || lock(&self.speak).is_some());
            listening
        }

        fn say(&self) {
            let speak = lock(&self.speak);
            speak.as_ref().unwrap().send(vec![0.2; 1600]).unwrap();
        }

        fn is_over(&self) {
            assert!(!self.open.load(Relaxed), "the microphone is closed");
            assert!(self.speech.progress().is_none());
            wait("it can be used again", || self.speech.begin().is_ok());
        }
    }

    #[test]
    fn without_a_model_the_microphone_is_never_opened() {
        let speech = Speech::with(
            Box::new(|| false),
            Arc::new(|_| panic!("there is none")),
            Box::new(|| panic!("it was opened")),
        );
        assert_eq!(speech.begin().err(), Some(Error::NoModel));
    }

    #[test]
    fn a_model_that_cannot_start_does_not_open_the_microphone() {
        let speech = Speech::with(
            Box::new(|| true),
            Arc::new(|_| Err(RecognizerFailed)),
            Box::new(|| panic!("it was opened")),
        );
        let turn = speech.begin().unwrap();
        let result = speech.run(&turn, Mode::Command, Language::En, SHOWN);
        assert_eq!(result, Err(Error::Failed));
    }

    #[test]
    fn stopping_closes_the_microphone_and_keeps_the_text() {
        let fixture = fixture();
        let listening = fixture.start(SHOWN);
        assert_eq!(fixture.speech.begin().err(), Some(Error::Busy));
        fixture.say();
        wait("a preview", || {
            fixture.speech.progress().unwrap().text == "so far"
        });
        let progress = fixture.speech.progress().unwrap();
        assert_eq!((progress.stage, progress.limit), (Stage::Listening, 300));
        assert!(fixture.open.load(Relaxed));
        fixture.speech.stop();
        assert_eq!(listening.join().unwrap(), Ok("all of it".into()));
        fixture.is_over();
    }

    #[test]
    fn cancelling_forgets_the_text() {
        let fixture = fixture();
        let listening = fixture.start(SHOWN);
        fixture.say();
        fixture.speech.cancel();
        assert_eq!(listening.join().unwrap(), Err(Error::Cancelled));
        fixture.is_over();
    }

    #[test]
    fn a_model_that_hangs_does_not_keep_the_microphone_open() {
        let fixture = fixture();
        fixture.stuck.store(true, Relaxed);
        let listening = fixture.start(SHOWN);
        fixture.say();
        fixture.speech.stop();
        wait("it finishes", || {
            fixture.speech.progress().unwrap().stage == Stage::Finishing
        });
        // Nobody is told so before it is true.
        assert!(!fixture.open.load(Relaxed), "the microphone is closed");
        fixture.speech.cancel();
        assert_eq!(listening.join().unwrap(), Err(Error::Cancelled));
        // A second model next to it would only make things worse.
        assert_eq!(fixture.speech.begin().err(), Some(Error::Busy));
        fixture.stuck.store(false, Relaxed);
        fixture.is_over();
    }

    #[test]
    fn a_model_that_is_too_slow_gives_no_text_with_gaps() {
        let fixture = fixture();
        fixture.stuck.store(true, Relaxed);
        let listening = fixture.start(SHOWN);
        let speak = lock(&fixture.speak).take().unwrap();
        while speak.send(vec![0.0; 160]).is_ok() {}
        assert_eq!(listening.join().unwrap(), Err(Error::Interrupted));
        fixture.stuck.store(false, Relaxed);
        fixture.is_over();
    }

    #[test]
    fn the_microphone_closes_when_nobody_shows_it() {
        let fixture = fixture();
        let listening = fixture.start(Duration::from_millis(500));
        // Longer than that, as long as somebody asks.
        for _ in 0..15 {
            thread::sleep(Duration::from_millis(50));
            assert!(fixture.speech.progress().is_some());
        }
        assert_eq!(listening.join().unwrap(), Ok("all of it".into()));
        fixture.is_over();
    }

    #[test]
    fn lost_sound_gives_no_text_even_if_the_user_stops_at_once() {
        let fixture = fixture();
        let listening = fixture.start(SHOWN);
        fixture.say();
        fixture.lost.store(true, Relaxed);
        fixture.speech.stop();
        assert_eq!(listening.join().unwrap(), Err(Error::Interrupted));
        fixture.is_over();
    }

    #[test]
    fn a_command_ends_by_itself() {
        let engine: Engine =
            Arc::new(|_| Ok(Box::new(stand_in::Echo::new("open settings".into()))));
        let speech = Speech::with(
            Box::new(|| true),
            engine,
            Box::new(|| Ok(stand_in::sound())),
        );
        let turn = speech.begin().unwrap();
        let started = Instant::now();
        let text = speech.run(&turn, Mode::Command, Language::En, Duration::from_secs(60));
        assert_eq!(text, Ok("open settings".into()));
        assert!(
            started.elapsed() > Duration::from_secs(2),
            "a tone and a pause"
        );
    }
}
