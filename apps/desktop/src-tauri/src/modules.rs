//! Which modules exist, which are open, and what their frames may load (ADR-0007).
//!
//! A module's files are served only while the shell has it open. Its identity comes from the
//! host name the shell was given for it, never from anything the module says.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use qne_core::{
    ModuleId,
    manifest::{
        self, Capability, Manifest, PermissionRequest, content_type, is_safe_relative_path,
    },
};
use tauri::{
    AppHandle, Manager as _, Runtime, State, UriSchemeContext, UriSchemeResponder, WebviewWindow,
    http::{Method, Request, Response, StatusCode, header},
};
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::{choices::Choices, memory_guard};

/// WebView2 serves a custom scheme from `http://<scheme>.<host>`, and Tauri treats exactly
/// `<scheme>.localhost` as its own. Here the host is `<module>.i<instance>.localhost`: Chromium
/// puts frames in one process if their last two labels are equal, so this gives every opening a
/// process of its own. Otherwise a module could not be opened again while its last frame hangs.
pub const SCHEME: &str = "qne-module";

/// No network, inline script, eval, forms or nested frames.
const MODULE_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
     img-src 'self' data:; font-src 'self'; media-src 'self'; base-uri 'none'; \
     form-action 'none'; webrtc 'block'; sandbox allow-scripts; frame-ancestors ";

/// Files per window for one opening. A module that asks for more is closed.
const MAX_REQUESTS: u32 = 2000;
/// How long a call may take from the shell to its execution after the module was closed.
const LATE_WRITES: Duration = Duration::from_secs(5);
const REQUEST_WINDOW: Duration = Duration::from_secs(10);

/// A module that may run.
pub struct Package {
    directory: PathBuf,
    pub manifest: Manifest,
    /// Language to display name.
    pub names: BTreeMap<String, String>,
}

impl Package {
    fn asks_for(&self, needs: &[Capability]) -> bool {
        let permissions = &self.manifest.permissions;
        (needs.iter()).all(|need| permissions.iter().any(|p| p.capability == *need))
    }

    /// Where the module may connect. None if it does not ask for the network.
    pub fn hosts(&self) -> Option<&[String]> {
        let permissions = &self.manifest.permissions;
        let network = (permissions.iter()).find(|p| p.capability == Capability::NetworkFetch)?;
        Some(&network.hosts)
    }
}

struct Instance {
    id: ModuleId,
    /// Start of the current window, and the requests in it.
    window: Instant,
    requests: u32,
    /// Ends the network requests of this opening, also when it is dropped.
    network: DropGuard,
}

/// What an opening may do on the network, until `ended`. It is never renewed: after the user takes
/// the permission away and gives it back, or opens the module again, there is a new one.
pub struct Grant {
    pub module: ModuleId,
    pub hosts: Vec<String>,
    pub ended: CancellationToken,
}

#[derive(Debug, PartialEq)]
enum Access {
    Closed,
    Granted(PathBuf),
    /// This opening has just asked for too much and is now closed.
    Overload(u64),
}

#[derive(Default)]
struct Open {
    last: u64,
    modules: BTreeMap<u64, Instance>,
    /// Closed a moment ago. What such a module had already asked to store is still stored.
    closed: Vec<(u64, ModuleId, Instant)>,
    /// Which modules may use the network, if their manifest asks for it.
    choices: Choices,
    /// Ends the requests that Qne makes for a module in the background.
    background: BTreeMap<ModuleId, DropGuard>,
    /// Modules that lost the network although that could not be saved.
    unsaved: BTreeSet<ModuleId>,
}

/// What holds for a module that asks for the network.
#[derive(Debug, serde::Serialize)]
pub struct NetworkState {
    /// From the manifest.
    hosts: Vec<String>,
    allowed: bool,
    /// Whether this is still so after a restart.
    saved: bool,
    /// Whether it is not allowed only because the user's choices could not be read.
    lost: bool,
}

#[derive(Default)]
pub struct Modules {
    packages: Mutex<BTreeMap<ModuleId, Package>>,
    open: Mutex<Open>,
}

#[derive(Debug, serde::Serialize)]
pub struct Opened {
    /// Names this one opening, so that a late close cannot affect a newer one.
    pub instance: u64,
    url: String,
}

