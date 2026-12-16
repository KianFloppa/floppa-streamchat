//! A tiny obs-websocket 5 client: connect, log in (optional password), send one or more requests, close.
//! `Session` is one open connection; `call_vendor` is the one-shot form.
//!
//! Used by the Instagram Live page: Floppa Studio's Aitum Stream Suite has the vendor request `set_output_target`
//! (server + key of a stream output, `"start": true` starts it) and `stop_output`. Instagram gives a new key every
//! time, so pasting it here starts the vertical output in one click.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// Default address of obs-websocket (OBS 28+ and Floppa Studio).
pub const DEFAULT_ADDRESS: &str = "ws://127.0.0.1:4455";
/// Aitum Stream Suite's obs-websocket vendor name.
pub const AITUM: &str = "aitum-stream-suite";

/// Standard base64 (obs-websocket's login uses it).
fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// obs-websocket 5 login string: base64(sha256(base64(sha256(password + salt)) + challenge)).
pub fn auth_string(password: &str, salt: &str, challenge: &str) -> String {
    let secret = b64(&Sha256::digest(format!("{password}{salt}").as_bytes()));
    b64(&Sha256::digest(format!("{secret}{challenge}").as_bytes()))
}

/// "ws://host:port" -> (host, port). Only plain ws:// on this PC or the local network.
fn host_port(address: &str) -> Result<(String, u16), String> {
    let a = address.trim().trim_end_matches('/');
    let rest = a.strip_prefix("ws://").ok_or("The address has to start with ws:// (for example ws://127.0.0.1:4455)")?;
    let (host, port) = rest.rsplit_once(':').ok_or("The address needs a port (for example ws://127.0.0.1:4455)")?;
    let port: u16 = port.parse().map_err(|_| "The port in the address isn't a number".to_string())?;
    if host.is_empty() {
        return Err("The address has no host".into());
    }
    Ok((host.to_string(), port))
}

type Ws = tungstenite::WebSocket<TcpStream>;

