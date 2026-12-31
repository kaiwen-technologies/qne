//! Work that modules asked for and the host does (ADR-0015): notifications at a time, and requests
//! whose answers go into a module's storage. No code of a module runs for it. Whether a module may
//! still do this is looked up when a job runs, not only when it was asked for.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use qne_background::{FETCH, NOTIFY, NewFetch, NewNotification, Notification};
use qne_core::{ModuleId, manifest::Capability};
use qne_jobs::{
    Backoff, ErrorClass, SystemClock,
    worker::{Attempt, Done, Failure, Registry},
};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager as _, State};
use tokio::sync::watch;

use crate::{
    modules::Modules,
    network::{self, Network},
    preferences,
    storage::{KEEP_FINISHED, Storage},
    toast::Toast,
};

const MAY_NOTIFY: &[Capability] = &[Capability::NotificationsShow];
/// The host makes a request and stores the answer, so a module needs all of these.
pub const MAY_FETCH: &[Capability] = &[
    Capability::JobsEnqueue,
    Capability::NetworkFetch,
    Capability::StorageModule,
];
/// Fewer than there are threads, so that slow servers cannot hold up a reminder.
const MAX_FETCHING: usize = 2;
/// The longest that a server can ask to wait.
const MAX_RETRY_AFTER: u64 = 60 * 60;
/// Messages to Windows from one module, or about missed ones.
const MESSAGES: usize = 5;
const MESSAGE_WINDOW: Duration = Duration::from_secs(60);
/// Of the newest notifications in the list.
const LISTED: u32 = 200;
/// Which modules may show their text outside Qne.
const TEXTS: &str = "module-notification-texts.json";

/// A call of `qne.notifications` or `qne.jobs`.
#[derive(Debug, PartialEq)]
pub enum Call {
    Notify(Notify),
    CancelNotification(Key),
    Fetch(Fetch),
    FetchState(Key),
    CancelFetch(Key),
}

#[derive(Debug, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notify {
    key: Option<String>,
    title: String,
    body: String,
    /// Milliseconds since 1970.
    at: Option<i64>,
}

#[derive(Debug, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    key: String,
}

#[derive(Debug, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fetch {
    key: String,
    url: String,
    headers: BTreeMap<String, String>,
    at: Option<i64>,
}

/// Answers a call of the module of this opening. Blocks.
pub fn run(
    storage: &Storage,
    modules: &Modules,
    instance: u64,
    call: Call,
) -> Result<Value, &'static str> {
    let clock = SystemClock;
    match call {
        Call::Notify(Notify {
            key,
            title,
            body,
            at,
        }) => {
            if let Some(key) = &key {
                check_key(key)?;
            }
            let new = NewNotification {
                key,
                title,
                body,
                at,
            };
            storage.work(modules, instance, MAY_NOTIFY, |database, module| {
                database
                    .write(move |tx| qne_background::notify(tx, &clock, &module, &new))
                    .map(|()| Value::Null)
            })
        }
        Call::CancelNotification(Key { key }) => {
            check_key(&key)?;
            storage.work(modules, instance, MAY_NOTIFY, |database, module| {
                database
                    .write(move |tx| qne_background::cancel_notification(tx, &module, &key))
                    .map(|()| Value::Null)
            })
        }
        Call::Fetch(Fetch {
            key,
            url,
            headers,
            at,
        }) => {
            check_key(&key)?;
            // Refused now rather than when nobody is there to see it.
            let grant = modules.network(instance).ok_or("denied")?;
            network::Request::get(url.clone(), headers.clone())
                .may_reach(&grant.hosts)
                .map_err(network::Failure::code)?;
            let new = NewFetch {
                key,
                url,
                headers,
                at,
            };
            storage.work(modules, instance, MAY_FETCH, |database, module| {
                database
                    .write(move |tx| qne_background::fetch(tx, &clock, &module, &new))
                    .map(|()| Value::Null)
            })
        }
        Call::FetchState(Key { key }) => {
            check_key(&key)?;
            storage.work(modules, instance, MAY_FETCH, |database, module| {
                let failed = database.read(|c| qne_background::fetch_failed(c, &module, &key))?;
                Ok(json!(failed.map(|failed| if failed {
                    "failed"
                } else {
                    "waiting"
                })))
            })
        }
        Call::CancelFetch(Key { key }) => {
            check_key(&key)?;
            storage.work(modules, instance, MAY_FETCH, |database, module| {
                database
                    .write(move |tx| qne_background::cancel_fetch(tx, &module, &key))
                    .map(|()| Value::Null)
            })
        }
    }
}

