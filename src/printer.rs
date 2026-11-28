//! Live status from a Bambu printer on the local network (MQTT over TLS, port 8883).
//!
//! The printer must allow local connections: LAN Only Mode with Developer Mode on (newer
//! firmware refuses third-party connections otherwise). Read-only: RoboForge only asks
//! for and listens to status reports; it never sends print or motion commands.

use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Default, Debug)]
pub struct Conn {
    pub ip: String,
    pub serial: String,
    pub code: String,
}

impl Conn {
    pub fn load() -> Conn {
        let v = crate::settings::get("printer_lan");
        Conn { ip: v.first().cloned().unwrap_or_default(), serial: v.get(1).cloned().unwrap_or_default(), code: v.get(2).cloned().unwrap_or_default() }
    }
    pub fn save(&self) {
        crate::settings::set("printer_lan", &[self.ip.trim().to_string(), self.serial.trim().to_string(), self.code.trim().to_string()]);
    }
}

#[derive(Clone, Default, Debug)]
pub struct Status {
    pub state: String,
    pub file: String,
    pub percent: f64,
    pub remaining_min: f64,
    pub layer: i64,
    pub layers: i64,
    pub nozzle: f64,
    pub nozzle_target: f64,
    pub bed: f64,
    pub bed_target: f64,
    pub chamber: f64,
    pub error: i64,
}

impl Status {
    fn from(v: &Value) -> Status {
        let p = &v["print"];
        let f = |k: &str| p[k].as_f64().or_else(|| p[k].as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0);
        let s = |k: &str| p[k].as_str().unwrap_or("").to_string();
        // the H2C reports nozzle temperatures per extruder in some firmware
        let nozzle = if p["nozzle_temper"].is_null() {
            p["device"]["extruder"]["info"][0]["temp"].as_f64().map(|t| (t as i64 & 0xffff) as f64).unwrap_or(0.0)
        } else {
            f("nozzle_temper")
        };
        Status {
            state: s("gcode_state"),
            file: if s("subtask_name").is_empty() { s("gcode_file") } else { s("subtask_name") },
            percent: f("mc_percent"),
            remaining_min: f("mc_remaining_time"),
            layer: f("layer_num") as i64,
            layers: f("total_layer_num") as i64,
            nozzle,
            nozzle_target: f("nozzle_target_temper"),
            bed: f("bed_temper"),
            bed_target: f("bed_target_temper"),
            chamber: f("chamber_temper"),
            error: f("print_error") as i64,
        }
    }

    /// The printer's state in plain words.
    pub fn state_text(&self) -> &str {
        match self.state.as_str() {
            "RUNNING" => "Printing",
            "PAUSE" => "Paused",
            "FINISH" => "Finished",
            "FAILED" => "Failed",
            "PREPARE" => "Getting ready",
            "SLICING" => "Slicing",
            "IDLE" | "" => "Idle",
            other => other,
        }
    }
}

pub enum Msg {
    Connected,
    Status(Status),
    Error(String),
}

#[derive(Debug)]
struct AnyCert(Arc<rustls::crypto::CryptoProvider>);

