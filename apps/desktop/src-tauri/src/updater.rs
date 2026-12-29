//! Updates Qne itself (ADR-0018). Qne looks for a new version, and the user decides. Everything that
//! comes from the internet is checked against a root of its own, not the one of the module list.

use std::{
    fs::{self, File},
    io::{self, Read as _},
    os::windows::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime},
};

use qne_core::ModuleId;
use qne_package_manager::{AppRelease, AppTrust, MAX_APP_BYTES, MAX_ROOT_BYTES};
use reqwest::Url;
use semver::Version;
use sha2::{Digest as _, Sha256};
use tauri::{AppHandle, Manager as _, State};
use tokio::sync::watch;

use crate::{
    download::{Downloads, Progress, Small},
    library::{Error, Library},
    network::Route,
    preferences,
    storage::Storage,
};

/// Between two looks. A failed one is not repeated earlier.
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// Root updates in one look. More follow with the next.
const MAX_ROOTS: u64 = 8;
const RELEASE: &str = "app.dsse.json";
/// How long the interface waits for news before it asks again, so that a window which was loaded
/// again leaves nobody waiting.
const WAIT: Duration = Duration::from_secs(60 * 60);

/// Where new versions come from, and the root that vouches for them.
pub struct Publisher {
    pub root: Vec<u8>,
    /// Holds `app.dsse.json`, and `<version>.root.dsse.json` for every root after the first. Ends in
    /// a slash.
    pub url: Url,
}

/// None in a build without a root, which then never looks for anything.
pub struct Updater(Result<Option<Source>, Error>);

struct Source {
    trust: Mutex<AppTrust>,
    url: Url,
    downloads: Downloads,
    folder: PathBuf,
    /// Two looks at once would both apply the same root.
    looking: tokio::sync::Mutex<()>,
    /// Counts the looks that ended well.
    looks: watch::Sender<u64>,
}

#[derive(serde::Serialize)]
pub struct Overview {
    offer: Option<AppRelease>,
    progress: Option<Progress>,
}

/// None if this Qne cannot update itself.
#[tauri::command]
pub fn qne_update(updater: State<'_, Arc<Updater>>) -> Result<Option<Overview>, Error> {
    let Some(source) = updater.source()? else {
        return Ok(None);
    };
    Ok(Some(Overview {
        offer: source.offer(),
        progress: source.downloads.progress(),
    }))
}

/// Returns once there has been another look than the first `seen`, or after a while with the same
/// number. Zero means that there will never be one.
#[tauri::command]
pub async fn wait_for_qne_update(
    updater: State<'_, Arc<Updater>>,
    seen: u64,
) -> Result<u64, Error> {
    let Some(source) = updater.source()? else {
        return Ok(0);
    };
    let mut looks = source.looks.subscribe();
    let news = tokio::time::timeout(WAIT, looks.wait_for(|count| *count != seen)).await;
    Ok(news.map_or(seen, |count| count.map_or(seen, |count| *count)))
}

#[tauri::command]
pub async fn check_qne_update(updater: State<'_, Arc<Updater>>) -> Result<(), Error> {
    updater.source()?.ok_or(Error::Failed)?.look().await
}

/// What was loaded stays, and the next attempt goes on from there.
#[tauri::command]
pub fn cancel_qne_update(updater: State<'_, Arc<Updater>>) {
    if let Ok(Some(source)) = updater.source() {
        source.downloads.cancel();
    }
}

/// Loads the version that the user has seen, and starts its installer. Qne then ends.
#[tauri::command]
pub async fn install_qne_update(
    app: AppHandle,
    updater: State<'_, Arc<Updater>>,
    version: Version,
) -> Result<(), Error> {
    let source = updater.source()?.ok_or(Error::Failed)?;
    let release = source.wanted(&version)?;
    let file = source.load(&release).await?;
    let updater = Arc::clone(&updater);
    let started = tauri::async_runtime::spawn_blocking(move || {
        let source = updater.source()?.ok_or(Error::Failed)?;
        // No module is half installed when Qne ends.
        let library = app.state::<Library>();
        let _nothing_changes = library.lock();
        // Nobody can change the file while this is open.
        let _locked = source.check(&release, &file)?;
        // First, because the installer ends a Qne that is still there.
        app.state::<Arc<Storage>>().close();
        // Shows its progress, asks nothing, and starts Qne again.
        if let Err(error) = Command::new(&file).args(["/P", "/UPDATE", "/R"]).spawn() {
            eprintln!("update: {error}");
            // Without its profile Qne is of no use.
            app.restart();
        }
        app.exit(0);
        Ok(())
    });
    started.await.map_err(failed)?
}