#[tauri::command]
pub fn open_module(
    window: WebviewWindow,
    modules: State<'_, Modules>,
    id: ModuleId,
) -> Result<Opened, &'static str> {
    let opened = modules.open(&id).ok_or("not installed")?;
    if memory_guard::watch(&window, opened.instance) {
        Ok(opened)
    } else {
        modules.close(opened.instance);
        Err("not limited")
    }
}

#[tauri::command]
pub fn close_module(modules: State<'_, Modules>, instance: u64) {
    modules.close(instance);
}

impl Modules {
    pub fn packages(&self) -> MutexGuard<'_, BTreeMap<ModuleId, Package>> {
        lock(&self.packages)
    }

    pub fn is_open(&self, id: &ModuleId) -> bool {
        self.lock()
            .modules
            .values()
            .any(|instance| instance.id == *id)
    }

    pub fn open(&self, id: &ModuleId) -> Option<Opened> {
        let packages = self.packages();
        let package = packages.get(id)?;
        let mut open = self.lock();
        open.last += 1;
        let instance = open.last;
        let opened = Instance {
            id: id.clone(),
            window: Instant::now(),
            requests: 0,
            network: CancellationToken::new().drop_guard(),
        };
        open.modules.insert(instance, opened);
        let entrypoint = package.manifest.runtime.entrypoint();
        Some(Opened {
            instance,
            url: format!("http://{SCHEME}.{id}.i{instance}.localhost/{entrypoint}"),
        })
    }

    pub fn close(&self, instance: u64) {
        let mut open = self.lock();
        open.closed.retain(|(_, _, at)| at.elapsed() < LATE_WRITES);
        if let Some(Instance { id, .. }) = open.modules.remove(&instance) {
            open.closed.push((instance, id, Instant::now()));
        }
    }

    /// The module of this opening, if it may store data. The shell passes nothing on after closing,
    /// but what it passed on before may arrive later.
    pub fn may_store(&self, instance: u64) -> Option<ModuleId> {
        self.may(instance, &[Capability::StorageModule])
    }

    /// The same for other permissions.
    pub fn may(&self, instance: u64, needs: &[Capability]) -> Option<ModuleId> {
        let packages = self.packages();
        let open = self.lock();
        let late = |(number, _, at): &&(u64, ModuleId, Instant)| {
            *number == instance && at.elapsed() < LATE_WRITES
        };
        let id = match open.modules.get(&instance) {
            Some(instance) => &instance.id,
            None => &open.closed.iter().find(late)?.1,
        };
        packages.get(id)?.asks_for(needs).then(|| id.clone())
    }

    /// Modules that can run and have these permissions, open or not.
    pub fn that_may(&self, needs: &[Capability]) -> Vec<String> {
        let packages = self.packages();
        let found = packages.iter().filter(|(_, p)| p.asks_for(needs));
        found.map(|(id, _)| id.to_string()).collect()
    }

    /// Modules for which Qne may make requests in the background.
    pub fn that_may_fetch(&self) -> Vec<String> {
        let packages = self.packages();
        let open = self.lock();
        let found = (packages.iter())
            .filter(|(id, p)| p.asks_for(crate::background::MAY_FETCH) && open.choices.allows(id));
        found.map(|(id, _)| id.to_string()).collect()
    }

    /// The right to make a request for a module that need not be open. It ends when the user takes
    /// the network away or the module may no longer run.
    pub fn background_network(&self, id: &ModuleId) -> Option<Grant> {
        let packages = self.packages();
        let mut open = self.lock();
        let package = packages.get(id)?;
        if !package.asks_for(crate::background::MAY_FETCH) || !open.choices.allows(id) {
            return None;
        }
        let ended = (open.background.entry(id.clone()))
            .or_insert_with(|| CancellationToken::new().drop_guard());
        Some(Grant {
            module: id.clone(),
            hosts: package.hosts()?.to_vec(),
            ended: ended.token().clone(),
        })
    }

    /// Every module that can run, with its names and whether it asks for the network.
    pub fn named(&self) -> Vec<(ModuleId, BTreeMap<String, String>, bool)> {
        let packages = self.packages();
        (packages.iter())
            .map(|(id, package)| (id.clone(), package.names.clone(), package.hosts().is_some()))
            .collect()
    }

    /// What to call a module, in this language if it has a name in it.
    pub fn name(&self, id: &ModuleId, language: &str) -> String {
        let packages = self.packages();
        let names = packages.get(id).map(|package| &package.names);
        let name = names.and_then(|names| names.get(language).or_else(|| names.get("en")));
        name.cloned().unwrap_or_else(|| id.to_string())
    }

    /// Before its version changes: an earlier opening must not write into the data of the new one.
    pub fn forget_closed(&self, id: &ModuleId) {
        let mut open = self.lock();
        open.closed.retain(|(_, closed, _)| closed != id);
        // Nor may an answer to a request that Qne made for that version.
        open.background.remove(id);
    }

    /// Before all data is replaced.
    pub fn forget_all_closed(&self) {
        self.lock().closed.clear();
    }

    pub fn newest(&self) -> Option<u64> {
        self.lock().modules.keys().next_back().copied()
    }

    pub fn is_current(&self, instance: u64) -> bool {
        self.lock().modules.contains_key(&instance)
    }

    /// What the module of this opening asked for in its manifest, which the user saw before
    /// installing it. Nothing once it is closed.
    pub fn permissions(&self, instance: u64) -> Vec<PermissionRequest> {
        let packages = self.packages();
        let id = (self.lock().modules.get(&instance)).map(|instance| instance.id.clone());
        (id.and_then(|id| packages.get(&id)))
            .map_or_else(Vec::new, |package| package.manifest.permissions.clone())
    }

    /// Decided in one step, so that a module cannot be closed or lose the permission in between.
    pub fn network(&self, instance: u64) -> Option<Grant> {
        let packages = self.packages();
        let open = self.lock();
        let instance = open.modules.get(&instance)?;
        let hosts = packages.get(&instance.id)?.hosts()?;
        (open.choices.allows(&instance.id)).then(|| Grant {
            module: instance.id.clone(),
            hosts: hosts.to_vec(),
            ended: instance.network.token().clone(),
        })
    }

    /// None if the module cannot run or does not ask for the network.
    pub fn network_of(&self, id: &ModuleId) -> Option<NetworkState> {
        let packages = self.packages();
        let hosts = packages.get(id)?.hosts()?.to_vec();
        let open = self.lock();
        Some(NetworkState {
            hosts,
            allowed: open.choices.allows(id),
            saved: !open.unsaved.contains(id),
            lost: open.choices.lost(id),
        })
    }

    /// What the user chose, whatever the manifest says.
    pub fn may_use_network(&self, id: &ModuleId) -> bool {
        self.lock().choices.allows(id)
    }

    /// The choices of earlier starts, set before anything can be opened.
    pub fn restore_choices(&self, choices: Choices) {
        self.lock().choices = choices;
    }

    /// Takes the network away from a module, which ends its requests, or gives it back. If that
    /// cannot be saved, the module is without the network until Qne ends.
    pub fn allow_network(
        &self,
        id: &ModuleId,
        allowed: bool,
        save: impl FnOnce(&Choices) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut open = self.lock();
        let mut choices = open.choices.clone();
        choices.set(id, allowed);
        if allowed {
            save(&choices)?;
            open.choices = choices;
        } else {
            open.choices = choices;
            open.end_network(|other| other == id);
            if let Err(error) = save(&open.choices) {
                open.unsaved.insert(id.clone());
                return Err(error);
            }
        }
        // The file holds all choices, so earlier ones are saved now as well.
        open.unsaved.clear();
        Ok(())
    }

    /// Replaces the modules that may run. Openings of the others lose the network at once.
    pub fn publish(&self, runnable: BTreeMap<ModuleId, Package>) {
        let mut packages = self.packages();
        *packages = runnable;
        self.lock().end_network(|id| !packages.contains_key(id));
    }

    pub fn close_all(&self) {
        self.lock().modules.clear();
    }

    /// Decides one file request to a module's host name.
    fn access(&self, host: &str, now: Instant) -> Access {
        let Some((id, number)) = parse_host(host) else {
            return Access::Closed;
        };
        let packages = self.packages();
        let mut open = self.lock();
        let instance = open.modules.get_mut(&number).filter(|i| i.id == id);
        let (Some(instance), Some(package)) = (instance, packages.get(&id)) else {
            return Access::Closed;
        };
        if now.duration_since(instance.window) >= REQUEST_WINDOW {
            instance.window = now;
            instance.requests = 0;
        }
        instance.requests += 1;
        if instance.requests > MAX_REQUESTS {
            open.modules.remove(&number);
            return Access::Overload(number);
        }
        Access::Granted(package.directory.clone())
    }

    fn lock(&self) -> MutexGuard<'_, Open> {
        lock(&self.open)
    }
}

