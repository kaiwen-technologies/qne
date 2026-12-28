//! Network access for modules (ADR-0009): HTTPS to the hosts that the user saw before installing the
//! module, and nothing on the user's own network.

use std::{
    collections::{BTreeMap, VecDeque},
    error::Error,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use qne_core::ModuleId;
use reqwest::{
    Client, ClientBuilder, Method, Url,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{HeaderMap, HeaderName, HeaderValue},
    redirect,
};
use rustls::{ClientConfig, RootCertStore, client::Resumption};
use serde::{Deserialize, Serialize};
use tauri::State;
use tokio::sync::Semaphore;

use crate::{
    modules::{Grant, Modules, NetworkState},
    preferences::Directory,
    server_trust,
    storage::Storage,
};

/// Includes the wait for a turn. Otherwise requests to a host that never answers would pile up.
const TIMEOUT: Duration = Duration::from_secs(30);
/// The answer passes through the shell in one piece.
const MAX_BODY: usize = 1 << 20;
/// Connections of all modules, and of one. So it takes three modules to keep a fourth waiting.
const MAX_AT_ONCE: usize = 12;
const MAX_AT_ONCE_OF_ONE: usize = 4;
/// Requests of one module that wait for a connection. More are refused.
const MAX_WAITING_OF_ONE: usize = 16;
/// Finished requests of one module that are remembered.
const MAX_RECORDS: usize = 100;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    url: String,
    method: String,
    headers: BTreeMap<String, String>,
    body: Option<String>,
}

impl Request {
    pub fn get(url: String, headers: BTreeMap<String, String>) -> Self {
        Self {
            url,
            method: "GET".into(),
            headers,
            body: None,
        }
    }

    /// Whether a module with these hosts could make it.
    pub fn may_reach(self, hosts: &[String]) -> Result<(), Failure> {
        check(self, hosts).map(|_| ())
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Response {
    pub status: u16,
    /// A name can occur more than once.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Failure {
    /// Not an address that the module may reach.
    Denied,
    Invalid,
    /// The module has too many requests waiting.
    Busy,
    TooLong,
    TimedOut,
    Failed,
    /// The module was closed or lost the permission.
    Ended,
}

impl Failure {
    /// What the module is told. It gets no reason that could describe the user's network.
    pub fn code(self) -> &'static str {
        match self {
            Self::Denied | Self::Ended => "denied",
            Self::Invalid => "invalid",
            Self::Busy => "busy",
            Self::TooLong => "too-long",
            Self::TimedOut | Self::Failed => "failed",
        }
    }
}

/// One finished request, for the user. Without path, headers and content, which can hold secrets.
#[derive(Debug, Clone, Serialize)]
pub struct Record {
    host: String,
    method: String,
    /// Milliseconds since 1970.
    started: u64,
    milliseconds: u64,
    /// Bytes of the bodies. The request counts from when its turn came, even if it then failed before
    /// it was sent.
    sent: usize,
    received: usize,
    /// The status of the answer, or why there was none.
    outcome: Result<u16, Failure>,
}

/// What the user can know and decide about a module's network access. The records last until Qne
/// ends (ADR-0010).
#[derive(Debug, Serialize)]
pub struct Overview {
    #[serde(flatten)]
    state: NetworkState,
    /// The newest last.
    records: Vec<Record>,
}

/// None if the module is not installed or does not ask for the network.
#[tauri::command]
pub fn network_access(
    modules: State<'_, Modules>,
    network: State<'_, Network>,
    id: ModuleId,
) -> Option<Overview> {
    let state = modules.network_of(&id)?;
    Some(Overview {
        state,
        records: network.records(&id),
    })
}

/// Takes the network away from a module, also while it is open, or gives it back. An error means that
/// it could not be saved.
#[tauri::command]
pub fn allow_network(
    modules: State<'_, Modules>,
    directory: State<'_, Directory>,
    storage: State<'_, Arc<Storage>>,
    id: ModuleId,
    allowed: bool,
) -> Result<(), String> {
    let changed = (modules.allow_network(&id, allowed, |choices| {
        choices.save(&directory.0, crate::choices::NETWORK)
    }))
    .map_err(|error| error.to_string());
    // Requests that waited for this.
    storage.wake();
    changed
}

/// How names lead to servers, and which of those to trust.
#[derive(Clone, Default)]
pub enum Route {
    #[default]
    Public,
    /// Every name to one address, trusting one authority, for tests with a server on this computer.
    #[cfg(any(test, feature = "dev-modules"))]
    Fixed(SocketAddr, Vec<u8>),
}

impl Route {
    /// `target` is an address and the file of the only authority to trust: `127.0.0.1:1,ca.der`.
    #[cfg(feature = "dev-modules")]
    pub fn for_development(target: &str) -> Result<Self, Box<dyn Error>> {
        let (address, authority) = target.split_once(',').ok_or("no authority")?;
        Ok(Self::Fixed(address.parse()?, std::fs::read(authority)?))
    }