fn check_key(key: &str) -> Result<(), &'static str> {
    qne_module_data::check_key(key).map_err(|_| "invalid")
}

/// Where the jobs find the rest of Qne. While it starts, there is nothing yet, and they wait.
pub trait Host: Clone + Send + Sync + 'static {
    fn with<T>(&self, run: impl FnOnce(&Modules, &Network, &Storage, &Notices) -> T) -> Option<T>;
}

impl Host for AppHandle {
    fn with<T>(&self, run: impl FnOnce(&Modules, &Network, &Storage, &Notices) -> T) -> Option<T> {
        let (modules, network) = (self.try_state()?, self.try_state()?);
        let storage = self.try_state::<Arc<Storage>>()?;
        Some(run(&modules, &network, &storage, &*self.try_state()?))
    }
}

/// What the workers of a profile run.
pub fn registry(host: impl Host) -> Registry {
    let mut registry = Registry::default();
    let (finder, runner) = (host.clone(), host.clone());
    registry.jobs_of(
        NOTIFY,
        usize::MAX,
        move || {
            let found = finder.with(|modules, _, _, _| modules.that_may(MAY_NOTIFY));
            found.unwrap_or_default()
        },
        move |attempt| notify(&runner, attempt),
    );
    let finder = host.clone();
    registry.jobs_of(
        FETCH,
        MAX_FETCHING,
        move || {
            let found = finder.with(|modules, _, _, _| modules.that_may_fetch());
            found.unwrap_or_default()
        },
        move |attempt| {
            let run = |modules: &_, network: &_, storage: &_, _: &_| {
                fetch(modules, network, storage, attempt)
            };
            host.with(run).unwrap_or(Err(ErrorClass::Transient.into()))
        },
    );
    registry
}

fn row(attempt: &Attempt) -> Result<i64, Failure> {
    let row = attempt.job().payload_ref.parse();
    row.map_err(|_| ErrorClass::Permanent.into())
}

fn notify(host: &impl Host, attempt: &Attempt) -> Result<Done, Failure> {
    let id = row(attempt)?;
    // Before Windows is told, so that it is never told twice. If Qne ends in between, the
    // notification is only in the list.
    if let Some(shown) = attempt.write(move |tx| qne_background::show(tx, &SystemClock, id))? {
        host.with(|modules, _, _, notices| notices.announce(modules, &shown));
    }
    let job = attempt.job().id;
    Ok(Done::with(move |tx| {
        qne_background::purge(tx, &SystemClock, KEEP_FINISHED)?;
        qne_jobs::remove(tx, job)
    }))
}