impl Open {
    fn end_network(&mut self, of: impl Fn(&ModuleId) -> bool) {
        self.background.retain(|id, _| !of(id));
        for instance in self.modules.values_mut().filter(|i| of(&i.id)) {
            // Dropping the old one ends its requests.
            instance.network = CancellationToken::new().drop_guard();
        }
    }
}

/// These maps stay consistent even if a holder panicked.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn parse_host(host: &str) -> Option<(ModuleId, u64)> {
    let (id, instance) = host.strip_suffix(".localhost")?.rsplit_once(".i")?;
    Some((id.parse().ok()?, instance.parse().ok()?))
}

/// Closes an opening that used too much, and tells the shell.
pub fn overloaded<R: Runtime>(app: &AppHandle<R>, instance: u64) {
    app.state::<Modules>().close(instance);
    if let Some(shell) = app.get_webview_window("main") {
        let event = format!("new CustomEvent('qne:overload', {{ detail: {instance} }})");
        let _ = shell.eval(format!("window.dispatchEvent({event})"));
    }
}

pub fn serve<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = context.app_handle().clone();
    // Reading files must not block the window's thread.
    tauri::async_runtime::spawn_blocking(move || {
        let host = request.uri().host().unwrap_or_default();
        let access = app.state::<Modules>().access(host, Instant::now());
        if let Access::Overload(instance) = access {
            overloaded(&app, instance);
        }
        responder.respond(respond(access, &request));
    });
}

