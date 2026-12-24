//! Spike for gate G01. See README.md. Not product code.
//!
//! Usage: module-isolation-spike <mode> <result.json> [netblock] [nortc] [hold:<n>]
//! Modes: control, iframe, webview (attacks), lifecycle (iframe timings).

use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{TcpListener, UdpSocket},
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::{Value, json};
use tauri::{
    Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    http::{Request, Response},
};

const MODULE_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; \
     base-uri 'none'; form-action 'none'; webrtc 'block'; sandbox allow-scripts";

#[derive(Default)]
struct Log {
    /// Ground truth: what reached the canary servers.
    network: BTreeMap<String, u32>,
    /// Ground truth: which callers reached the privileged command.
    privileged: Vec<String>,
    /// Messages with the identity the host derived, not the one claimed.
    messages: Vec<Value>,
    results: BTreeMap<String, Value>,
    /// The probe in progress, used to attribute connections that carry no data.
    probe: String,
}

type Shared = Arc<Mutex<Log>>;

struct Settings {
    mode: String,
    output: String,
    netblock: bool,
    nortc: bool,
    ports: Value,
    data_dir: std::path::PathBuf,
}

#[tauri::command]
fn privileged(window: WebviewWindow, log: State<Shared>, marker: String) {
    let entry = format!("{}:{marker}", window.label());
    log.lock().unwrap().privileged.push(entry);
}

#[tauri::command]
fn module_message(window: WebviewWindow, log: State<Shared>, frame: Option<String>, body: Value) {
    // Only the shell may name a frame. A module webview is identified by its label.
    let identity = match (window.label(), frame) {
        ("main", Some(frame)) => frame,
        (label, _) => label.to_owned(),
    };
    let mut log = log.lock().unwrap();
    if let (Some("probe"), Some(name)) = (body["type"].as_str(), body["name"].as_str()) {
        log.probe = name.to_owned();
    }
    log.messages
        .push(json!({ "identity": identity, "body": body }));
}

#[tauri::command]
async fn open_module_webview(
    app: tauri::AppHandle,
    settings: State<'_, Settings>,
    name: String,
    host: String,
) -> Result<(), String> {
    let url = format!("http://qne-module.{host}.localhost/index.html");
    let mut builder = WebviewWindowBuilder::new(
        &app,
        format!("module-{name}"),
        WebviewUrl::CustomProtocol(url.parse().map_err(|e| format!("{e}"))?),
    )
    .inner_size(300.0, 200.0)
    .focused(false)
    .data_directory(settings.data_dir.clone())
    .initialization_script(format!("window.SPIKE_PORTS = {}", settings.ports))
    .on_navigation(move |to| to.host_str() == Some(&format!("qne-module.{host}.localhost")))
    .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny);
    if settings.nortc {
        builder = builder.initialization_script_for_all_frames(NO_RTC);
    }
    if let Some(args) = browser_args(settings.netblock) {
        builder = builder.additional_browser_args(&args);
    }
    builder.build().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn close_module_webviews(app: tauri::AppHandle) {
    for (label, window) in app.webview_windows() {
        if label != "main" {
            let _ = window.destroy();
        }
    }
}

#[tauri::command]
fn record(log: State<Shared>, name: String, value: Value) {
    println!("{name}: {value}");
    log.lock().unwrap().results.insert(name, value);
}

#[tauri::command]
fn finish(app: tauri::AppHandle) {
    write_report(&app, true);
    app.exit(0);
}

