//! Network access for modules (ADR-0009): HTTPS to the hosts that the user saw before installing the
//! module, and nothing on the user's own network.

use std::{
    collections::BTreeMap,
    error::Error,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{Arc, OnceLock},
    time::Duration,
};

use reqwest::{
    Client, Method, Url,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{HeaderMap, HeaderName, HeaderValue},
    redirect,
};
use rustls::{ClientConfig, RootCertStore, pki_types::CertificateDer};
use schannel::{cert_context::ValidUses, cert_store::CertStore};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

const TIMEOUT: Duration = Duration::from_secs(30);
/// The answer passes through the shell in one piece.
const MAX_BODY: usize = 1 << 20;
const MAX_AT_ONCE: usize = 4;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    url: String,
    method: String,
    headers: BTreeMap<String, String>,
    body: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Response {
    status: u16,
    /// A name can occur more than once.
    headers: Vec<(String, String)>,
    body: String,
}

pub struct Network {
    /// Made for the first request, because most starts of Qne need none.
    client: OnceLock<Option<Client>>,
    slots: Semaphore,
    timeout: Duration,
}

impl Default for Network {
    fn default() -> Self {
        Self {
            client: OnceLock::new(),
            slots: Semaphore::new(MAX_AT_ONCE),
            timeout: TIMEOUT,
        }
    }
}

impl Network {
    /// `hosts` are those of the module's manifest.
    pub async fn fetch(
        &self,
        request: Request,
        hosts: &[String],
    ) -> Result<Response, &'static str> {
        let request = check(request, hosts)?;
        // Waiting for a slot counts too. Otherwise requests to a host that never answers would pile
        // up in Qne's memory.
        (tokio::time::timeout(self.timeout, self.send(request)).await).unwrap_or(Err("failed"))
    }

    fn client(&self) -> Option<&Client> {
        let client = self.client.get_or_init(|| {
            client()
                .inspect_err(|error| eprintln!("modules have no network: {error}"))
                .ok()
        });
        client.as_ref()
    }

    async fn send(&self, request: reqwest::Request) -> Result<Response, &'static str> {
        let client = self.client().ok_or("failed")?;
        let _slot = self.slots.acquire().await.map_err(|_| "failed")?;
        // The reason is not told: it could describe the user's network.
        let mut response = (client.execute(request).await).map_err(|error| {
            eprintln!("a module's request failed: {}", error.without_url());
            "failed"
        })?;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "failed")? {
            if body.len() + chunk.len() > MAX_BODY {
                return Err("too-long");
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

/// The authorities that Windows trusts for servers. Not with `rustls-native-certs`, which reads a file
/// instead if an environment variable names one, and panics at a certificate that it cannot read.
fn windows_roots() -> io::Result<Vec<CertificateDer<'static>>> {
    let for_servers = |uses| match uses {
        ValidUses::All => true,
        ValidUses::Oids(oids) => oids.iter().any(|oid| oid == "1.3.6.1.5.5.7.3.1"),
    };
    Ok(CertStore::open_current_user("ROOT")?
        .certs()
        .filter(|root| root.valid_uses().is_ok_and(for_servers))
        .filter(|root| root.is_time_valid().unwrap_or(false))
        .map(|root| root.to_der().to_vec().into())
        .collect())
}

fn client() -> Result<Client, Box<dyn Error>> {
    // Windows' own TLS fetches whatever address a certificate names for its issuer, also on the
    // user's network and before it trusts the certificate. This one fetches nothing.
    let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    // Also what the user or a company added to Windows.
    match windows_roots() {
        Ok(certificates) => {
            roots.add_parsable_certificates(certificates);
        }
        Err(error) => eprintln!("the certificates in Windows were not read: {error}"),
    }
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let tls = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Client::builder()
        .tls_backend_preconfigured(tls)
        .user_agent("Qne")
        // Each address is checked against the manifest, so a module follows redirects itself.
        .redirect(redirect::Policy::none())
        // A proxy would look up the host itself, past `Public`.
        .no_proxy()
        .dns_resolver(Public)
        .build()?)
}

