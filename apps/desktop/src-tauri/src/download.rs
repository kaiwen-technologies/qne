//! Loads the module list and packages from the internet (ADR-0011). Nothing here decides what to
//! trust: signatures, digests and sizes are checked again by the package manager.

use std::{
    error::Error,
    fs::{self, File},
    io::{self, Seek as _, SeekFrom, Write as _},
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use qne_core::ModuleId;
use reqwest::{
    Client, Method, Response, StatusCode, Url,
    header::{CONTENT_RANGE, ETAG, HeaderMap, IF_NONE_MATCH, RANGE},
    redirect,
};
use tauri::State;
use tokio_util::sync::CancellationToken;

use crate::network::Route;

/// Without a single byte. A slow connection may take as long as it needs.
const STALLED: Duration = Duration::from_secs(30);
const CONNECT: Duration = Duration::from_secs(20);
/// Even one that never stalls ends some time. A package then goes on where it stopped.
const MAX_TIME: Duration = Duration::from_secs(60 * 60);
/// For the module list, which cannot be stopped.
const MAX_SMALL_TIME: Duration = Duration::from_secs(5 * 60);
const MAX_REDIRECTS: usize = 5;
const MAX_ETAG: usize = 200;

#[derive(Debug, PartialEq)]
pub enum Failure {
    /// No connection, or no usable answer. Trying again may help.
    Unreachable,
    /// The answer is not what the signed list promises.
    Wrong,
    Cancelled,
    /// Another package is being loaded.
    Busy,
    /// It could not be written.
    Disk,
}

/// A small file that is kept in memory.
#[derive(Debug, PartialEq)]
pub enum Small {
    Missing,
    /// Still the one that the tag belongs to.
    Unchanged,
    New {
        bytes: Vec<u8>,
        tag: Option<String>,
    },
}

/// One package at a time, so that the user can see and stop what uses the connection.
#[derive(Default)]
pub struct Downloads {
    route: Route,
    client: OnceLock<Option<Client>>,
    current: Mutex<Option<Arc<Current>>>,
}

struct Current {
    id: ModuleId,
    received: AtomicU64,
    total: u64,
    cancelled: CancellationToken,
}

#[derive(serde::Serialize)]
pub struct Progress {
    id: ModuleId,
    /// Bytes, including those of earlier attempts.
    received: u64,
    total: u64,
}

#[tauri::command]
pub fn download_progress(downloads: State<'_, Downloads>) -> Option<Progress> {
    downloads.progress()
}

/// What was loaded stays, and the next attempt goes on from there.
#[tauri::command]
pub fn cancel_download(downloads: State<'_, Downloads>) {
    downloads.cancel();
}

impl Progress {
    pub fn received(&self) -> u64 {
        self.received
    }
}

impl Downloads {
    pub fn new(route: Route) -> Self {
        Self {
            route,
            ..Self::default()
        }
    }

    pub fn progress(&self) -> Option<Progress> {
        let current = self.lock();
        current.as_ref().map(|current| Progress {
            id: current.id.clone(),
            received: current.received.load(Ordering::Relaxed),
            total: current.total,
        })
    }

    pub fn cancel(&self) {
        if let Some(current) = &*self.lock() {
            current.cancelled.cancel();
        }
    }

    /// Loads a file of at most `limit` bytes. `tag` is that of the version that is already here.
    pub async fn small(
        &self,
        url: &Url,
        limit: usize,
        tag: Option<&str>,
    ) -> Result<Small, Failure> {
        let loading = tokio::time::timeout(MAX_SMALL_TIME, self.load_small(url, limit, tag));
        loading.await.unwrap_or(Err(Failure::Unreachable))
    }

    async fn load_small(
        &self,
        url: &Url,
        limit: usize,
        tag: Option<&str>,
    ) -> Result<Small, Failure> {
        let mut headers = HeaderMap::new();
        if let Some(tag) = tag.and_then(|tag| tag.parse().ok()) {
            headers.insert(IF_NONE_MATCH, tag);
        }
        let conditional = !headers.is_empty();
        let mut response = self.get(url, headers).await?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::NOT_FOUND => return Ok(Small::Missing),
            StatusCode::NOT_MODIFIED if conditional => return Ok(Small::Unchanged),
            status => return Err(refused(status)),
        }
        // Before anything of it is loaded.
        if (response.content_length()).is_some_and(|length| length > limit as u64) {
            return Err(Failure::Wrong);
        }
        let tag = (response.headers().get(ETAG))
            .and_then(|tag| tag.to_str().ok())
            .filter(|tag| tag.len() <= MAX_ETAG)
            .map(str::to_owned);
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(unreachable)? {
            if bytes.len() + chunk.len() > limit {
                return Err(Failure::Wrong);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(Small::New { bytes, tag })
    }

    /// Loads a package of exactly `size` bytes into `file`, or the rest of it. On most failures the
    /// part stays for the next attempt. `use_it` runs while the download still counts as current.
    pub async fn package<T>(
        &self,
        id: &ModuleId,
        url: &Url,
        size: u64,
        file: &Path,
        use_it: impl FnOnce() -> T,
    ) -> Result<T, Failure> {
        let current = Arc::new(Current {
            id: id.clone(),
            received: AtomicU64::new(0),
            total: size,
            cancelled: CancellationToken::new(),
        });
        {
            let mut running = self.lock();
            if running.is_some() {
                return Err(Failure::Busy);
            }
            *running = Some(Arc::clone(&current));
        }
        let _done = Done(self);
        let loading = tokio::time::timeout(MAX_TIME, self.load(url, size, file, &current.received));
        tokio::select! {
            biased;
            () = current.cancelled.cancelled() => return Err(Failure::Cancelled),
            result = loading => result.unwrap_or(Err(Failure::Unreachable))?,
        }
        Ok(use_it())
    }

    async fn load(
        &self,
        url: &Url,
        size: u64,
        path: &Path,
        received: &AtomicU64,
    ) -> Result<(), Failure> {
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory).map_err(disk)?;
        }
        let mut options = File::options();
        options.write(true).create(true).truncate(false);
        let mut file = options.open(path).map_err(disk)?;
        let mut have = file.metadata().map_err(disk)?.len();
        if have > size {
            empty(&mut file)?;
            have = 0;
        }
        received.store(have, Ordering::Relaxed);
        if have == size {
            return Ok(());
        }
        file.seek(SeekFrom::End(0)).map_err(disk)?;
        let mut headers = HeaderMap::new();
        if let Ok(range) = format!("bytes={have}-").parse()
            && have > 0
        {
            headers.insert(RANGE, range);
        }
        let mut response = self.get(url, headers).await?;
        match response.status() {
            StatusCode::PARTIAL_CONTENT if have > 0 && continues(&response, have, size) => {}
            StatusCode::OK => {
                // The server sends all of it again.
                empty(&mut file)?;
                have = 0;
                received.store(0, Ordering::Relaxed);
            }
            status => {
                // The part does not fit what the server has, so the next attempt starts over.
                if matches!(
                    status,
                    StatusCode::PARTIAL_CONTENT | StatusCode::RANGE_NOT_SATISFIABLE
                ) {
                    empty(&mut file)?;
                }
                return Err(refused(status));
            }
        }
        if (response.content_length()).is_some_and(|length| length != size - have) {
            empty(&mut file)?;
            return Err(Failure::Wrong);
        }
        while let Some(chunk) = response.chunk().await.map_err(unreachable)? {
            if chunk.len() as u64 > size - have {
                empty(&mut file)?;
                return Err(Failure::Wrong);
            }
            file.write_all(&chunk).map_err(disk)?;
            have += chunk.len() as u64;
            received.store(have, Ordering::Relaxed);
        }
        if have == size {
            Ok(())
        } else {
            Err(Failure::Unreachable)
        }
    }

    async fn get(&self, url: &Url, headers: HeaderMap) -> Result<Response, Failure> {
        if !may_ask(url) {
            return Err(Failure::Wrong);
        }
        let client = self.client().ok_or(Failure::Unreachable)?;
        let mut request = reqwest::Request::new(Method::GET, url.clone());
        *request.headers_mut() = headers;
        client.execute(request).await.map_err(unreachable)
    }

    fn client(&self) -> Option<&Client> {
        let client = self.client.get_or_init(|| {
            (self.make_client())
                .inspect_err(|error| eprintln!("modules cannot be loaded: {error}"))
                .ok()
        });
        client.as_ref()
    }

    fn make_client(&self) -> Result<Client, Box<dyn Error>> {
        // Package hosts lead to storage under another name. What comes from there is checked
        // against the signed list like everything else.
        let redirects = redirect::Policy::custom(|attempt| {
            if !may_ask(attempt.url()) || attempt.previous().len() > MAX_REDIRECTS {
                attempt.error("not followed")
            } else {
                attempt.follow()
            }
        });
        Ok((self.route.client()?)
            .redirect(redirects)
            .referer(false)
            .connect_timeout(CONNECT)
            .read_timeout(STALLED)
            .build()?)
    }

    fn lock(&self) -> MutexGuard<'_, Option<Arc<Current>>> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Done<'a>(&'a Downloads);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        *self.0.lock() = None;
    }
}

