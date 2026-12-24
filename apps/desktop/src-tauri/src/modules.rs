//! Which modules exist, which are open, and what their frames may load (ADR-0007).
//!
//! A module's files are served only while the shell has it open. Its identity comes from the
//! host name the shell was given for it, never from anything the module says.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use qne_core::{
    ModuleId,
    manifest::{self, Manifest, is_safe_relative_path},
};
use tauri::{
    Manager as _, Runtime, State, UriSchemeContext, UriSchemeResponder,
    http::{Method, Request, Response, StatusCode, header},
};

/// WebView2 serves a custom scheme from `http://<scheme>.<host>`. Tauri treats exactly
/// `<scheme>.localhost` as its own, so a module ID always stands between the two.
pub const SCHEME: &str = "qne-module";

/// No network, inline script, eval, forms or nested frames.
const MODULE_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
     img-src 'self' data:; font-src 'self'; media-src 'self'; base-uri 'none'; \
     form-action 'none'; webrtc 'block'; sandbox allow-scripts; frame-ancestors ";

/// Files per window for one opening. A module that asks for more is closed.
const MAX_REQUESTS: u32 = 2000;
const REQUEST_WINDOW: Duration = Duration::from_secs(10);

/// A module that may run.
pub struct Package {
    directory: PathBuf,
    pub manifest: Manifest,
    /// Language to display name.
    pub names: BTreeMap<String, String>,
}

struct Instance {
    id: ModuleId,
    /// Start of the current window, and the requests in it.
    window: Instant,
    requests: u32,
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
}

#[derive(Default)]
pub struct Modules {
    packages: Mutex<BTreeMap<ModuleId, Package>>,
    open: Mutex<Open>,
}

#[derive(Debug, serde::Serialize)]
pub struct Opened {
    /// Names this one opening, so that a late close cannot affect a newer one.
    instance: u64,
    url: String,
}

#[tauri::command]
pub fn open_module(modules: State<'_, Modules>, id: ModuleId) -> Result<Opened, &'static str> {
    modules.open(&id).ok_or("not installed")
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

    fn open(&self, id: &ModuleId) -> Option<Opened> {
        let packages = self.packages();
        let package = packages.get(id)?;
        let mut open = self.lock();
        open.last += 1;
        let instance = open.last;
        let opened = Instance {
            id: id.clone(),
            window: Instant::now(),
            requests: 0,
        };
        open.modules.insert(instance, opened);
        let entrypoint = package.manifest.runtime.entrypoint();
        Some(Opened {
            instance,
            url: format!("http://{SCHEME}.{id}.localhost/{entrypoint}"),
        })
    }

    fn close(&self, instance: u64) {
        self.lock().modules.remove(&instance);
    }

    pub fn close_all(&self) {
        self.lock().modules.clear();
    }

    /// Decides one file request to a module's host name.
    fn access(&self, host: &str, now: Instant) -> Access {
        let id = host
            .strip_suffix(".localhost")
            .and_then(|id| id.parse().ok());
        let Some(id): Option<ModuleId> = id else {
            return Access::Closed;
        };
        let packages = self.packages();
        let Some(package) = packages.get(&id) else {
            return Access::Closed;
        };
        let mut open = self.lock();
        // The newest opening: an older one is only still here because its close is on the way.
        let newest = open.modules.iter_mut().rev().find(|(_, i)| i.id == id);
        let Some((&number, instance)) = newest else {
            return Access::Closed;
        };
        if now.duration_since(instance.window) >= REQUEST_WINDOW {
            instance.window = now;
            instance.requests = 0;
        }
        instance.requests += 1;
        if instance.requests > MAX_REQUESTS {
            open.modules.retain(|_, i| i.id != id);
            return Access::Overload(number);
        }
        Access::Granted(package.directory.clone())
    }

    fn lock(&self) -> MutexGuard<'_, Open> {
        lock(&self.open)
    }
}

/// These maps stay consistent even if a holder panicked.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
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
        if let Access::Overload(instance) = access
            && let Some(shell) = app.get_webview_window("main")
        {
            let event = format!("new CustomEvent('qne:overload', {{ detail: {instance} }})");
            let _ = shell.eval(format!("window.dispatchEvent({event})"));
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
    let mime = match path.rsplit_once('.')?.1 {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        _ => return None,
    };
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
mod tests {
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
    fn files_are_served_only_while_that_module_is_open() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "test.one", "isolated");
        write(root.path(), "test.two", "isolated");
        let modules = Modules::from_directory(root.path()).unwrap();
        let one = "qne-module://test.one.localhost/ui/index.html";
        let two = "qne-module://test.two.localhost/ui/index.html";
        assert_eq!(get(&modules, one).0, 404);

        let first = modules.open(&"test.one".parse().unwrap()).unwrap();
        assert_eq!(
            first.url,
            "http://qne-module.test.one.localhost/ui/index.html"
        );
        assert_eq!(get(&modules, one), (200, "test.one".into()));
        assert_eq!(get(&modules, two).0, 404);

        // A late close of the first opening leaves the second one alone.
        let second = modules.open(&"test.one".parse().unwrap()).unwrap();
        modules.close(first.instance);
        assert_eq!(get(&modules, one).0, 200);
        modules.close(second.instance);
        assert_eq!(get(&modules, one).0, 404);

        modules.open(&"test.one".parse().unwrap()).unwrap();
        modules.close_all();
        assert_eq!(get(&modules, one).0, 404);
    }

    #[test]
    fn a_request_flood_closes_that_module_only() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "test.one", "isolated");
        write(root.path(), "test.two", "isolated");
        let modules = Modules::from_directory(root.path()).unwrap();
        let (one, two) = ("test.one.localhost", "test.two.localhost");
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
        assert!(matches!(modules.access(one, late), Access::Granted(_)));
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
            let uri = format!("qne-module://test.one.localhost{path}");
            assert_eq!(get(&modules, &uri).0, 404, "{path}");
        }
        for host in ["localhost", "test.one", "x.test.one.localhost"] {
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