fn check(request: Request, hosts: &[String]) -> Result<reqwest::Request, &'static str> {
    let url = Url::parse(&request.url).map_err(|_| "invalid")?;
    let allowed = url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && (url.host_str()).is_some_and(|host| hosts.iter().any(|allowed| allowed == host));
    if !allowed {
        return Err("denied");
    }
    let method = match request.method.as_str() {
        "GET" => Method::GET,
        "HEAD" => Method::HEAD,
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "PATCH" => Method::PATCH,
        "DELETE" => Method::DELETE,
        _ => return Err("invalid"),
    };
    let mut headers = HeaderMap::new();
    for (name, value) in &request.headers {
        let name: HeaderName = name.parse().map_err(|_| "invalid")?;
        if !may_set(&name) {
            return Err("invalid");
        }
        headers.insert(name, HeaderValue::from_str(value).map_err(|_| "invalid")?);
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::{
        io::{Read as _, Write as _},
        net::TcpListener,
        thread::{self, JoinHandle},
    };

    use super::*;

    fn request(url: &str) -> Request {
        Request {
            url: url.into(),
            method: "GET".into(),
            headers: BTreeMap::new(),
            body: None,
        }
    }

    fn refusal(request: Request) -> &'static str {
        let hosts = ["api.example.com".to_owned(), "127.0.0.1".to_owned()];
        check(request, &hosts).unwrap_err()
    }

    /// Answers one request, and gives back what it received.
    fn server(answer: Vec<u8>) -> (Url, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x", listener.local_addr().unwrap());
        let received = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = [0; 4096];
            let count = stream.read(&mut bytes).unwrap();
            // The client may hang up on an answer that is too long.
            let _ = stream.write_all(&answer);
            String::from_utf8_lossy(&bytes[..count]).to_lowercase()
        });
        (url.parse().unwrap(), received)
    }

    fn block<T>(future: impl Future<Output = T>) -> T {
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
            assert_eq!(refusal(request(url)), "denied", "{url}");
        }
        assert_eq!(refusal(request("/relative")), "invalid");
        assert!(check(request("https://api.example.com/"), &[]).is_err());
    }

    #[test]
    fn a_module_cannot_set_every_method_or_header() {
        for method in ["CONNECT", "TRACE", "get", "GET / HTTP/1.1\r\nHost: x"] {
            let mut request = request("https://api.example.com/");
            request.method = method.into();
            assert_eq!(refusal(request), "invalid", "{method}");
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
        let (mut url, _server) = server(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n".to_vec());
        url.set_host(Some("localhost")).unwrap();
        let network = Network::default();
        let request = reqwest::Request::new(Method::GET, url);
        assert_eq!(block(network.send(request)), Err("failed"));
    }

    #[test]
    fn what_windows_trusts_is_trusted() {
        let found = windows_roots().unwrap();
        let count = found.len();
        let (added, _) = RootCertStore::empty().add_parsable_certificates(found);
        assert!(added > 0, "{added} of {count}");
    }

    /// The certificate names the address of its issuer. Whoever fetched that would call any address
    /// that the owner of a host chose, before knowing whether to trust the certificate.
    #[test]
    fn a_certificate_makes_nobody_call_another_address() {
        let issuer = TcpListener::bind("127.0.0.1:0").unwrap();
        issuer.set_nonblocking(true).unwrap();
        let url = format!("http://{}/issuer.cer", issuer.local_addr().unwrap());
        // AuthorityInfoAccess with one entry, caIssuers.
        let mut entry = b"\x06\x08\x2b\x06\x01\x05\x05\x07\x30\x02\x86".to_vec();
        entry.push(url.len() as u8);
        entry.extend(url.as_bytes());
        let length = entry.len() as u8;
        let mut access = vec![0x30, length + 2, 0x30, length];
        access.extend(entry);

        let key = rcgen::KeyPair::generate().unwrap();
        let mut ca = rcgen::CertificateParams::default();
        // With the name of the certificate itself, nobody would look for an issuer.
        (ca.distinguished_name).push(rcgen::DnType::CommonName, "Test issuer");
        let ca = rcgen::Issuer::new(ca, &key);
        let mut params = rcgen::CertificateParams::new(["127.0.0.1".to_owned()]).unwrap();
        (params.custom_extensions).push(rcgen::CustomExtension::from_oid_content(
            &[1, 3, 6, 1, 5, 5, 7, 1, 1],
            access,
        ));
        let leaf = rcgen::KeyPair::generate().unwrap();
        let certificate = params.signed_by(&leaf, &ca).unwrap();
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![certificate.der().clone()],
                leaf.serialize_der().try_into().unwrap(),
            )
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut tls = rustls::ServerConnection::new(Arc::new(config)).unwrap();
            while tls.is_handshaking() {
                tls.complete_io(&mut stream)?;
            }
            io::Result::Ok(())
        });

        let url = format!("https://{host}/").parse().unwrap();
        let result = block(Network::default().send(reqwest::Request::new(Method::GET, url)));
        assert_eq!(result, Err("failed"));
        // Whether the server notices the refusal depends on the client.
        let _ = server.join().unwrap();
        assert!(issuer.accept().is_err(), "the issuer's address was called");
    }

    /// The only test that needs the internet, so it runs by hand.
    #[test]
    #[ignore = "needs the internet"]
    fn a_real_https_site_answers() {
        let hosts = ["example.com".to_owned()];
        let network = Network::default();
        let response = block(network.fetch(request("https://example.com/"), &hosts)).unwrap();
        assert_eq!(response.status, 200);
        assert!(response.body.contains("Example Domain"));
    }

    // From here on the server is addressed by number, which `check` never allows and which is not
    // looked up.

    #[test]
    fn an_answer_comes_back_without_cookies_and_redirects_are_not_followed() {
        let answer = b"HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:1/\r\nset-cookie: a=b\r\nlink: <a>\r\nlink: <b>\r\ncontent-length: 2\r\n\r\nhi";
        let (url, server) = server(answer.to_vec());
        let request = reqwest::Request::new(Method::GET, url);
        let response = block(Network::default().send(request)).unwrap();
        assert_eq!((response.status, response.body.as_str()), (302, "hi"));
        let header = |name| (response.headers.iter()).filter(move |(own, _)| own == name);
        assert_eq!(header("location").count(), 1);
        assert_eq!(header("link").count(), 2);
        assert_eq!(header("set-cookie").count(), 0);
        let received = server.join().unwrap();
        assert!(received.contains("user-agent: qne\r\n"), "{received}");
        assert!(!received.contains("cookie") && !received.contains("referer"));
    }

    #[test]
    fn a_request_that_waits_for_a_slot_ends_as_well() {
        let network = Network {
            slots: Semaphore::new(0),
            timeout: Duration::from_millis(50),
            ..Network::default()
        };
        let hosts = ["api.example.com".to_owned()];
        let result = block(network.fetch(request("https://api.example.com/"), &hosts));
        assert_eq!(result, Err("failed"));
    }

    #[test]
    fn an_answer_that_is_too_long_is_cut_off() {
        for length in [MAX_BODY, MAX_BODY + 1] {
            let mut answer = b"HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n".to_vec();
            answer.resize(answer.len() + length, b'x');
            let (url, _server) = server(answer);
            let request = reqwest::Request::new(Method::GET, url);
            let result = block(Network::default().send(request));
            if length == MAX_BODY {
                assert_eq!(result.unwrap().body.len(), length);
            } else {
                assert_eq!(result, Err("too-long"));
            }
        }
    }
}