fn fetch(
    modules: &Modules,
    network: &Network,
    storage: &Storage,
    attempt: &Attempt,
) -> Result<Done, Failure> {
    let id = row(attempt)?;
    let Some(wanted) = attempt.write(move |tx| qne_background::get_fetch(tx, id))? else {
        return Ok(Done::default());
    };
    let module = ModuleId::try_from(wanted.module).map_err(|_| ErrorClass::Permanent)?;
    let grant = (modules.background_network(&module)).ok_or(ErrorClass::Transient)?;
    let request = network::Request::get(wanted.url, wanted.headers);
    let answer = tauri::async_runtime::block_on(async {
        tokio::select! {
            answer = network.fetch(request, &grant) => Some(answer),
            () = stopped(attempt) => None,
        }
    });
    let answer = match answer.ok_or(Failure::Stopped)? {
        Ok(answer) => answer,
        Err(network::Failure::Denied | network::Failure::Invalid | network::Failure::TooLong) => {
            return Err(ErrorClass::Permanent.into());
        }
        Err(_) => return Err(ErrorClass::Transient.into()),
    };
    if answer.status == 429 || answer.status >= 500 {
        let asked = (answer.headers.iter())
            .find(|(name, _)| name == "retry-after")
            .and_then(|(_, value)| value.parse::<u64>().ok());
        return Err(asked.map_or(ErrorClass::Transient.into(), |seconds| {
            // Never sooner than otherwise, or the attempts would soon be used up.
            let usual = Backoff::default().delay(attempt.job().attempt);
            Failure::RetryAfter(usual.max(Duration::from_secs(seconds.min(MAX_RETRY_AFTER))))
        }));
    }
    // Whoever is about to change the module's data waits for this, or makes it end here. Not
    // waited for, because closing waits for this job.
    let _call = storage.try_call().ok_or(ErrorClass::Transient)?;
    // An answer that came before the module changed belongs to the version that asked.
    if grant.ended.is_cancelled() {
        return Err(ErrorClass::Transient.into());
    }
    let at = SystemTime::now().duration_since(UNIX_EPOCH);
    let stored = json!({
        "status": answer.status,
        "headers": answer.headers,
        "body": answer.body,
        "at": at.map_or(0, |time| time.as_millis() as i64),
    });
    let changes = BTreeMap::from([(wanted.key, Some(stored.to_string()))]);
    let full = Arc::new(AtomicBool::new(false));
    let was_full = Arc::clone(&full);
    let written = attempt.write(move |tx| {
        // It may have been cancelled or replaced meanwhile.
        if qne_background::get_fetch(tx, id)?.is_none() {
            return Ok(());
        }
        qne_module_data::write(tx, &module, &changes, qne_module_data::Limits::default()).map_err(
            |error| match error {
                qne_module_data::Error::Storage(error) => qne_jobs::Error::Storage(error),
                qne_module_data::Error::Sqlite(error) => qne_jobs::Error::Sqlite(error),
                qne_module_data::Error::Full | qne_module_data::Error::InvalidKey => {
                    was_full.store(true, Ordering::SeqCst);
                    qne_jobs::Error::InvalidState
                }
            },
        )?;
        qne_background::finish_fetch(tx, id)
    });
    match written {
        // Loading it again would not make room.
        Err(_) if full.load(Ordering::SeqCst) => Err(ErrorClass::Permanent.into()),
        result => {
            result?;
            // Nobody asks for it, and a module can make many.
            let job = attempt.job().id;
            Ok(Done::with(move |tx| qne_jobs::remove(tx, job)))
        }
    }
}