    /// Follows no redirects unless the caller changes that.
    pub fn client(&self) -> Result<ClientBuilder, Box<dyn Error>> {
        match self {
            Self::Public => client(Public, server_trust::roots()),
            #[cfg(any(test, feature = "dev-modules"))]
            Self::Fixed(address, authority) => {
                let mut roots = RootCertStore::empty();
                roots.add(authority.as_slice().into())?;
                client(Fixed(*address), roots)
            }
        }
    }
}

pub struct Network {
    route: Route,
    /// Made for the first request, because most starts of Qne need none.
    client: OnceLock<Option<Client>>,
    slots: Semaphore,
    timeout: Duration,
    modules: Mutex<BTreeMap<ModuleId, Arc<Usage>>>,
}

/// Kept by module and not by opening, so that opening it again does not start from zero.
struct Usage {
    /// Requests that run or wait.
    admitted: Semaphore,
    slots: Semaphore,
    records: Mutex<VecDeque<Record>>,
}

impl Default for Network {
    fn default() -> Self {
        Self {
            route: Route::default(),
            client: OnceLock::new(),
            slots: Semaphore::new(MAX_AT_ONCE),
            timeout: TIMEOUT,
            modules: Mutex::default(),
        }
    }
}

impl Default for Usage {
    fn default() -> Self {
        Self {
            admitted: Semaphore::new(MAX_AT_ONCE_OF_ONE + MAX_WAITING_OF_ONE),
            slots: Semaphore::new(MAX_AT_ONCE_OF_ONE),
            records: Mutex::default(),
        }
    }
}

impl Network {
    pub fn new(route: Route) -> Self {
        Self {
            route,
            ..Self::default()
        }
    }

    /// Ends as soon as the grant does. Dropping the request closes its connection.
    pub async fn fetch(&self, request: Request, grant: &Grant) -> Result<Response, Failure> {
        let request = check(request, &grant.hosts)?;
        let usage = self.usage(&grant.module);
        let _admitted = usage.admitted.try_acquire().map_err(|_| Failure::Busy)?;
        let mut record = Record {
            host: request.url().host_str().unwrap_or_default().to_owned(),
            method: request.method().to_string(),
            started: (SystemTime::now().duration_since(UNIX_EPOCH))
                .map_or(0, |time| time.as_millis() as u64),
            milliseconds: 0,
            sent: 0,
            received: 0,
            outcome: Err(Failure::Ended),
        };
        let started = Instant::now();
        let sent = AtomicUsize::new(0);
        let result = tokio::select! {
            // First, so that an answer that comes at the same time does not count.
            biased;
            () = grant.ended.cancelled() => Err(Failure::Ended),
            result = tokio::time::timeout(self.timeout, self.send(&usage, request, &sent)) => {
                result.unwrap_or(Err(Failure::TimedOut))
            }
        };
        record.milliseconds = started.elapsed().as_millis() as u64;
        record.sent = sent.into_inner();
        record.received = result.as_ref().map_or(0, |response| response.body.len());
        record.outcome = result
            .as_ref()
            .map(|r| r.status)
            .map_err(|failure| *failure);
        let mut records = lock(&usage.records);
        if records.len() == MAX_RECORDS {
            records.pop_front();
        }
        records.push_back(record);
        result
    }

    fn usage(&self, module: &ModuleId) -> Arc<Usage> {
        Arc::clone(lock(&self.modules).entry(module.clone()).or_default())
    }

    fn records(&self, module: &ModuleId) -> Vec<Record> {
        lock(&self.usage(module).records).iter().cloned().collect()
    }

    fn client(&self) -> Option<&Client> {
        let client = self.client.get_or_init(|| {
            (self.route.client())
                .and_then(|client| Ok(client.build()?))
                .inspect_err(|error| eprintln!("modules have no network: {error}"))
                .ok()
        });
        client.as_ref()
    }