fn read_json(ws: &mut Ws) -> Result<Value, String> {
    loop {
        match ws.read() {
            Ok(tungstenite::Message::Text(t)) => return serde_json::from_str(&t).map_err(|e| e.to_string()),
            Ok(tungstenite::Message::Close(f)) => {
                let why = f.map(|f| f.reason.to_string()).unwrap_or_default();
                return Err(if why.contains("Authentication") || why.contains("authentication") {
                    "Floppa Studio refused the password (Tools > WebSocket Server Settings)".into()
                } else if why.is_empty() {
                    "Floppa Studio closed the connection".into()
                } else {
                    format!("Floppa Studio closed the connection: {why}")
                });
            }
            Ok(_) => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// One logged-in connection to obs-websocket. `call_vendor` opens one for a single job; the Floppa Studio link
/// (studio.rs) keeps one open and says hello on it every few seconds.
pub struct Session {
    ws: Ws,
    next_id: u64,
}

impl Session {
    /// Connects and logs in (obs-websocket 5: Hello, Identify, Identified).
    pub fn open(address: &str, password: &str) -> Result<Session, String> {
        let (host, port) = host_port(address)?;
        let addr = (host.as_str(), port)
            .to_socket_addrs()
            .map_err(|e| e.to_string())?
            .next()
            .ok_or("The address could not be found")?;
        let sock = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|_| {
            "Floppa Studio isn't reachable. Start it, and turn on Tools > WebSocket Server Settings > Enable WebSocket server.".to_string()
        })?;
        sock.set_read_timeout(Some(Duration::from_secs(10))).ok();
        sock.set_write_timeout(Some(Duration::from_secs(10))).ok();
        let url = format!("ws://{host}:{port}/");
        let req = tungstenite::http::Request::builder()
            .uri(&url)
            .header("Host", format!("{host}:{port}"))
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", tungstenite::handshake::client::generate_key())
            .body(())
            .map_err(|e| e.to_string())?;
        // no Sec-WebSocket-Protocol: obs-websocket then talks JSON (its default)
        let (mut ws, _) = tungstenite::client(req, sock).map_err(|e| e.to_string())?;

        // Hello (op 0) -> Identify (op 1) -> Identified (op 2)
        let hello = read_json(&mut ws)?;
        if hello["op"] != 0 {
            return Err("This isn't obs-websocket 5 (needs OBS 28 or newer, or Floppa Studio)".into());
        }
        let mut identify = json!({"rpcVersion": 1, "eventSubscriptions": 0});
        if let Some(a) = hello["d"].get("authentication") {
            if password.is_empty() {
                return Err("Floppa Studio's WebSocket server has a password: enter it below".into());
            }
            identify["authentication"] =
                json!(auth_string(password, a["salt"].as_str().unwrap_or(""), a["challenge"].as_str().unwrap_or("")));
        }
        send(&mut ws, json!({"op": 1, "d": identify}))?;
        let identified = read_json(&mut ws)?;
        if identified["op"] != 2 {
            return Err("Floppa Studio didn't accept the login".into());
        }
        Ok(Session { ws, next_id: 0 })
    }

    /// Runs one vendor request and returns the vendor's answer, or the error in plain words.
    pub fn call(&mut self, vendor: &str, kind: &str, data: Value) -> Result<Value, String> {
        let id = format!("floppa-{}", self.next_id);
        self.next_id += 1;
        send(
            &mut self.ws,
            json!({"op": 6, "d": {"requestType": "CallVendorRequest", "requestId": id,
                "requestData": {"vendorName": vendor, "requestType": kind, "requestData": data}}}),
        )?;
        let answer = loop {
            let m = read_json(&mut self.ws)?;
            if m["op"] == 7 && m["d"]["requestId"] == id.as_str() {
                break m;
            }
        };
        let status = &answer["d"]["requestStatus"];
        if status["result"] != true {
            let comment = status["comment"].as_str().unwrap_or("");
            return Err(if comment.contains("vendor") || status["code"] == 604 || status["code"] == 605 {
                UNKNOWN_REQUEST.into()
            } else {
                format!("Floppa Studio said no: {comment}")
            });
        }
        let vendor_answer = answer["d"]["responseData"]["responseData"].clone();
        if vendor_answer["success"] == false {
            return Err(vendor_answer["error"].as_str().unwrap_or("the request failed").to_string());
        }
        Ok(vendor_answer)
    }

    pub fn close(mut self) {
        let _ = self.ws.close(None);
    }
}

/// What `Session::call` answers when the other side doesn't have the request (plain OBS, or an older Floppa Studio).
pub const UNKNOWN_REQUEST: &str =
    "Floppa Studio doesn't know this request: it needs Floppa Studio 0.3.0 or newer (with Aitum Stream Suite built in)";

fn send(ws: &mut Ws, v: Value) -> Result<(), String> {
    ws.send(tungstenite::Message::Text(v.to_string().into())).map_err(|e| e.to_string())
}

/// Connects, logs in and runs `requests` (vendor name, request type, data) in order. Returns each vendor answer.
/// Stops at the first request that fails and returns its error in plain words.
pub fn call_vendor(address: &str, password: &str, requests: &[(&str, &str, Value)]) -> Result<Vec<Value>, String> {
    let mut session = Session::open(address, password)?;
    let mut answers = Vec::new();
    for (vendor, kind, data) in requests {
        answers.push(session.call(vendor, kind, data.clone())?);
    }
    session.close();
    Ok(answers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(b64(b""), "");
        assert_eq!(b64(b"f"), "Zg==");
        assert_eq!(b64(b"fo"), "Zm8=");
        assert_eq!(b64(b"foo"), "Zm9v");
        assert_eq!(b64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn auth_string_matches_the_protocol_example() {
        // obs-websocket 5 protocol docs: password "supersecretpassword", salt and challenge from its example
        let s = auth_string(
            "supersecretpassword",
            "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
            "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=",
        );
        assert_eq!(s, "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=");
    }

    #[test]
    fn address_parsing() {
        assert_eq!(host_port("ws://127.0.0.1:4455").unwrap(), ("127.0.0.1".to_string(), 4455));
        assert_eq!(host_port(" ws://localhost:4455/ ").unwrap(), ("localhost".to_string(), 4455));
        assert!(host_port("http://127.0.0.1:4455").is_err());
        assert!(host_port("ws://127.0.0.1").is_err());
    }

    /// A fake obs-websocket server with a password: login, then answers set_output_target like Floppa Studio.
    #[test]
    fn talks_to_a_fake_server() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (sock, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(sock).unwrap();
            let salt = "c2FsdA==";
            let challenge = "Y2hhbGxlbmdl";
            ws.send(tungstenite::Message::Text(
                json!({"op": 0, "d": {"rpcVersion": 1, "authentication": {"salt": salt, "challenge": challenge}}})
                    .to_string()
                    .into(),
            ))
            .unwrap();
            let identify: Value = serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap();
            assert_eq!(identify["d"]["authentication"], auth_string("pw", salt, challenge));
            ws.send(tungstenite::Message::Text(json!({"op": 2, "d": {"negotiatedRpcVersion": 1}}).to_string().into()))
                .unwrap();
            let req: Value = serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap();
            assert_eq!(req["d"]["requestData"]["vendorName"], AITUM);
            assert_eq!(req["d"]["requestData"]["requestType"], "set_output_target");
            assert_eq!(req["d"]["requestData"]["requestData"]["start"], true);
            ws.send(tungstenite::Message::Text(
                json!({"op": 7, "d": {"requestId": req["d"]["requestId"], "requestStatus": {"result": true, "code": 100},
                    "responseData": {"vendorName": AITUM, "requestType": "set_output_target", "responseData": {"success": true}}}})
                .to_string()
                .into(),
            ))
            .unwrap();
            let _ = ws.read();
        });
        let r = call_vendor(
            &format!("ws://127.0.0.1:{port}"),
            "pw",
            &[(AITUM, "set_output_target", json!({"output": "Instagram", "server": "rtmps://x", "key": "k", "start": true}))],
        )
        .unwrap();
        assert_eq!(r[0]["success"], true);
        server.join().unwrap();
    }
}