async fn stopped(attempt: &Attempt) {
    while !attempt.should_stop() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Tells the interface and Windows about new notifications.
pub struct Notices {
    /// Counts what was shown, for whoever waits for the next one.
    changed: watch::Sender<u64>,
    directory: PathBuf,
    texts: Mutex<BTreeSet<ModuleId>>,
    /// When Windows was told about a module, or about missed notifications.
    told: Mutex<BTreeMap<Option<String>, VecDeque<Instant>>>,
    toast: Box<dyn Fn(Toast) + Send + Sync>,
}

impl Notices {
    pub fn new(directory: &Path, toast: impl Fn(Toast) + Send + Sync + 'static) -> Self {
        Self {
            changed: watch::Sender::new(1),
            directory: directory.to_owned(),
            texts: Mutex::new(load_texts(directory)),
            told: Mutex::default(),
            toast: Box::new(toast),
        }
    }

    fn announce(&self, modules: &Modules, shown: &Notification) {
        self.changed.send_modify(|count| *count += 1);
        // Many can have been missed, and one message for all of them is enough.
        let (about, most) = if shown.missed {
            (None, 1)
        } else {
            (Some(shown.module.clone()), MESSAGES)
        };
        {
            let mut told = lock(&self.told);
            let times = told.entry(about).or_default();
            times.retain(|time| time.elapsed() < MESSAGE_WINDOW);
            if times.len() >= most {
                return;
            }
            times.push_back(Instant::now());
        }
        let turkish = preferences::is_turkish(&self.directory);
        if shown.missed {
            let text = if turkish {
                "Kaçırdığınız bildirimler var."
            } else {
                "You have missed notifications."
            };
            return (self.toast)(Toast::new("Qne", text));
        }
        let Ok(id) = ModuleId::try_from(shown.module.clone()) else {
            return;
        };
        let name = modules.name(&id, if turkish { "tr" } else { "en" });
        if lock(&self.texts).contains(&id) {
            let text = format!("{}\n{}", shown.title, shown.body);
            (self.toast)(Toast::new(&name, text.trim_end()));
        } else {
            let text = if turkish {
                "Yeni bir bildirim var."
            } else {
                "There is a new notification."
            };
            (self.toast)(Toast::new(&name, text));
        }
    }

    pub fn show_text(&self, id: &ModuleId, shown: bool) -> std::io::Result<()> {
        let mut texts = lock(&self.texts);
        let mut changed = texts.clone();
        if shown {
            changed.insert(id.clone());
        } else {
            changed.remove(id);
            // Even if that cannot be saved.
            *texts = changed.clone();
        }
        preferences::replace(
            &self.directory,
            TEXTS,
            &serde_json::to_vec_pretty(&changed)?,
        )?;
        *texts = changed;
        Ok(())
    }
}

/// If this is lost, Windows is told less.
fn load_texts(directory: &Path) -> BTreeSet<ModuleId> {
    let Ok(bytes) = fs::read(directory.join(TEXTS)) else {
        return BTreeSet::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        eprintln!("{TEXTS}: {error}");
        BTreeSet::new()
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(serde::Serialize)]
pub struct Overview {
    unread: i64,
    /// The newest first.
    items: Vec<Notification>,
    /// Modules whose text Windows may show.
    texts: BTreeSet<ModuleId>,
}

#[tauri::command(async)]
pub fn list_notifications(
    storage: State<'_, Arc<Storage>>,
    notices: State<'_, Notices>,
) -> Result<Overview, &'static str> {
    let (unread, items) = storage.with_database(|database| {
        database.read(|connection| {
            let items = qne_background::shown(connection, LISTED)?;
            Ok((qne_background::unread(connection)?, items))
        })
    })?;
    Ok(Overview {
        unread,
        items,
        texts: lock(&notices.texts).clone(),
    })
}

/// Marks this notification and all earlier ones as read.
#[tauri::command(async)]
pub fn read_notifications(storage: State<'_, Arc<Storage>>, last: i64) -> Result<(), &'static str> {
    storage.with_database(|database| database.write(move |tx| qne_background::mark_read(tx, last)))
}

/// Removes this notification, or also all earlier ones.
#[tauri::command(async)]
pub fn remove_notifications(
    storage: State<'_, Arc<Storage>>,
    id: i64,
    earlier: bool,
) -> Result<(), &'static str> {
    storage.with_database(|database| {
        database.write(move |tx| qne_background::remove_shown(tx, id, earlier))
    })
}

/// Lets Windows show what a module writes in its notifications, or only the module's name.
#[tauri::command(async)]
pub fn show_notification_text(
    notices: State<'_, Notices>,
    id: ModuleId,
    shown: bool,
) -> Result<(), String> {
    (notices.show_text(&id, shown)).map_err(|error| error.to_string())
}

/// Answers when there are other notifications than the caller has `seen`, or after a while. Waited
/// for by the interface: a script that Qne runs in the page would count as input of the user, and
/// modules could then write the clipboard.
#[tauri::command]
pub async fn wait_for_notifications(
    notices: State<'_, Notices>,
    seen: u64,
) -> Result<u64, &'static str> {
    let mut changed = notices.changed.subscribe();
    let new = changed.wait_for(|count| *count != seen);
    let found = tokio::time::timeout(MESSAGE_WINDOW, new).await;
    Ok(found.map_or(seen, |count| count.map_or(seen, |count| *count)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::{sync::OnceLock, thread};

    use super::*;
    use crate::{
        modules::tests::with_permissions,
        network::tests::{Seen, Server, server},
        storage,
    };

    const ID: &str = "test.one";
    const LONG: Duration = Duration::from_secs(20);
    const OK: &[u8] = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nhi";

    struct Parts {
        modules: Modules,
        network: Network,
        storage: Storage,
        notices: Notices,
        toasts: Arc<Mutex<Vec<Toast>>>,
        instance: u64,
        _files: [tempfile::TempDir; 2],
    }

    #[derive(Clone)]
    struct Fake(Arc<OnceLock<Parts>>);

    impl Host for Fake {
        fn with<T>(
            &self,
            run: impl FnOnce(&Modules, &Network, &Storage, &Notices) -> T,
        ) -> Option<T> {
            let parts = self.0.get()?;
            Some(run(
                &parts.modules,
                &parts.network,
                &parts.storage,
                &parts.notices,
            ))
        }
    }

    impl Fake {
        fn parts(&self) -> &Parts {
            self.0.get().unwrap()
        }

        fn call(&self, call: Call) -> Result<Value, &'static str> {
            let parts = self.parts();
            run(&parts.storage, &parts.modules, parts.instance, call)
        }

        fn stored(&self) -> Option<Value> {
            let parts = self.parts();
            let get = serde_json::from_value(json!({ "key": "answer" })).unwrap();
            let found = (parts.storage)
                .run(&parts.modules, parts.instance, storage::Call::Get(get))
                .unwrap();
            found
                .as_str()
                .map(|text| serde_json::from_str(text).unwrap())
        }

        fn listed(&self) -> Vec<Notification> {
            let list = |database: &qne_storage::Database| {
                database.read(|connection| qne_background::shown(connection, 100))
            };
            self.parts().storage.with_database(list).unwrap()
        }

        fn allow_network(&self, allowed: bool) {
            let parts = self.parts();
            let id = ID.parse().unwrap();
            (parts.modules)
                .allow_network(&id, allowed, |_| Ok(()))
                .unwrap();
            parts.storage.wake();
        }
    }

    impl Drop for Parts {
        fn drop(&mut self) {
            self.storage.close();
        }
    }

    fn all() -> Value {
        json!([
            { "capability": "notifications.show", "reasonKey": "module.name" },
            { "capability": "jobs.enqueue", "reasonKey": "module.name" },
            { "capability": "storage.module", "reasonKey": "module.name" },
            { "capability": "network.fetch", "reasonKey": "module.name", "hosts": ["api.example.com"] },
        ])
    }

    fn start(permissions: &Value, network: Network) -> Fake {
        let root = tempfile::tempdir().unwrap();
        let (files, modules) = with_permissions(&[ID], permissions);
        let host = Fake(Arc::default());
        let work = host.clone();
        let storage =
            Storage::with_work(root.path().join("profile"), move || registry(work.clone()));
        storage.create("for tests only").unwrap();
        let toasts = Arc::<Mutex<Vec<_>>>::default();
        let sent = Arc::clone(&toasts);
        let instance = modules.open(&ID.parse().unwrap()).unwrap().instance;
        let parts = Parts {
            notices: Notices::new(root.path(), move |toast| lock(&sent).push(toast)),
            modules,
            network,
            storage,
            toasts,
            instance,
            _files: [root, files],
        };
        assert!(host.0.set(parts).is_ok());
        host
    }

    fn until(mut test: impl FnMut() -> bool) {
        let end = Instant::now() + LONG;
        while !test() {
            assert!(Instant::now() < end, "it never happened");
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn note(title: &str) -> Call {
        Call::Notify(Notify {
            key: None,
            title: title.into(),
            body: "secret".into(),
            at: None,
        })
    }

    fn load(url: &str) -> Call {
        Call::Fetch(Fetch {
            key: "answer".into(),
            url: url.into(),
            headers: BTreeMap::new(),
            at: None,
        })
    }

    fn state(host: &Fake) -> Value {
        let key = "answer".into();
        host.call(Call::FetchState(Key { key })).unwrap()
    }

    const URL: &str = "https://api.example.com/a";

    fn online() -> (Server, Fake) {
        let server = server(None);
        let network = Network::new(server.route.clone());
        (server, start(&all(), network))
    }

    #[test]
    fn a_notification_is_listed_and_windows_gets_the_text_only_if_the_user_wants_it() {
        let host = start(&all(), Network::default());
        let parts = host.parts();
        let before = *parts.notices.changed.borrow();
        host.call(note("private")).unwrap();
        until(|| lock(&parts.toasts).len() == 1);
        assert_eq!(host.listed()[0].title, "private");
        assert_ne!(*parts.notices.changed.borrow(), before);
        let toast = lock(&parts.toasts).remove(0);
        assert!(!format!("{toast:?}").contains("private") && !toast.text.contains("secret"));

        let id = ID.parse().unwrap();
        parts.notices.show_text(&id, true).unwrap();
        host.call(note("shown")).unwrap();
        until(|| lock(&parts.toasts).len() == 1);
        assert_eq!(lock(&parts.toasts).remove(0).text, "shown\nsecret");
        let directory = &parts.notices.directory;
        assert_eq!(
            load_texts(directory),
            [id.clone()].into(),
            "it is remembered"
        );
        parts.notices.show_text(&id, false).unwrap();
        assert!(load_texts(directory).is_empty());
    }

    #[test]
    fn windows_is_not_flooded_but_everything_is_listed() {
        let host = start(&all(), Network::default());
        for n in 0..12 {
            host.call(note(&n.to_string())).unwrap();
        }
        until(|| host.listed().len() == 12);
        host.parts().storage.close();
        assert_eq!(lock(&host.parts().toasts).len(), MESSAGES);
        // However many were missed, and of whichever module.
        let missed = |id| Notification {
            id,
            module: ID.into(),
            title: "private".into(),
            body: String::new(),
            shown: 1,
            missed: true,
            read: false,
        };
        for id in 0..10 {
            (host.parts().notices).announce(&host.parts().modules, &missed(id));
        }
        let toasts = lock(&host.parts().toasts);
        assert_eq!(toasts.len(), MESSAGES + 1);
        assert_eq!(toasts[MESSAGES].title, "Qne");
    }

    #[test]
    fn an_answer_is_stored_for_the_module() {
        let (server, host) = online();
        // Tried again, after as long as the server wants.
        let busy = b"HTTP/1.1 503 Busy\r\nretry-after: 1\r\ncontent-length: 0\r\n\r\n";
        server.answers.send(busy.to_vec()).unwrap();
        host.call(load(URL)).unwrap();
        assert!(server.request().starts_with("GET /a "));
        assert_eq!(state(&host), json!("waiting"));
        assert_eq!(host.stored(), None);
        server.answers.send(OK.to_vec()).unwrap();
        server.request();
        until(|| state(&host).is_null());
        let stored = host.stored().unwrap();
        assert_eq!(
            (&stored["status"], &stored["body"]),
            (&json!(200), &json!("hi"))
        );
    }

    #[test]
    fn without_the_network_a_request_waits_and_one_that_runs_ends() {
        let (server, host) = online();
        host.call(load(URL)).unwrap();
        server.request();
        host.allow_network(false);
        assert_eq!(server.seen.recv_timeout(LONG).unwrap(), Seen::Closed);
        assert_eq!(host.call(load(URL)), Err("denied"));
        assert_eq!(state(&host), json!("waiting"));
        // Longer than the wait before a second attempt.
        thread::sleep(Duration::from_secs(3));
        assert!(server.seen.try_recv().is_err());
        host.allow_network(true);
        server.answers.send(OK.to_vec()).unwrap();
        server.request();
        until(|| host.stored().is_some());
    }

    /// What the library does around every change of a module, without the change itself.
    #[test]
    fn a_change_of_the_module_ends_its_request_and_the_next_version_asks_again() {
        let (server, host) = online();
        let parts = host.parts();
        let id: ModuleId = ID.parse().unwrap();
        host.call(load(URL)).unwrap();
        server.request();
        let grant = parts.modules.background_network(&id).unwrap();
        let package = parts.modules.packages().remove(&id).unwrap();
        parts.modules.forget_closed(&id);
        parts.storage.settle();
        assert!(grant.ended.is_cancelled());
        assert_eq!(server.seen.recv_timeout(LONG).unwrap(), Seen::Closed);
        // While it is away, disabled or uninstalled, nothing happens.
        thread::sleep(Duration::from_secs(3));
        assert!(server.seen.try_recv().is_err());
        parts.modules.packages().insert(id, package);
        parts.storage.wake();
        server.answers.send(OK.to_vec()).unwrap();
        server.request();
        until(|| host.stored().is_some());
    }

    #[test]
    fn a_notification_waits_while_its_module_may_not_run() {
        let host = start(&all(), Network::default());
        let parts = host.parts();
        let id: ModuleId = ID.parse().unwrap();
        let mut later = note("later");
        // Late enough that the module is gone before, also on a slow computer.
        let due = SystemTime::now() + Duration::from_secs(4);
        if let Call::Notify(notify) = &mut later {
            notify.at = Some(due.duration_since(UNIX_EPOCH).unwrap().as_millis() as i64);
        }
        host.call(later).unwrap();
        let package = parts.modules.packages().remove(&id).unwrap();
        let left = due.duration_since(SystemTime::now());
        thread::sleep(
            left.expect("this computer is too slow for the test") + Duration::from_secs(1),
        );
        assert!(host.listed().is_empty());
        parts.modules.packages().insert(id, package);
        parts.storage.wake();
        until(|| host.listed().len() == 1);
    }

    #[test]
    fn a_cancelled_request_stores_nothing() {
        let (server, host) = online();
        host.call(load(URL)).unwrap();
        server.request();
        let key = "answer".into();
        host.call(Call::CancelFetch(Key { key })).unwrap();
        assert_eq!(server.seen.recv_timeout(LONG).unwrap(), Seen::Closed);
        assert_eq!((state(&host), host.stored()), (Value::Null, None));
    }

    #[test]
    fn every_permission_is_needed_and_only_listed_hosts_are_reached() {
        let everything = all();
        let everything = everything.as_array().unwrap();
        for missing in 0..everything.len() {
            let mut permissions = everything.clone();
            permissions.remove(missing);
            let host = start(&json!(permissions), Network::default());
            let notification = host.call(note("a"));
            let request = host.call(load(URL));
            if missing == 0 {
                assert_eq!(notification, Err("denied"));
            } else {
                assert_eq!((notification, request), (Ok(Value::Null), Err("denied")));
            }
        }
        let host = start(&all(), Network::default());
        assert_eq!(host.call(load("https://example.com/")), Err("denied"));
        assert_eq!(host.call(load("http://api.example.com/")), Err("denied"));
        let bad = Call::CancelNotification(Key { key: "a b".into() });
        assert_eq!(host.call(bad), Err("invalid"));
    }
}