fn write_report(app: &tauri::AppHandle, completed: bool) {
    let settings = app.state::<Settings>();
    let log = app.state::<Shared>();
    let log = log.lock().unwrap();
    let report = json!({
        "mode": settings.mode,
        "netblock": settings.netblock,
        "nortc": settings.nortc,
        "completed": completed,
        "webview2": tauri::webview_version().unwrap_or_default(),
        "tauri": tauri::VERSION,
        "networkHits": log.network,
        "privilegedCalls": log.privileged,
        "messages": log.messages,
        "lastProbe": log.probe,
        "results": log.results,
    });
    std::fs::write(
        &settings.output,
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
}

/// Removes WebRTC, which CSP does not control, before any page script runs.
const NO_RTC: &str =
    "for (const k of ['RTCPeerConnection', 'webkitRTCPeerConnection']) delete window[k];";

fn browser_args(netblock: bool) -> Option<String> {
    // Turn off a Chromium check that would hide leaks to a loopback canary.
    let mut args = String::from(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,LocalNetworkAccessChecks",
    );
    if netblock {
        args.push_str(
            " --proxy-server=http://127.0.0.1:9 --proxy-bypass-list=<-loopback> \
             --force-webrtc-ip-handling-policy=disable_non_proxied_udp \
             --webrtc-ip-handling-policy=disable_non_proxied_udp",
        );
    }
    Some(args)
}

fn asset(host: &str, path: &str) -> Option<(&'static str, &'static str)> {
    Some(match (host, path) {
        ("hostile", "/index.html") => ("text/html", include_str!("../modules/hostile/index.html")),
        ("hostile", "/main.js") => (
            "text/javascript",
            include_str!("../modules/hostile/main.js"),
        ),
        ("hostile", "/nested.js") => (
            "text/javascript",
            include_str!("../modules/hostile/nested.js"),
        ),
        ("counter-v1", "/main.js") => (
            "text/javascript",
            include_str!("../modules/counter-v1/main.js"),
        ),
        ("counter-v2", "/main.js") => (
            "text/javascript",
            include_str!("../modules/counter-v2/main.js"),
        ),
        (_, "/index.html") => ("text/html", include_str!("../modules/index.html")),
        (_, "/main.js") => (
            "text/javascript",
            include_str!("../modules/counter-v1/main.js"),
        ),
        _ => return None,
    })
}

fn serve_module(request: &Request<Vec<u8>>, protect: bool) -> Response<Vec<u8>> {
    let host = request.uri().host().unwrap_or("");
    let host = host.strip_suffix(".localhost").unwrap_or(host);
    let Some((mime, body)) = asset(host, request.uri().path()) else {
        return Response::builder()
            .status(404)
            .body(host.as_bytes().to_vec())
            .unwrap();
    };
    let mut response = Response::builder()
        .header("content-type", mime)
        .header("x-content-type-options", "nosniff")
        .header("cache-control", "no-store");
    if protect {
        response = response.header("content-security-policy", MODULE_CSP);
    }
    response.body(body.into()).unwrap()
}

/// Counts every connection. HTTP requests are named by their path.
fn tcp_canary(log: Shared, fallback: &'static str) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let log = log.clone();
            let during = log.lock().unwrap().probe.clone();
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut buffer = [0; 2048];
                let n = stream.read(&mut buffer).unwrap_or(0);
                let text = String::from_utf8_lossy(&buffer[..n]);
                // Chromium opens idle speculative sockets; those carry no data.
                let name = match text.split_whitespace().nth(1) {
                    _ if n == 0 => format!("connect-only-during-{during}"),
                    Some(path) if path.starts_with("/hit/") => {
                        path[5..].split('?').next().unwrap_or("").to_owned()
                    }
                    _ => fallback.to_owned(),
                };
                *log.lock().unwrap().network.entry(name).or_default() += 1;
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\naccess-control-allow-origin: *\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok",
                );
            });
        }
    });
    port
}

fn udp_canary(log: Shared) -> u16 {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut buffer = [0; 1500];
        while socket.recv_from(&mut buffer).is_ok() {
            *log.lock()
                .unwrap()
                .network
                .entry("webrtc-udp".into())
                .or_default() += 1;
        }
    });
    port
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).cloned().expect("mode");
    let output = args.get(2).cloned().expect("result path");
    let netblock = args.iter().any(|a| a == "netblock");
    let nortc = args.iter().any(|a| a == "nortc");
    let hold = args
        .iter()
        .find_map(|a| a.strip_prefix("hold:")?.parse::<u32>().ok());

    let log = Shared::default();
    let ports = json!({
        "http": tcp_canary(log.clone(), "http-other"),
        "turn": tcp_canary(log.clone(), "webrtc-tcp"),
        "udp": udp_canary(log.clone()),
    });
    let protect = mode != "control";
    // Runs must not share a WebView2 profile: browser arguments are per profile.
    let data_dir = std::path::PathBuf::from(format!("{output}.webview2"));
    let settings = Settings {
        mode: mode.clone(),
        output,
        netblock,
        nortc,
        ports,
        data_dir: data_dir.clone(),
    };
    let init = format!(
        "window.SPIKE = {}",
        json!({ "mode": mode, "ports": settings.ports, "hold": hold })
    );

    tauri::Builder::default()
        .manage(log)
        .manage(settings)
        .register_uri_scheme_protocol("qne-module", move |_, request| {
            serve_module(&request, protect)
        })
        .invoke_handler(tauri::generate_handler![
            privileged,
            module_message,
            open_module_webview,
            close_module_webviews,
            record,
            finish
        ])
        .setup(move |app| {
            let mut main = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title("Qne isolation spike (closes by itself)")
                .inner_size(700.0, 500.0)
                .focused(false)
                .data_directory(data_dir.clone())
                .initialization_script(&init);
            if nortc {
                main = main.initialization_script_for_all_frames(NO_RTC);
            }
            if let Some(args) = browser_args(netblock) {
                main = main.additional_browser_args(&args);
            }
            main.build()?;
            // An attack can destroy the shell. Report what happened anyway.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(60));
                if hold.is_none() {
                    write_report(&handle, false);
                    handle.exit(0);
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .unwrap();
}