fn empty(file: &mut File) -> Result<(), Failure> {
    file.set_len(0).and_then(|()| file.rewind()).map_err(disk)
}

/// HTTPS to a name. The resolver leaves out addresses inside the user's network, but nobody asks it
/// about an address that is written out.
fn may_ask(url: &Url) -> bool {
    url.scheme() == "https" && url.domain().is_some()
}

/// Whether the answer is exactly the rest that was asked for.
fn continues(response: &Response, have: u64, size: u64) -> bool {
    let range = response.headers().get(CONTENT_RANGE);
    range.is_some_and(|range| *range == format!("bytes {have}-{}/{size}", size - 1))
}

fn refused(status: StatusCode) -> Failure {
    eprintln!("modules: the server answered {status}");
    Failure::Unreachable
}

fn unreachable(error: reqwest::Error) -> Failure {
    eprintln!("modules: {}", error.without_url());
    Failure::Unreachable
}

fn disk(error: io::Error) -> Failure {
    eprintln!("modules: {error}");
    Failure::Disk
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::{net::TcpListener, path::PathBuf};

    use super::*;
    use crate::network::tests::{Seen, Server, block, server};

    const URL: &str = "https://api.example.com/one.wmod";

    struct Setup {
        server: Server,
        downloads: Arc<Downloads>,
        file: PathBuf,
        _root: tempfile::TempDir,
    }

    fn setup() -> Setup {
        let server = server(None);
        let root = tempfile::tempdir().unwrap();
        Setup {
            downloads: Arc::new(Downloads::new(server.route.clone())),
            server,
            file: root.path().join("downloads/one.part"),
            _root: root,
        }
    }

    impl Setup {
        fn answer(&self, head: &str, body: &str) {
            let answer = format!("HTTP/1.1 {head}\r\n\r\n{body}");
            self.server.answers.send(answer.into_bytes()).unwrap();
        }

        /// Loads a package of ten bytes and returns what the file holds when it may be used.
        fn load(&self) -> Result<String, Failure> {
            block(load(&self.downloads, &self.file))
        }

        fn kept(&self) -> String {
            fs::read_to_string(&self.file).unwrap()
        }
    }

    async fn load(downloads: &Downloads, file: &Path) -> Result<String, Failure> {
        let id = "test.one".parse().unwrap();
        let read = || fs::read_to_string(file).unwrap();
        (downloads.package(&id, &URL.parse().unwrap(), 10, file, read)).await
    }

    fn small(setup: &Setup, tag: Option<&str>) -> Result<Small, Failure> {
        block((setup.downloads).small(&URL.parse().unwrap(), 10, tag))
    }

    #[test]
    fn a_package_goes_on_where_it_stopped() {
        let setup = setup();
        setup.answer("200 OK\r\ncontent-length: 10", "0123");
        assert_eq!(setup.load(), Err(Failure::Unreachable));
        assert_eq!(setup.kept(), "0123");
        assert!(!setup.server.request().contains("range:"));

        setup.answer(
            "206 Partial Content\r\ncontent-length: 6\r\ncontent-range: bytes 4-9/10",
            "456789",
        );
        assert_eq!(setup.load().unwrap(), "0123456789");
        assert!(setup.server.request().contains("range: bytes=4-"));
        // It is complete, so nothing is loaded again.
        assert_eq!(setup.load().unwrap(), "0123456789");
        assert!(setup.server.seen.try_recv().is_err());
    }

    #[test]
    fn a_server_that_cannot_continue_starts_over() {
        let setup = setup();
        setup.answer("200 OK\r\ncontent-length: 10", "abcd");
        assert_eq!(setup.load(), Err(Failure::Unreachable));
        setup.answer("200 OK\r\ncontent-length: 10", "0123456789");
        assert_eq!(setup.load().unwrap(), "0123456789");
    }

    #[test]
    fn a_part_that_does_not_fit_is_never_used() {
        for answer in [
            "206 Partial Content\r\ncontent-length: 6\r\ncontent-range: bytes 3-8/10",
            "206 Partial Content\r\ncontent-length: 6\r\ncontent-range: bytes 4-9/11",
            "206 Partial Content\r\ncontent-length: 6",
            "416 Range Not Satisfiable\r\ncontent-length: 6",
        ] {
            let setup = setup();
            setup.answer("200 OK\r\ncontent-length: 10", "0123");
            assert_eq!(setup.load(), Err(Failure::Unreachable));
            setup.answer(answer, "456789");
            assert_eq!(setup.load(), Err(Failure::Unreachable), "{answer}");
            assert_eq!(setup.kept(), "", "{answer}");
        }
    }

    #[test]
    fn a_refusal_keeps_the_part() {
        let setup = setup();
        setup.answer("200 OK\r\ncontent-length: 10", "0123");
        assert_eq!(setup.load(), Err(Failure::Unreachable));
        for status in ["404 Not Found", "429 Too Many Requests", "503 Unavailable"] {
            setup.answer(&format!("{status}\r\ncontent-length: 5"), "later");
            assert_eq!(setup.load(), Err(Failure::Unreachable));
            assert_eq!(setup.kept(), "0123", "{status}");
        }
    }

    #[test]
    fn nothing_larger_than_promised_is_loaded() {
        // Said beforehand, and not said.
        for (head, body) in [
            ("200 OK\r\ncontent-length: 11", ""),
            ("200 OK", "0123456789A"),
        ] {
            let setup = setup();
            setup.answer(head, body);
            assert_eq!(setup.load(), Err(Failure::Wrong));
            assert_eq!(setup.kept(), "");
            setup.answer(head, body);
            assert_eq!(small(&setup, None), Err(Failure::Wrong));
        }
    }

    #[test]
    fn the_user_can_stop_a_download_and_only_one_runs() {
        let setup = setup();
        let (downloads, file) = (Arc::clone(&setup.downloads), setup.file.clone());
        let running = tauri::async_runtime::spawn(async move { load(&downloads, &file).await });
        setup.server.request();
        assert_eq!(setup.load(), Err(Failure::Busy));
        let current = setup.downloads.lock().clone().unwrap();
        current.cancelled.cancel();
        assert_eq!(block(running).unwrap(), Err(Failure::Cancelled));
        assert_eq!(setup.server.seen.recv().unwrap(), Seen::Closed);
        assert!(setup.downloads.lock().is_none());
    }

    #[test]
    fn an_unchanged_list_is_not_loaded_again() {
        let setup = setup();
        setup.answer("200 OK\r\netag: \"a\"\r\ncontent-length: 2", "hi");
        let new = Small::New {
            bytes: b"hi".to_vec(),
            tag: Some("\"a\"".into()),
        };
        assert_eq!(small(&setup, None), Ok(new));
        assert!(!setup.server.request().contains("if-none-match"));
        setup.answer("304 Not Modified", "");
        assert_eq!(small(&setup, Some("\"a\"")), Ok(Small::Unchanged));
        assert!(setup.server.request().contains("if-none-match: \"a\""));
        // Not an answer to a question without a tag.
        setup.answer("304 Not Modified", "");
        assert_eq!(small(&setup, None), Err(Failure::Unreachable));
        setup.answer("404 Not Found\r\ncontent-length: 0", "");
        assert_eq!(small(&setup, None), Ok(Small::Missing));
    }

    #[test]
    fn only_https_to_a_name_is_asked() {
        assert!(may_ask(&URL.parse().unwrap()));
        for url in [
            "http://api.example.com/",
            "https://192.168.1.1/",
            "https://3232235777/",
            "https://[::1]/",
            "file:///C:/Windows/win.ini",
        ] {
            assert!(!may_ask(&url.parse().unwrap()), "{url}");
        }
    }

    #[test]
    fn redirects_are_followed_only_to_https_and_not_for_ever() {
        let to = |url: &str| format!("302 Found\r\nlocation: {url}\r\ncontent-length: 0");
        let setup = setup();
        setup.answer(&to("https://storage.example.com/x"), "");
        setup.answer("200 OK\r\ncontent-length: 10", "0123456789");
        // The server's certificate is for another name.
        assert_eq!(setup.load(), Err(Failure::Unreachable));

        let setup = self::setup();
        setup.answer(&to("/elsewhere"), "");
        setup.answer("200 OK\r\ncontent-length: 10", "0123456789");
        assert_eq!(setup.load().unwrap(), "0123456789");
        assert!(setup.server.request().starts_with("GET /one.wmod"));
        let second = setup.server.request();
        assert!(second.starts_with("GET /elsewhere") && !second.contains("referer"));

        // Without encryption, or inside the user's network.
        let inside = TcpListener::bind("127.0.0.1:0").unwrap();
        inside.set_nonblocking(true).unwrap();
        let address = inside.local_addr().unwrap();
        let setup = self::setup();
        for scheme in ["http", "https"] {
            setup.answer(&to(&format!("{scheme}://{address}/")), "");
            assert_eq!(setup.load(), Err(Failure::Unreachable));
            let url = format!("{scheme}://{address}/").parse().unwrap();
            let direct = block(setup.downloads.small(&url, 10, None));
            assert_eq!(direct, Err(Failure::Wrong));
        }
        assert!(inside.accept().is_err(), "it was called");
        for _ in 0..=MAX_REDIRECTS {
            setup.answer(&to("/again"), "");
        }
        assert_eq!(setup.load(), Err(Failure::Unreachable));
    }

    /// GitHub leads to another host, which has to continue a part. Needs a few KB of the internet,
    /// so it runs only when asked for by name.
    #[test]
    #[ignore = "uses the internet"]
    fn github_continues_a_download_and_knows_an_unchanged_file() {
        const PACKAGE: &str = "https://github.com/BurntSushi/ripgrep/releases/download/14.1.1/\
            ripgrep-14.1.1-x86_64-pc-windows-msvc.zip.sha256";
        const SIZE: u64 = 178;
        const LIST: &str = "https://raw.githubusercontent.com/github/gitignore/main/Rust.gitignore";
        let root = tempfile::tempdir().unwrap();
        let downloads = Downloads::default();
        let id = "test.one".parse().unwrap();
        let load = |file: &Path| {
            let read = || fs::read(file).unwrap();
            block(downloads.package(&id, &PACKAGE.parse().unwrap(), SIZE, file, read))
        };
        let whole = load(&root.path().join("whole")).unwrap();
        assert_eq!(whole.len() as u64, SIZE);
        // Had the server started over, the marks at the beginning would be gone.
        let part = root.path().join("part");
        fs::write(&part, "#".repeat(40)).unwrap();
        let continued = load(&part).unwrap();
        assert!(continued.starts_with(&[b'#'; 40]));
        assert_eq!(continued[40..], whole[40..]);

        let list = LIST.parse().unwrap();
        let Ok(Small::New { tag, .. }) = block(downloads.small(&list, 100_000, None)) else {
            panic!("the list was not loaded");
        };
        assert!(tag.is_some());
        let again = block(downloads.small(&list, 100_000, tag.as_deref()));
        assert_eq!(again, Ok(Small::Unchanged));
    }
}
