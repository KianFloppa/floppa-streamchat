//! Shared networking: one HTTP agent for the whole app and a TLS socket helper
//! (used by the Twitch chat WebSocket). Both honor HTTPS_PROXY if it is set.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

pub const USER_AGENT: &str = concat!("FloppaStreamChat/", env!("CARGO_PKG_VERSION"));
/// YouTube serves its normal web pages only to browser-like clients.
pub const BROWSER_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .root_certs(if cfg!(target_os = "android") { ureq::tls::RootCerts::WebPki } else { ureq::tls::RootCerts::PlatformVerifier })
            .build();
        ureq::Agent::config_builder()
            .tls_config(tls)
            .proxy(ureq::Proxy::try_from_env())
            .timeout_global(Some(Duration::from_secs(25)))
            .timeout_connect(Some(Duration::from_secs(10)))
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .build()
            .into()
    })
}

/// GET a URL and return the body as a string if the status is 2xx.
pub fn get_text(url: &str, headers: &[(&str, &str)]) -> Result<String, String> {
    let mut req = agent().get(url);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let mut resp = req.call().map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let body = resp
        .body_mut()
        .with_config()
        .limit(16 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    Ok(body)
}

pub fn get_json(url: &str, headers: &[(&str, &str)]) -> Result<serde_json::Value, String> {
    let text = get_text(url, headers)?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

pub fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    let mut resp = agent().get(url).call().map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    resp.body_mut()
        .with_config()
        .limit(32 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

fn tls_config() -> Arc<rustls::ClientConfig> {
    static CFG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    CFG.get_or_init(|| {
        #[cfg(not(target_os = "android"))]
        {
            use rustls_platform_verifier::ConfigVerifierExt;
            Arc::new(rustls::ClientConfig::with_platform_verifier().expect("TLS setup"))
        }
        #[cfg(target_os = "android")]
        {
            let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
            Arc::new(rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth())
        }
    })
    .clone()
}

pub type TlsStream = rustls::StreamOwned<rustls::ClientConnection, TcpStream>;

/// Open a TLS connection to host:port, tunneling through HTTPS_PROXY when set.
pub fn connect_tls(host: &str, port: u16) -> Result<TlsStream, String> {
    let proxy = std::env::var("HTTPS_PROXY")
        .or_else(|_| std::env::var("https_proxy"))
        .ok()
        .filter(|p| !p.is_empty());
    let tcp = match proxy {
        Some(p) => {
            let addr = p
                .trim_start_matches("http://")
                .trim_start_matches("https://")
                .trim_end_matches('/')
                .to_string();
            let mut s = TcpStream::connect(&addr).map_err(|e| format!("proxy: {e}"))?;
            s.set_read_timeout(Some(Duration::from_secs(15))).ok();
            write!(s, "CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n")
                .map_err(|e| e.to_string())?;
            let mut reader = BufReader::new(s.try_clone().map_err(|e| e.to_string())?);
            let mut line = String::new();
            reader.read_line(&mut line).map_err(|e| e.to_string())?;
            if !line.contains(" 200") {
                return Err(format!("proxy refused: {}", line.trim()));
            }
            loop {
                line.clear();
                reader.read_line(&mut line).map_err(|e| e.to_string())?;
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            s
        }
        None => {
            use std::net::ToSocketAddrs;
            let addr = (host, port)
                .to_socket_addrs()
                .map_err(|e| e.to_string())?
                .next()
                .ok_or("no address")?;
            TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| e.to_string())?
        }
    };
    tcp.set_nodelay(true).ok();
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
    let conn = rustls::ClientConnection::new(tls_config(), name).map_err(|e| e.to_string())?;
    Ok(rustls::StreamOwned::new(conn, tcp))
}

/// Percent-encode a query value.
pub fn urlenc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

static HIDPI: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Use 2x images only on high-DPI screens (saves memory on normal screens).
pub fn set_hidpi(v: bool) {
    HIDPI.store(v, std::sync::atomic::Ordering::Relaxed);
}

pub fn hidpi() -> bool {
    HIDPI.load(std::sync::atomic::Ordering::Relaxed)
}

/// Image scale to request: 1 or 2.
pub fn img_scale() -> u8 {
    if hidpi() { 2 } else { 1 }
}