fn respond(access: Access, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let file = match access {
        Access::Granted(directory) if request.method() == Method::GET => {
            read(&directory, request.uri().path())
        }
        _ => None,
    };
    let (status, mime, body) = match file {
        Some((mime, body)) => (StatusCode::OK, mime, body),
        None => (StatusCode::NOT_FOUND, "text/plain", Vec::new()),
    };
    let shell = if tauri::is_dev() {
        "http://127.0.0.1:1420"
    } else {
        "http://tauri.localhost"
    };
    let mut response = Response::new(body);
    *response.status_mut() = status;
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CONTENT_TYPE, mime),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CACHE_CONTROL, "no-store"),
        // A sandboxed page has the origin "null", and needs this to load its own ES modules.
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "null"),
    ] {
        headers.insert(name, header::HeaderValue::from_static(value));
    }
    if let Ok(policy) = header::HeaderValue::from_str(&format!("{MODULE_CSP}{shell}")) {
        headers.insert(header::CONTENT_SECURITY_POLICY, policy);
    }
    response
}

/// Reads a file of a package. Unknown types are refused, not guessed.
fn read(directory: &Path, path: &str) -> Option<(&'static str, Vec<u8>)> {
    let path = path.strip_prefix('/')?;
    // Also refuses percent encoding, backslashes and device names.
    if !is_safe_relative_path(path) {
        return None;
    }
    let mime = content_type(path)?;
    // Resolves links, so that one cannot lead out of the package.
    let file = directory.join(path).canonicalize().ok()?;
    if !file.starts_with(directory) {
        return None;
    }
    Some((mime, fs::read(file).ok()?))
}

/// Loads unpacked, UNSIGNED modules for tests and module development. Release builds do not
/// contain this.
#[cfg(any(test, feature = "dev-modules"))]
impl Modules {
    pub fn from_directory(root: &Path) -> std::io::Result<Self> {
        let mut packages = BTreeMap::new();
        for entry in fs::read_dir(root)? {
            let directory = entry?.path();
            match Package::read(&directory) {
                Ok(package) => {
                    packages.insert(package.manifest.id.clone(), package);
                }
                Err(problem) => eprintln!("{}: {problem}", directory.display()),
            }
        }
        Ok(Self {
            packages: Mutex::new(packages),
            ..Self::default()
        })
    }
}