impl rustls::client::danger::ServerCertVerifier for AnyCert {
    fn verify_server_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        // the printer uses its own self-signed certificate; the access code is the secret
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &rustls::pki_types::CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &rustls::pki_types::CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

fn rem_len(mut n: usize) -> Vec<u8> {
    let mut out = vec![];
    loop {
        let mut b = (n % 128) as u8;
        n /= 128;
        if n > 0 {
            b |= 0x80;
        }
        out.push(b);
        if n == 0 {
            return out;
        }
    }
}

fn mqtt_str(s: &str) -> Vec<u8> {
    let mut v = (s.len() as u16).to_be_bytes().to_vec();
    v.extend_from_slice(s.as_bytes());
    v
}

fn packet(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut p = vec![kind];
    p.extend(rem_len(body.len()));
    p.extend_from_slice(body);
    p
}

pub fn connect_packet(client: &str, user: &str, pass: &str) -> Vec<u8> {
    let mut b = mqtt_str("MQTT");
    b.push(4); // MQTT 3.1.1
    b.push(0xC2); // user name, password, clean session
    b.extend(60u16.to_be_bytes());
    b.extend(mqtt_str(client));
    b.extend(mqtt_str(user));
    b.extend(mqtt_str(pass));
    packet(0x10, &b)
}

pub fn subscribe_packet(topic: &str) -> Vec<u8> {
    let mut b = 1u16.to_be_bytes().to_vec();
    b.extend(mqtt_str(topic));
    b.push(0);
    packet(0x82, &b)
}

pub fn publish_packet(topic: &str, payload: &str) -> Vec<u8> {
    let mut b = mqtt_str(topic);
    b.extend_from_slice(payload.as_bytes());
    packet(0x30, &b)
}

/// Read one MQTT packet: (type byte, body).
fn read_packet(s: &mut impl Read) -> std::io::Result<(u8, Vec<u8>)> {
    let mut h = [0u8; 1];
    s.read_exact(&mut h)?;
    let (mut len, mut mul) = (0usize, 1usize);
    loop {
        let mut b = [0u8; 1];
        s.read_exact(&mut b)?;
        len += (b[0] & 0x7f) as usize * mul;
        if b[0] & 0x80 == 0 {
            break;
        }
        mul *= 128;
    }
    let mut body = vec![0u8; len];
    s.read_exact(&mut body)?;
    Ok((h[0], body))
}

/// Merge a partial report into the full picture (reports only carry what changed).
fn merge(into: &mut Value, from: &Value) {
    match (into, from) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                merge(a.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (a, b) => *a = b.clone(),
    }
}

fn run(conn: Conn, tx: Sender<Msg>) -> Result<(), String> {
    let addr = format!("{}:8883", conn.ip.trim());
    let sock = addr.parse().map_err(|_| "That printer address doesn't look like an IP address (for example 192.168.1.50).".to_string())?;
    let tcp = TcpStream::connect_timeout(&sock, Duration::from_secs(6)).map_err(|e| format!("Couldn't reach the printer at {}: {e}. Check the IP address and that the printer is on.", conn.ip))?;
    tcp.set_read_timeout(Some(Duration::from_secs(1))).ok();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyCert(provider)))
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from("bambulab").map_err(|e| e.to_string())?;
    let tls = rustls::ClientConnection::new(Arc::new(cfg), name.to_owned()).map_err(|e| e.to_string())?;
    let mut s = rustls::StreamOwned::new(tls, tcp);
    s.write_all(&connect_packet(&format!("roboforge-{}", std::process::id()), "bblp", conn.code.trim())).map_err(|e| format!("The printer closed the connection: {e}. Is LAN Only Mode with Developer Mode on?"))?;
    let start = Instant::now();
    loop {
        match read_packet(&mut s) {
            Ok((t, body)) if t >> 4 == 2 => {
                if body.get(1).copied().unwrap_or(1) != 0 {
                    return Err("The printer refused the access code. Check it on the printer's screen (Settings → LAN Only / Network).".into());
                }
                break;
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {
                if start.elapsed() > Duration::from_secs(8) {
                    return Err("The printer didn't answer. Is LAN Only Mode with Developer Mode turned on?".into());
                }
            }
            Err(e) => return Err(format!("The printer closed the connection: {e}. Is Developer Mode on?")),
        }
    }
    let serial = conn.serial.trim().to_string();
    s.write_all(&subscribe_packet(&format!("device/{serial}/report"))).map_err(|e| e.to_string())?;
    s.write_all(&publish_packet(&format!("device/{serial}/request"), r#"{"pushing":{"sequence_id":"1","command":"pushall"}}"#)).map_err(|e| e.to_string())?;
    if tx.send(Msg::Connected).is_err() {
        return Ok(());
    }
    let mut full = Value::Object(Default::default());
    let mut last_ping = Instant::now();
    let mut last_msg = Instant::now();
    loop {
        if last_ping.elapsed() > Duration::from_secs(30) {
            s.write_all(&[0xC0, 0x00]).map_err(|e| e.to_string())?;
            last_ping = Instant::now();
        }
        match read_packet(&mut s) {
            Ok((t, body)) if t >> 4 == 3 => {
                let tl = u16::from_be_bytes([body[0], body[1]]) as usize;
                let mut at = 2 + tl;
                if (t >> 1) & 3 > 0 {
                    at += 2; // packet id for QoS 1/2
                }
                if let Ok(v) = serde_json::from_slice::<Value>(&body[at.min(body.len())..]) {
                    merge(&mut full, &v);
                    last_msg = Instant::now();
                    if tx.send(Msg::Status(Status::from(&full))).is_err() {
                        return Ok(());
                    }
                }
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {
                if last_msg.elapsed() > Duration::from_secs(90) {
                    return Err("No news from the printer for a while — it may have gone to sleep or lost Wi-Fi.".into());
                }
            }
            Err(e) => return Err(format!("Lost the printer: {e}")),
        }
    }
}

/// Start watching the printer; messages arrive on the returned channel until it's dropped.
pub fn watch(conn: Conn) -> Receiver<Msg> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        if let Err(e) = run(conn, tx.clone()) {
            let _ = tx.send(Msg::Error(e));
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets() {
        assert_eq!(rem_len(0), vec![0]);
        assert_eq!(rem_len(321), vec![0xC1, 0x02]);
        let c = connect_packet("rf", "bblp", "12345678");
        assert_eq!(c[0], 0x10);
        assert_eq!(c[1] as usize, c.len() - 2);
        let (t, body) = read_packet(&mut std::io::Cursor::new(publish_packet("a/b", "{}"))).unwrap();
        assert_eq!(t, 0x30);
        assert_eq!(&body[5..], b"{}");
    }

    #[test]
    fn reports_merge() {
        let mut full = Value::Object(Default::default());
        merge(&mut full, &serde_json::json!({"print": {"gcode_state": "RUNNING", "mc_percent": 10, "bed_temper": 55.0}}));
        merge(&mut full, &serde_json::json!({"print": {"mc_percent": 42}}));
        let s = Status::from(&full);
        assert_eq!(s.percent, 42.0);
        assert_eq!(s.bed, 55.0);
        assert_eq!(s.state_text(), "Printing");
    }
}