    async fn send(
        &self,
        usage: &Usage,
        request: reqwest::Request,
        sent: &AtomicUsize,
    ) -> Result<Response, Failure> {
        let client = self.client().ok_or(Failure::Failed)?;
        // First that of the module, so that it does not wait among all with everything it has.
        let _own = usage.slots.acquire().await.map_err(|_| Failure::Failed)?;
        let _slot = self.slots.acquire().await.map_err(|_| Failure::Failed)?;
        let body = request.body().and_then(|body| body.as_bytes());
        sent.store(body.map_or(0, <[u8]>::len), Ordering::Relaxed);
        let failed = |error: reqwest::Error| {
            eprintln!("a module's request failed: {}", error.without_url());
            Failure::Failed
        };
        let mut response = client.execute(request).await.map_err(failed)?;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(failed)? {
            if body.len() + chunk.len() > MAX_BODY {
                return Err(Failure::TooLong);
            }
            body.extend_from_slice(&chunk);
        }
        let headers = (response.headers().iter())
            .filter(|(name, _)| *name != "set-cookie")
            .filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_owned())))
            .collect();
        Ok(Response {
            status: response.status().as_u16(),
            headers,
            body: String::from_utf8_lossy(&body).into_owned(),
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn client(
    resolver: impl Resolve + 'static,
    roots: RootCertStore,
) -> Result<ClientBuilder, Box<dyn Error>> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let verifier = server_trust::Verifier::new(roots, Arc::clone(&provider))?;
    let mut tls = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .dangerous() // Only because the verifier is our own. It is stricter than the usual one.
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    // A resumed session would skip the verifier, and tell the server that two modules are one user.
    tls.resumption = Resumption::disabled();
    Ok(Client::builder()
        .tls_backend_preconfigured(tls)
        .user_agent("Qne")
        // Each address is checked against the manifest, so a module follows redirects itself.
        .redirect(redirect::Policy::none())
        // A proxy would look up the host itself, past `Public`.
        .no_proxy()
        .dns_resolver(resolver)
        // No connection outlives its request, or is shared by two modules.
        .pool_max_idle_per_host(0))
}

fn check(request: Request, hosts: &[String]) -> Result<reqwest::Request, Failure> {
    let url = Url::parse(&request.url).map_err(|_| Failure::Invalid)?;
    let allowed = url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && (url.host_str()).is_some_and(|host| hosts.iter().any(|allowed| allowed == host));
    if !allowed {
        return Err(Failure::Denied);
    }
    let method = match request.method.as_str() {
        "GET" => Method::GET,
        "HEAD" => Method::HEAD,
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "PATCH" => Method::PATCH,
        "DELETE" => Method::DELETE,
        _ => return Err(Failure::Invalid),
    };
    let mut headers = HeaderMap::new();
    for (name, value) in &request.headers {
        let name: HeaderName = name.parse().map_err(|_| Failure::Invalid)?;
        if !may_set(&name) {
            return Err(Failure::Invalid);
        }
        headers.insert(
            name,
            HeaderValue::from_str(value).map_err(|_| Failure::Invalid)?,
        );
    }
    let mut checked = reqwest::Request::new(method, url);
    *checked.headers_mut() = headers;
    *checked.body_mut() = request.body.map(Into::into);
    Ok(checked)
}

/// Not those that say who is asking or how the connection works. `host` could reach another site
/// on the same server.
fn may_set(name: &HeaderName) -> bool {
    let name = name.as_str();
    !matches!(
        name,
        "host"
            | "connection"
            | "content-length"
            | "transfer-encoding"
            | "te"
            | "trailer"
            | "upgrade"
            | "expect"
            | "keep-alive"
            | "cookie"
            | "origin"
            | "referer"
            | "user-agent"
            | "via"
            | "forwarded"
    ) && !["proxy-", "sec-", "x-forwarded-", "x-http-method"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// Looks up only public addresses. Otherwise the owner of an allowed host could point it at the
/// user's router or at a program on this computer. The connection uses the very addresses that were
/// checked.
struct Public;

impl Resolve for Public {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|address| is_public(address.ip()))
                .collect();
            if found.is_empty() {
                return Err(io::Error::other("the host has no public address").into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => is_public_v6(address),
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();
    !(address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19)))
}

/// Only 2000::/3 is in public use. Within it, some ranges are special or carry an IPv4 address.
fn is_public_v6(address: Ipv6Addr) -> bool {
    let [a, b, ..] = address.segments();
    (0x2000..0x4000).contains(&a)
        && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
        && a != 0x2002
        && !(a == 0x3fff && b < 0x1000)
}

/// Leads every name to one address, for tests with a server on this computer.
#[cfg(any(test, feature = "dev-modules"))]
struct Fixed(SocketAddr);

#[cfg(any(test, feature = "dev-modules"))]
impl Resolve for Fixed {
    fn resolve(&self, _: Name) -> Resolving {
        let address = self.0;
        Box::pin(async move { Ok(Box::new(std::iter::once(address)) as Addrs) })
    }
}

#[cfg(test)]
pub mod tests {
    #![allow(clippy::unwrap_used)]

    use std::{
        io::{Read as _, Write as _},
        net::TcpListener,
        sync::mpsc::{self, Receiver, Sender},
        thread,
    };

    use rcgen::{
        BasicConstraints, CertificateParams, CustomExtension, DnType, IsCa, Issuer, KeyPair,
    };
    use rustls::{HandshakeKind, pki_types::CertificateDer};
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::modules::tests::with_network;

    fn request(url: &str) -> Request {
        Request {
            url: url.into(),
            method: "GET".into(),
            headers: BTreeMap::new(),
            body: None,
        }
    }

    fn refusal(request: Request) -> Failure {
        let hosts = ["api.example.com".to_owned(), "127.0.0.1".to_owned()];
        check(request, &hosts).unwrap_err()
    }

    /// Issues certificates that only the tests trust.
    pub struct Authority(
        CertificateDer<'static>,
        Issuer<'static, KeyPair>,
        CertificateParams,
    );

    impl Authority {
        pub fn new(name: &str) -> Self {
            let key = KeyPair::generate().unwrap();
            let mut params = CertificateParams::default();
            params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
            params.distinguished_name.push(DnType::CommonName, name);
            let certificate = params.self_signed(&key).unwrap().der().clone();
            Self(certificate, Issuer::new(params.clone(), key), params)
        }

        /// For the same name and key.
        pub fn another_certificate(&self) -> CertificateDer<'static> {
            let mut params = self.2.clone();
            params.serial_number = Some(42.into());
            params.self_signed(self.1.key()).unwrap().der().clone()
        }

        /// A certificate for `other` with this authority as its issuer.
        pub fn sign(&self, other: &Self) -> CertificateDer<'static> {
            let certificate = other.2.signed_by(other.1.key(), &self.1).unwrap();
            certificate.der().clone()
        }

        pub fn certificate(&self) -> CertificateDer<'static> {
            self.0.clone()
        }

        /// A certificate and its key. `issuer` is the address where it says to find its issuer.
        pub fn issue(
            &self,
            host: &str,
            issuer: Option<&str>,
        ) -> (CertificateDer<'static>, KeyPair) {
            let mut params = CertificateParams::new([host.to_owned()]).unwrap();
            params.distinguished_name.push(DnType::CommonName, host);
            if let Some(url) = issuer {
                // AuthorityInfoAccess with one entry, caIssuers.
                let mut entry = b"\x06\x08\x2b\x06\x01\x05\x05\x07\x30\x02\x86".to_vec();
                entry.push(url.len() as u8);
                entry.extend(url.as_bytes());
                let length = entry.len() as u8;
                let mut access = vec![0x30, length + 2, 0x30, length];
                access.extend(entry);
                let id = [1, 3, 6, 1, 5, 5, 7, 1, 1];
                (params.custom_extensions).push(CustomExtension::from_oid_content(&id, access));
            }
            let key = KeyPair::generate().unwrap();
            let certificate = params.signed_by(&key, &self.1).unwrap();
            (certificate.der().clone(), key)
        }
    }

    const HOST: &str = "api.example.com";
    const URL: &str = "https://api.example.com/";

    /// What the server saw. Each comes once per connection.
    #[derive(Debug, PartialEq)]
    pub enum Seen {
        Request(String),
        /// The client closed the connection before it had an answer.
        Closed,
    }

    /// An HTTPS server for `HOST` on this computer. It answers a request with the next message from
    /// `answers`, and holds the connection until then.
    pub struct Server {
        address: SocketAddr,
        pub route: Route,
        network: Arc<Network>,
        pub seen: Receiver<Seen>,
        /// Connections that continued an earlier TLS session.
        resumed: Arc<AtomicUsize>,
        pub answers: Sender<Vec<u8>>,
    }

    pub fn server(issuer: Option<&str>) -> Server {
        let authority = Authority::new("Qne test authority");
        let (certificate, key) = authority.issue(HOST, issuer);
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate], key.serialize_der().try_into().unwrap())
            .unwrap();
        let config = Arc::new(config);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let route = Route::Fixed(address, authority.certificate().to_vec());
        let network = Arc::new(Network::new(route.clone()));
        let (saw, seen) = mpsc::channel();
        let resumed = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&resumed);
        let (answers, next) = mpsc::channel::<Vec<u8>>();
        let next = Arc::new(Mutex::new(next));
        thread::spawn(move || {
            for stream in listener.incoming() {
                let (saw, next) = (saw.clone(), Arc::clone(&next));
                let counter = Arc::clone(&counter);
                let tls = rustls::ServerConnection::new(Arc::clone(&config)).unwrap();
                let mut stream = rustls::StreamOwned::new(tls, stream.unwrap());
                thread::spawn(move || {
                    let mut bytes = [0; 4096];
                    let count = stream.read(&mut bytes).unwrap_or(0);
                    if count == 0 {
                        return;
                    }
                    if stream.conn.handshake_kind() == Some(HandshakeKind::Resumed) {
                        counter.fetch_add(1, Ordering::Relaxed);
                    }
                    let text = String::from_utf8_lossy(&bytes[..count]).into_owned();
                    let _ = saw.send(Seen::Request(text));
                    stream.sock.set_nonblocking(true).unwrap();
                    loop {
                        if let Ok(answer) = lock(&next).try_recv() {
                            stream.sock.set_nonblocking(false).unwrap();
                            // The client may hang up on an answer that is too long.
                            let _ = stream.write_all(&answer);
                            return;
                        }
                        match stream.read(&mut bytes) {
                            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                                thread::sleep(Duration::from_millis(1));
                            }
                            Ok(more) if more > 0 => {}
                            _ => {
                                let _ = saw.send(Seen::Closed);
                                return;
                            }
                        }
                    }
                });
            }
        });
        Server {
            address,
            route,
            network,
            seen,
            resumed,
            answers,
        }
    }

    impl Server {
        /// Only ends a test that has already failed; no result depends on how long it is.
        fn next(&self) -> Seen {
            self.seen.recv_timeout(Duration::from_secs(20)).unwrap()
        }

        pub fn request(&self) -> String {
            match self.next() {
                Seen::Request(text) => text,
                Seen::Closed => panic!("no request"),
            }
        }
    }

    fn grant(module: &str) -> Grant {
        Grant {
            module: module.parse().unwrap(),
            hosts: vec![HOST.into()],
            ended: CancellationToken::new(),
        }
    }

    /// Runs a request of its own while the test goes on.
    fn start(
        server: &Server,
        grant: Grant,
    ) -> tauri::async_runtime::JoinHandle<Result<Response, Failure>> {
        let network = Arc::clone(&server.network);
        tauri::async_runtime::spawn(async move { network.fetch(request(URL), &grant).await })
    }

    const OK: &[u8] = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nhi";

    pub fn block<T>(future: impl Future<Output = T>) -> T {
        tauri::async_runtime::block_on(future)
    }

    #[test]
    fn only_https_to_a_listed_host_is_allowed() {
        let hosts = ["api.example.com".to_owned()];
        for url in [
            "https://api.example.com/a?b=c",
            "https://API.example.com:443/",
        ] {
            assert!(check(request(url), &hosts).is_ok(), "{url}");
        }
        for url in [
            "http://api.example.com/",
            "https://api.example.com:8443/",
            "https://example.com/",
            "https://x.api.example.com/",
            "https://api.example.com./",
            "https://api.example.com.evil.com/",
            "https://evil.com/api.example.com",
            "https://api.example.com@evil.com/",
            "https://user@api.example.com/",
            "https://evil.com\\@api.example.com/",
            "file:///C:/Windows/win.ini",
            "ws://api.example.com/",
        ] {
            assert_eq!(refusal(request(url)), Failure::Denied, "{url}");
        }
        assert_eq!(refusal(request("/relative")), Failure::Invalid);
        assert!(check(request("https://api.example.com/"), &[]).is_err());
    }

    #[test]
    fn a_module_cannot_set_every_method_or_header() {
        for method in ["CONNECT", "TRACE", "get", "GET / HTTP/1.1\r\nHost: x"] {
            let mut request = request("https://api.example.com/");
            request.method = method.into();
            assert_eq!(refusal(request), Failure::Invalid, "{method}");
        }
        let with = |name: &str, value: &str| {
            let mut request = request("https://api.example.com/");
            request.headers.insert(name.into(), value.into());
            check(request, &["api.example.com".to_owned()])
        };
        assert!(with("Authorization", "Bearer x").is_ok());
        assert!(with("X-GitHub-Api-Version", "2022-11-28").is_ok());
        for name in [
            "Host",
            "cookie",
            "Sec-Fetch-Site",
            "Proxy-Authorization",
            "a b",
        ] {
            assert!(with(name, "x").is_err(), "{name}");
        }
        assert!(with("x-a", "x\r\nHost: evil.com").is_err());
    }

    #[test]
    fn addresses_inside_the_users_network_are_not_public() {
        for address in [
            "127.0.0.1",
            "0.0.0.0",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "198.18.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "fe80::1",
            "fc00::1",
            "fd00:ec2::254",
            "ff02::1",
            "64:ff9b::7f00:1",
            "2001::1",
            "2001:db8::1",
            "2002:7f00:1::",
        ] {
            assert!(!is_public(address.parse().unwrap()), "{address}");
        }
        for address in ["1.1.1.1", "172.32.0.1", "192.0.1.1", "2606:4700:4700::1111"] {
            assert!(is_public(address.parse().unwrap()), "{address}");
        }
    }

    #[test]
    fn a_name_that_leads_to_this_computer_is_not_reached() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("https://localhost:{port}/").parse().unwrap();
        let (network, usage) = (Network::default(), Usage::default());
        let request = reqwest::Request::new(Method::GET, url);
        let result = block(network.send(&usage, request, &AtomicUsize::new(0)));
        assert_eq!(result, Err(Failure::Failed));
        assert!(listener.accept().is_err(), "it was reached");
    }

    /// The certificate names the address of its issuer. Whoever fetched that would call any address
    /// that the owner of a host chose, before knowing whether to trust the certificate.
    #[test]
    fn a_certificate_makes_nobody_call_another_address() {
        let issuer = TcpListener::bind("127.0.0.1:0").unwrap();
        issuer.set_nonblocking(true).unwrap();
        let url = format!("http://{}/issuer.cer", issuer.local_addr().unwrap());
        let mut server = server(Some(&url));
        server.answers.send(OK.to_vec()).unwrap();
        // A trusted one, which Windows is asked about, and one that is not.
        let trusted = block(server.network.fetch(request(URL), &grant("test.one")));
        assert_eq!(trusted.unwrap().status, 200);
        let other = Authority::new("Qne other authority").certificate();
        server.network = Arc::new(Network::new(Route::Fixed(server.address, other.to_vec())));
        let refused = block(server.network.fetch(request(URL), &grant("test.one")));
        assert_eq!(refused, Err(Failure::Failed));
        assert!(issuer.accept().is_err(), "the issuer's address was called");
    }

    /// The only test that needs the internet, so it runs by hand.
    #[test]
    #[ignore = "needs the internet"]
    fn a_real_https_site_answers() {
        let grant = Grant {
            hosts: vec!["example.com".into()],
            ..grant("test.one")
        };
        let network = Network::default();
        let response = block(network.fetch(request("https://example.com/"), &grant)).unwrap();
        assert_eq!(response.status, 200);
        assert!(response.body.contains("Example Domain"));
    }

    #[test]
    fn an_answer_comes_back_without_cookies_and_redirects_are_not_followed() {
        let server = server(None);
        let answer = b"HTTP/1.1 302 Found\r\nlocation: https://api.example.com/2\r\nset-cookie: a=b\r\nlink: <a>\r\nlink: <b>\r\ncontent-length: 2\r\n\r\nhi";
        server.answers.send(answer.to_vec()).unwrap();
        let grant = grant("test.one");
        let response = block(server.network.fetch(request(URL), &grant)).unwrap();
        assert_eq!((response.status, response.body.as_str()), (302, "hi"));
        let header = |name| (response.headers.iter()).filter(move |(own, _)| own == name);
        assert_eq!(header("location").count(), 1);
        assert_eq!(header("link").count(), 2);
        assert_eq!(header("set-cookie").count(), 0);
        let received = server.request().to_lowercase();
        assert!(received.contains("user-agent: qne\r\n"), "{received}");
        assert!(!received.contains("cookie") && !received.contains("referer"));
        assert!(server.seen.try_recv().is_err(), "no second request");
    }

    #[test]
    fn an_answer_that_is_too_long_is_cut_off() {
        for length in [MAX_BODY, MAX_BODY + 1] {
            let server = server(None);
            let mut answer = b"HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n".to_vec();
            answer.splice(17..17, format!("content-length: {length}\r\n").into_bytes());
            answer.resize(answer.len() + length, b'x');
            server.answers.send(answer).unwrap();
            let result = block(server.network.fetch(request(URL), &grant("test.one")));
            if length == MAX_BODY {
                assert_eq!(result.unwrap().body.len(), length);
            } else {
                assert_eq!(result, Err(Failure::TooLong));
            }
        }
    }

    fn allow(modules: &Modules, allowed: bool) {
        let id = "test.one".parse().unwrap();
        modules.allow_network(&id, allowed, |_| Ok(())).unwrap();
    }

    #[test]
    fn a_choice_that_cannot_be_saved_never_gives_more_than_the_user_wanted() {
        let id = "test.one".parse().unwrap();
        let server = server(None);
        let (_root, modules) = with_network(&["test.one"], HOST);
        let fails = |_: &_| Err(io::Error::other("full"));
        let instance = modules.open(&id).unwrap().instance;
        let running = start(&server, modules.network(instance).unwrap());
        server.request();
        assert!(modules.allow_network(&id, false, fails).is_err());
        assert_eq!(block(running).unwrap(), Err(Failure::Ended));
        assert!(
            modules.network(instance).is_none(),
            "taken away all the same"
        );
        assert!(modules.allow_network(&id, true, fails).is_err());
        assert!(modules.network(instance).is_none(), "not given back");
        let state = || serde_json::to_value(modules.network_of(&id)).unwrap();
        let expected = |allowed, saved| serde_json::json!({ "hosts": [HOST], "allowed": allowed, "saved": saved, "lost": false });
        assert_eq!(state(), expected(false, false), "the user can know");
        // Another choice that is saved takes this one along.
        let other = "test.two".parse().unwrap();
        modules.allow_network(&other, false, |_| Ok(())).unwrap();
        assert_eq!(state(), expected(false, true));
    }

    /// What ends a module's requests, and whether it may make new ones afterwards.
    #[test]
    fn a_request_ends_with_the_permission_it_was_made_with() {
        type End = fn(&Modules, u64);
        let id = || "test.one".parse::<ModuleId>().unwrap();
        let ends: [(End, bool); 5] = [
            (|modules, instance| modules.close(instance), false),
            (|modules, _| modules.close_all(), false),
            (|modules, _| allow(modules, false), false),
            // The catalog has withdrawn the module.
            (|modules, _| modules.publish(BTreeMap::new()), false),
            // Taken away and given back: allowed again, but not for the old request.
            (
                |modules, _| {
                    allow(modules, false);
                    allow(modules, true);
                },
                true,
            ),
        ];
        for (index, (end, allowed_after)) in ends.into_iter().enumerate() {
            let server = server(None);
            let (_root, modules) = with_network(&["test.one"], HOST);
            let instance = modules.open(&id()).unwrap().instance;
            let running = start(&server, modules.network(instance).unwrap());
            server.request();
            // The server has the request and will not answer. Only `end` can end it.
            end(&modules, instance);
            let result = block(running).unwrap();
            assert_eq!(result, Err(Failure::Ended), "{index}");
            assert_eq!(server.next(), Seen::Closed, "{index}");
            assert_eq!(
                modules.network(instance).is_some(),
                allowed_after,
                "{index}"
            );
            assert_eq!(
                server.network.records(&id())[0].outcome,
                Err(Failure::Ended)
            );
        }
    }

    #[test]
    fn opening_a_module_again_does_not_revive_its_requests() {
        let server = server(None);
        let (_root, modules) = with_network(&["test.one"], HOST);
        let id = "test.one".parse().unwrap();
        let old = modules.open(&id).unwrap().instance;
        // Taken before closing, used afterwards, as by a call that was on its way.
        let late = modules.network(old).unwrap();
        let running = start(&server, modules.network(old).unwrap());
        server.request();
        modules.close(old);
        let new = modules.open(&id).unwrap().instance;
        assert_eq!(block(running).unwrap(), Err(Failure::Ended));
        assert_eq!(server.next(), Seen::Closed);
        assert_eq!(block(start(&server, late)).unwrap(), Err(Failure::Ended));
        assert!(
            modules.network(old).is_none(),
            "the old number has no rights"
        );
        // The answer that the old request waited for goes to the new one, which is alone.
        server.answers.send(OK.to_vec()).unwrap();
        let result = block(start(&server, modules.network(new).unwrap())).unwrap();
        assert_eq!(result.unwrap().body, "hi");
        server.request();
        assert!(server.seen.try_recv().is_err(), "nothing else arrived");
    }

    #[test]
    fn ending_one_module_leaves_the_others_alone() {
        let server = server(None);
        let (_root, modules) = with_network(&["test.one", "test.two"], HOST);
        let open = |id: &str| modules.open(&id.parse().unwrap()).unwrap().instance;
        let (one, two) = (open("test.one"), open("test.two"));
        let other = start(&server, modules.network(two).unwrap());
        server.request();
        allow(&modules, false);
        modules.close(one);
        server.answers.send(OK.to_vec()).unwrap();
        assert_eq!(block(other).unwrap().unwrap().status, 200);
    }

    #[test]
    fn one_module_cannot_use_all_connections_or_wait_without_limit() {
        let server = server(None);
        let greedy = grant("test.greedy");
        let again = || Grant {
            module: greedy.module.clone(),
            hosts: greedy.hosts.clone(),
            ended: greedy.ended.clone(),
        };
        let all: Vec<_> = (0..MAX_AT_ONCE_OF_ONE + MAX_WAITING_OF_ONE)
            .map(|_| start(&server, again()))
            .collect();
        for _ in 0..MAX_AT_ONCE_OF_ONE {
            server.request();
        }
        let usage = server.network.usage(&greedy.module);
        let deadline = Instant::now() + Duration::from_secs(20);
        while usage.admitted.available_permits() > 0 {
            assert!(Instant::now() < deadline, "there is no limit");
            thread::yield_now();
        }
        // Refused at once, also from a new opening.
        assert_eq!(block(start(&server, again())).unwrap(), Err(Failure::Busy));
        assert_eq!(
            server.network.slots.available_permits(),
            MAX_AT_ONCE - MAX_AT_ONCE_OF_ONE
        );
        // Another module gets through while the first one still holds everything it can.
        let other = start(&server, grant("test.other"));
        server.request();
        assert!(server.seen.try_recv().is_err(), "the others wait");
        // Ending the module frees everything at once.
        greedy.ended.cancel();
        for request in all {
            assert_eq!(block(request).unwrap(), Err(Failure::Ended));
        }
        assert_eq!(usage.slots.available_permits(), MAX_AT_ONCE_OF_ONE);
        for _ in 0..MAX_AT_ONCE_OF_ONE {
            assert_eq!(server.next(), Seen::Closed);
        }
        server.answers.send(OK.to_vec()).unwrap();
        assert_eq!(block(other).unwrap().unwrap().status, 200);
        assert_eq!(server.network.slots.available_permits(), MAX_AT_ONCE);
    }

    #[test]
    fn a_request_ends_in_time_also_while_it_waits() {
        let body = || Request {
            method: "POST".into(),
            body: Some("hi".into()),
            ..request(URL)
        };
        let mut server = server(None);
        let network = Arc::get_mut(&mut server.network).unwrap();
        network.timeout = Duration::from_millis(300);
        let result = block(server.network.fetch(body(), &grant("test.one")));
        assert_eq!(result, Err(Failure::TimedOut), "without an answer");
        Arc::get_mut(&mut server.network).unwrap().slots = Semaphore::new(0);
        let result = block(server.network.fetch(body(), &grant("test.one")));
        assert_eq!(result, Err(Failure::TimedOut), "without a turn");
        let records = server.network.records(&"test.one".parse().unwrap());
        assert_eq!(records.iter().map(|r| r.sent).collect::<Vec<_>>(), [2, 0]);
        assert_eq!(Failure::TimedOut.code(), "failed");
    }

    #[test]
    fn every_connection_is_checked_anew() {
        let server = server(None);
        for module in ["test.one", "test.one", "test.two"] {
            server.answers.send(OK.to_vec()).unwrap();
            block(server.network.fetch(request(URL), &grant(module))).unwrap();
        }
        assert_eq!(server.resumed.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn records_say_where_and_how_much_but_not_what() {
        let server = server(None);
        let grant = grant("test.one");
        for _ in 0..MAX_RECORDS + 1 {
            server.answers.send(OK.to_vec()).unwrap();
            let secret = Request {
                method: "POST".into(),
                headers: BTreeMap::from([("authorization".into(), "secret".into())]),
                body: Some("secret".into()),
                ..request("https://api.example.com/secret?secret")
            };
            block(server.network.fetch(secret, &grant)).unwrap();
        }
        let records = server.network.records(&grant.module);
        assert_eq!(records.len(), MAX_RECORDS);
        let record = serde_json::to_value(&records[0]).unwrap();
        assert_eq!(record["host"], HOST);
        assert_eq!(
            (&record["sent"], &record["received"]),
            (&6.into(), &2.into())
        );
        assert_eq!(record["outcome"]["Ok"], 200);
        assert!(!record.to_string().contains("secret"), "{record}");
        assert!(
            server
                .network
                .records(&"test.two".parse().unwrap())
                .is_empty()
        );
    }
}