impl Package {
    /// Reads an extracted package. The caller has verified it, if it needs to be.
    pub fn read(directory: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        // Files are compared with this path after links are resolved.
        let directory = directory.canonicalize()?;
        let manifest = Manifest::from_json(&fs::read(directory.join("manifest.json"))?)?;
        if !matches!(manifest.runtime, manifest::Runtime::Isolated { .. }) {
            return Err("only the isolated tier can run".into());
        }
        let mut names = BTreeMap::new();
        for language in ["en", "tr"] {
            let file = directory.join("locales").join(format!("{language}.json"));
            let Ok(bytes) = fs::read(file) else { continue };
            let mut texts: BTreeMap<String, String> = serde_json::from_slice(&bytes)?;
            if let Some(name) = texts.remove(&manifest.name_key) {
                names.insert(language.to_owned(), name);
            }
        }
        Ok(Self {
            directory,
            manifest,
            names,
        })
    }
}

#[cfg(test)]
pub mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn write(root: &Path, id: &str, tier: &str) {
        let directory = root.join(id);
        fs::create_dir_all(directory.join("ui")).unwrap();
        fs::create_dir_all(directory.join("locales")).unwrap();
        let manifest = serde_json::json!({
            "schemaVersion": 1, "id": id, "publisher": "p", "version": "1.0.0",
            "nameKey": "module.name", "icon": "icon.png", "sdkRange": "^0.1",
            "coreRange": "^0.1", "platforms": ["windows-x64"],
            "runtime": { "tier": tier, "entrypoint": "ui/index.html" }
        });
        fs::write(directory.join("manifest.json"), manifest.to_string()).unwrap();
        fs::write(
            directory.join("locales/en.json"),
            r#"{"module.name":"One"}"#,
        )
        .unwrap();
        fs::write(directory.join("ui/index.html"), id).unwrap();
        fs::write(directory.join("ui/tool.exe"), "x").unwrap();
    }

    /// Modules that may reach `host`. The directory must outlive them.
    pub fn with_network(ids: &[&str], host: &str) -> (tempfile::TempDir, Modules) {
        let network = serde_json::json!(
            { "capability": "network.fetch", "reasonKey": "module.name", "hosts": [host] }
        );
        with_permissions(ids, &serde_json::json!([network]))
    }

    pub fn with_storage(ids: &[&str]) -> (tempfile::TempDir, Modules) {
        let storage =
            serde_json::json!({ "capability": "storage.module", "reasonKey": "module.name" });
        with_permissions(ids, &serde_json::json!([storage]))
    }

    pub fn with_permissions(
        ids: &[&str],
        permissions: &serde_json::Value,
    ) -> (tempfile::TempDir, Modules) {
        let root = tempfile::tempdir().unwrap();
        for id in ids {
            write(root.path(), id, "isolated");
            let file = root.path().join(id).join("manifest.json");
            let mut manifest: serde_json::Value =
                serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            manifest["permissions"] = permissions.clone();
            fs::write(file, manifest.to_string()).unwrap();
        }
        let modules = Modules::from_directory(root.path()).unwrap();
        (root, modules)
    }

    fn get(modules: &Modules, uri: &str) -> (u16, String) {
        let request = Request::get(uri).body(Vec::new()).unwrap();
        let access = modules.access(request.uri().host().unwrap(), Instant::now());
        let response = respond(access, &request);
        // Every answer is restricted, including a refusal.
        let policy = &response.headers()[header::CONTENT_SECURITY_POLICY];
        assert!(policy.to_str().unwrap().contains("sandbox allow-scripts"));
        (
            response.status().as_u16(),
            String::from_utf8(response.into_body()).unwrap(),
        )
    }

    #[test]
    fn files_are_served_only_while_that_opening_lasts() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "test.one", "isolated");
        write(root.path(), "test.two", "isolated");
        let modules = Modules::from_directory(root.path()).unwrap();
        let page = |id: &str, instance: u64| {
            let uri = format!("qne-module://{id}.i{instance}.localhost/ui/index.html");
            get(&modules, &uri)
        };
        assert_eq!(page("test.one", 1).0, 404);

        let first = modules.open(&"test.one".parse().unwrap()).unwrap();
        assert_eq!(
            first.url,
            "http://qne-module.test.one.i1.localhost/ui/index.html"
        );
        assert_eq!(page("test.one", 1), (200, "test.one".into()));
        assert_eq!(page("test.two", 1).0, 404);
        assert_eq!(page("test.one", 2).0, 404);

        let second = modules.open(&"test.one".parse().unwrap()).unwrap();
        modules.close(first.instance);
        assert_eq!(page("test.one", 1).0, 404);
        assert_eq!(page("test.one", second.instance).0, 200);
        modules.close_all();
        assert_eq!(page("test.one", second.instance).0, 404);
    }

    #[test]
    fn a_request_flood_closes_that_module_only() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "test.one", "isolated");
        write(root.path(), "test.two", "isolated");
        let modules = Modules::from_directory(root.path()).unwrap();
        let (one, two) = ("test.one.i1.localhost", "test.two.i2.localhost");
        let flooding = modules.open(&"test.one".parse().unwrap()).unwrap().instance;
        modules.open(&"test.two".parse().unwrap()).unwrap();
        let now = Instant::now();
        // Many files are fine when they are spread over time.
        for start in [now, now + REQUEST_WINDOW] {
            for _ in 0..MAX_REQUESTS {
                assert!(matches!(modules.access(one, start), Access::Granted(_)));
            }
        }
        let late = now + REQUEST_WINDOW;
        assert_eq!(modules.access(one, late), Access::Overload(flooding));
        assert_eq!(modules.access(one, late), Access::Closed);
        assert!(matches!(modules.access(two, late), Access::Granted(_)));
        // Opening it again starts from zero.
        modules.open(&"test.one".parse().unwrap()).unwrap();
        let again = "test.one.i3.localhost";
        assert!(matches!(modules.access(again, late), Access::Granted(_)));
    }

    #[test]
    fn nothing_outside_the_package_is_served() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "test.one", "isolated");
        let secret = root.path().join("secret");
        fs::create_dir(&secret).unwrap();
        fs::write(secret.join("secret.json"), "secret").unwrap();
        let modules = Modules::from_directory(root.path()).unwrap();
        modules.open(&"test.one".parse().unwrap()).unwrap();
        // A junction needs no privileges, unlike a symbolic link.
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(root.path().join("test.one").join("link"))
            .arg(&secret)
            .output()
            .unwrap();
        assert!(made.status.success());
        for path in [
            "",
            "/",
            "/link/secret.json",
            "/../secret/secret.json",
            "/%2e%2e/secret/secret.json",
            "/ui/../../secret/secret.json",
            "/ui%5cindex.html",
            "/ui/tool.exe",
            "/ui",
            "/missing.html",
        ] {
            let uri = format!("qne-module://test.one.i1.localhost{path}");
            assert_eq!(get(&modules, &uri).0, 404, "{path}");
        }
        for host in [
            "localhost",
            "test.one",
            "test.one.localhost",
            "x.test.one.i1.localhost",
            "test.one.i1.x.localhost",
        ] {
            let uri = format!("qne-module://{host}/ui/index.html");
            assert_eq!(get(&modules, &uri).0, 404, "{host}");
        }
    }

    #[test]
    fn only_isolated_modules_are_listed() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "test.one", "isolated");
        write(root.path(), "test.trusted", "trusted");
        write(root.path(), "test.declared", "declarative");
        fs::create_dir(root.path().join("empty")).unwrap();
        let modules = Modules::from_directory(root.path()).unwrap();
        {
            let packages = modules.packages();
            let (id, package) = packages.first_key_value().unwrap();
            assert_eq!((packages.len(), id.as_str()), (1, "test.one"));
            assert_eq!(package.names["en"], "One");
        }
        assert!(modules.open(&"test.trusted".parse().unwrap()).is_none());
    }
}
