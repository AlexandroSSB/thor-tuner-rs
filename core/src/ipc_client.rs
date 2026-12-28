// Persistent IPC client to thortuner-d:
// Prefers abstract Unix Domain Socket (\0thor_tuner_rs_v1, kernel SO_PEERCRED auth);
// falls back seamlessly to loopback TCP (127.0.0.1:47319 + token).

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
#[cfg(any(target_os = "linux", target_os = "android"))]
use std::os::unix::net::{SocketAddr as UnixAddr, UnixStream};
use std::sync::Mutex;
use std::time::Duration;

const ADDR: &str = "127.0.0.1:47319";
pub const UDS_NAME: &[u8] = b"thor_tuner_rs_v1";

enum IpcStream {
    Tcp(TcpStream),
    #[cfg(any(target_os = "linux", target_os = "android"))]
    Unix(UnixStream),
}

impl IpcStream {
    fn try_clone(&self) -> io::Result<Self> {
        match self {
            IpcStream::Tcp(s) => Ok(IpcStream::Tcp(s.try_clone()?)),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            IpcStream::Unix(s) => Ok(IpcStream::Unix(s.try_clone()?)),
        }
    }

    fn set_timeouts(&self, r: Duration, w: Duration) {
        match self {
            IpcStream::Tcp(s) => {
                let _ = s.set_nodelay(true);
                let _ = s.set_read_timeout(Some(r));
                let _ = s.set_write_timeout(Some(w));
            }
            #[cfg(any(target_os = "linux", target_os = "android"))]
            IpcStream::Unix(s) => {
                let _ = s.set_read_timeout(Some(r));
                let _ = s.set_write_timeout(Some(w));
            }
        }
    }
}

impl Read for IpcStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            IpcStream::Tcp(s) => s.read(buf),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            IpcStream::Unix(s) => s.read(buf),
        }
    }
}

impl Write for IpcStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            IpcStream::Tcp(s) => s.write(buf),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            IpcStream::Unix(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            IpcStream::Tcp(s) => s.flush(),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            IpcStream::Unix(s) => s.flush(),
        }
    }
}

struct Conn {
    writer: IpcStream,
    reader: BufReader<IpcStream>,
}

pub struct IpcClient {
    token: String,
    conn: Mutex<Option<Conn>>,
    ver: Mutex<String>,
    transport: Mutex<String>,
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn try_connect_uds() -> Option<IpcStream> {
    #[cfg(target_os = "linux")]
    use std::os::linux::net::SocketAddrExt;
    #[cfg(target_os = "android")]
    use std::os::android::net::SocketAddrExt;

    let addr = UnixAddr::from_abstract_name(UDS_NAME).ok()?;
    let stream = UnixStream::connect_addr(&addr).ok()?;
    Some(IpcStream::Unix(stream))
}

impl IpcClient {
    pub fn new(token: String) -> Self {
        Self {
            token,
            conn: Mutex::new(None),
            ver: Mutex::new(String::new()),
            transport: Mutex::new(String::new()),
        }
    }

    pub fn set_token(&mut self, token: String) {
        self.token = token;
        self.close();
    }

    pub fn server_ver(&self) -> String {
        self.ver.lock().map(|v| v.clone()).unwrap_or_default()
    }

    #[allow(dead_code)]
    pub fn transport(&self) -> String {
        self.transport.lock().map(|v| v.clone()).unwrap_or_default()
    }

    pub fn close(&self) {
        if let Ok(mut g) = self.conn.lock() {
            *g = None;
        }
    }

    fn handshake(&self, stream: IpcStream, kind: &str) -> Option<Conn> {
        stream.set_timeouts(Duration::from_secs(12), Duration::from_secs(5));
        let mut writer = stream.try_clone().ok()?;
        let mut reader = BufReader::new(stream);
        let clean_tok: String = self.token.chars().filter(|c| *c != '\r' && *c != '\n').collect();
        if writeln!(writer, "AUTH {}", clean_tok).is_err() || writer.flush().is_err() {
            return None;
        }
        let mut resp = String::new();
        if reader.read_line(&mut resp).unwrap_or(0) == 0 {
            return None;
        }
        if resp.contains("\"ok\":true") {
            let v = extract_json_str(&resp, "ver").unwrap_or_default();
            if let Ok(mut gv) = self.ver.lock() {
                *gv = v;
            }
            if let Ok(mut gt) = self.transport.lock() {
                *gt = kind.to_string();
            }
            Some(Conn { writer, reader })
        } else {
            None
        }
    }

    fn connect_locked(&self, slot: &mut Option<Conn>) -> bool {
        *slot = None;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if let Some(uds) = try_connect_uds() {
            if let Some(c) = self.handshake(uds, "uds") {
                *slot = Some(c);
                return true;
            }
        }
        let Ok(addr) = ADDR.parse::<SocketAddr>() else {
            return false;
        };
        let Ok(stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) else {
            return false;
        };
        if let Some(c) = self.handshake(IpcStream::Tcp(stream), "tcp") {
            *slot = Some(c);
            true
        } else {
            false
        }
    }

    pub fn connect(&self) -> bool {
        let Ok(mut g) = self.conn.lock() else {
            return false;
        };
        self.connect_locked(&mut g)
    }

    pub fn call(&self, cmd: &str) -> Option<String> {
        let clean_cmd: String = cmd.chars().filter(|c| *c != '\r' && *c != '\n').collect();
        if clean_cmd.trim().is_empty() {
            return None;
        }
        let Ok(mut g) = self.conn.lock() else {
            return None;
        };
        for attempt in 0..2 {
            if g.is_none() && !self.connect_locked(&mut g) {
                return None;
            }
            let wrote = if let Some(c) = g.as_mut() {
                writeln!(c.writer, "{}", clean_cmd).is_ok() && c.writer.flush().is_ok()
            } else {
                false
            };
            if !wrote {
                *g = None;
                if attempt == 0 {
                    continue;
                }
                return None;
            }
            let mut line = String::new();
            let got = if let Some(c) = g.as_mut() {
                c.reader.read_line(&mut line).unwrap_or(0) > 0
            } else {
                false
            };
            if got {
                return Some(line.trim_end_matches(&['\r', '\n'][..]).to_string());
            }
            *g = None;
            // Never retry after a successful write to avoid duplicating mutating commands.
            return None;
        }
        None
    }
}

fn extract_json_str(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\":\"", key);
    let idx = json.find(&needle)?;
    let rest = &json[idx + needle.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ver_from_auth_reply() {
        let j = r#"{"ok":true,"ver":"1.4.0-rs"}"#;
        assert_eq!(extract_json_str(j, "ver").as_deref(), Some("1.4.0-rs"));
        assert_eq!(extract_json_str(j, "missing"), None);
    }

    #[test]
    fn call_rejects_newline_only_command() {
        let c = IpcClient::new("tok\nwith\r\nnewlines".into());
        assert_eq!(c.call("\r\n  \n"), None);
    }
}