impl Updater {
    pub fn open(publisher: Option<Publisher>, directory: &Path, route: Route) -> Self {
        let open = |publisher: Publisher| -> Result<Source, Error> {
            let folder = directory.join("updates");
            Ok(Source {
                trust: Mutex::new(AppTrust::open(&folder.join("trust"), &publisher.root)?),
                url: publisher.url,
                downloads: Downloads::new(route),
                folder,
                looking: tokio::sync::Mutex::default(),
                looks: watch::Sender::new(1),
            })
        };
        let source = publisher.map(open).transpose();
        if let Ok(Some(source)) = &source {
            // The installer that brought this version, for example.
            source.keep_only(source.offer().as_ref());
        }
        Self(source)
    }

    /// Looks now and every few hours, while the user lets it.
    pub fn watch(self: &Arc<Self>, preferences: PathBuf) {
        if !matches!(self.0, Ok(Some(_))) {
            return;
        }
        let updater = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            while let Ok(Some(source)) = updater.source() {
                if preferences::looks_for_updates(&preferences) {
                    // Without a connection there is nobody to tell.
                    let _ = source.look().await;
                }
                tokio::time::sleep(INTERVAL).await;
            }
        });
    }

    fn source(&self) -> Result<Option<&Source>, Error> {
        self.0.as_ref().map(Option::as_ref).map_err(|error| *error)
    }
}

impl Source {
    async fn look(&self) -> Result<(), Error> {
        let _alone = self.looking.lock().await;
        for _ in 0..MAX_ROOTS {
            let name = format!("{}.root.dsse.json", self.trust().root_version() + 1);
            let Small::New { bytes, .. } = self.small(&name, MAX_ROOT_BYTES).await? else {
                break;
            };
            self.trust().update_root(&bytes)?;
        }
        let Small::New { bytes, .. } = self.small(RELEASE, MAX_APP_BYTES).await? else {
            return Err(Error::Unreachable);
        };
        self.trust().update(&bytes, SystemTime::now())?;
        self.looks.send_modify(|count| *count += 1);
        Ok(())
    }

    async fn small(&self, name: &str, limit: usize) -> Result<Small, Error> {
        let url = self.url.join(name).map_err(failed)?;
        Ok(self.downloads.small(&url, limit, None).await?)
    }

    fn offer(&self) -> Option<AppRelease> {
        let installed = env!("CARGO_PKG_VERSION").parse().ok()?;
        (self.trust().offer(&installed, SystemTime::now())).cloned()
    }

    fn wanted(&self, version: &Version) -> Result<AppRelease, Error> {
        let offer = self.offer().filter(|release| release.version == *version);
        offer.ok_or(Error::Rejected)
    }

    async fn load(&self, release: &AppRelease) -> Result<PathBuf, Error> {
        let url = release.url.parse().map_err(failed)?;
        let id: ModuleId = "kaiwen.qne".parse().map_err(failed)?;
        let file = self.installer(release);
        let done = || ();
        (self.downloads.package(&id, &url, release.size, &file, done)).await?;
        Ok(file)
    }

    /// Opens the installer if it is the one that was signed. While it is open, nobody can write,
    /// replace or delete it.
    fn check(&self, release: &AppRelease, file: &Path) -> Result<File, Error> {
        const FILE_SHARE_READ: u32 = 1;
        let mut options = File::options();
        options.read(true).share_mode(FILE_SHARE_READ);
        let mut locked = options.open(file).map_err(failed)?;
        if !is(&mut locked, release).map_err(failed)? {
            drop(locked);
            let _ = fs::remove_file(file);
            return Err(Error::Rejected);
        }
        // It may have been withdrawn while it was loading.
        if self.wanted(&release.version)? != *release {
            return Err(Error::Rejected);
        }
        Ok(locked)
    }

    /// Named by its content, so that a part of one version is never continued with another.
    fn installer(&self, release: &AppRelease) -> PathBuf {
        self.folder.join(format!("setup-{}.exe", release.sha256))
    }

    fn keep_only(&self, release: Option<&AppRelease>) {
        let keep = release.map(|release| self.installer(release));
        for entry in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("setup-") && name.ends_with(".exe") && Some(&path) != keep.as_ref()
            {
                let _ = fs::remove_file(path);
            }
        }
    }

    fn trust(&self) -> MutexGuard<'_, AppTrust> {
        self.trust.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn is(file: &mut File, release: &AppRelease) -> io::Result<bool> {
    let mut hash = Sha256::new();
    let mut read = 0;
    let mut buffer = vec![0; 1 << 16];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        read += count as u64;
        hash.update(&buffer[..count]);
    }
    let digest: String = (hash.finalize().iter())
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(read == release.size && digest == release.sha256)
}

fn failed(error: impl std::fmt::Display) -> Error {
    eprintln!("update: {error}");
    Error::Failed
}
