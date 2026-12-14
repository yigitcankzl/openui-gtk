//! What is left of a hosted demo's live-model allowance.
//!
//! The public demo (`packaging/demo-live/`) runs the Workbench next to a small gate that holds
//! the model key and enforces the limits (per visitor IP per hour, a global daily cap, a request
//! size cap). The gate answers `GET <OPENUI_QUOTA_URL>` with
//! `{"enabled":true,"hourLeft":4,"hourLimit":5,"dayLeft":180,"dayLimit":200,"resetMinutes":37}`.
//! The Workbench shows those numbers in the Live tab and, when nothing is left, offers the
//! recorded answers instead. Without `OPENUI_QUOTA_URL` none of this appears.
//!
//! Plain HTTP/1.1 only: the gate sits on the demo's internal network.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// The gate's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quota {
    pub enabled: bool,
    pub hour_left: u64,
    pub hour_limit: u64,
    pub day_left: u64,
    pub day_limit: u64,
    /// Minutes until the hourly allowance has room again (0 when there is room).
    pub reset_minutes: u64,
}

impl Quota {
    /// Whether one more live request is allowed.
    pub fn has_room(&self) -> bool {
        self.enabled && self.hour_left > 0 && self.day_left > 0
    }

    /// One line for the Live tab.
    pub fn text(&self) -> String {
        if !self.enabled {
            return "Live model: switched off on this demo. Recorded answers are in Recordings.".into();
        }
        if self.day_left == 0 {
            return format!(
                "Live model: today's {} answers for everyone are used up. Recorded answers are in Recordings.",
                self.day_limit
            );
        }
        if self.hour_left == 0 {
            return format!(
                "Live model: your {} answers this hour are used (more in {} min). Recorded answers are in Recordings.",
                self.hour_limit,
                self.reset_minutes.max(1)
            );
        }
        format!(
            "Live answers left: {} of {} this hour for you, {} of {} today for everyone.",
            self.hour_left, self.hour_limit, self.day_left, self.day_limit
        )
    }

    /// Parses the gate's JSON.
    pub fn from_json(text: &str) -> Result<Quota, String> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let n = |k: &str| v.get(k).and_then(serde_json::Value::as_u64).ok_or_else(|| format!("no `{k}`"));
        Ok(Quota {
            enabled: v.get("enabled").and_then(serde_json::Value::as_bool).unwrap_or(false),
            hour_left: n("hourLeft")?,
            hour_limit: n("hourLimit")?,
            day_left: n("dayLeft")?,
            day_limit: n("dayLimit")?,
            reset_minutes: n("resetMinutes").unwrap_or(0),
        })
    }
}

/// The quota URL from the environment (`OPENUI_QUOTA_URL`), if set.
pub fn url_from_env() -> Option<String> {
    std::env::var("OPENUI_QUOTA_URL").ok().filter(|u| u.starts_with("http://"))
}

/// `GET url` (plain `http://host[:port]/path`), body parsed as [`Quota`]. Blocking, 3 s limits.
pub fn fetch(url: &str) -> Result<Quota, String> {
    let rest = url.strip_prefix("http://").ok_or("only http:// URLs")?;
    let (hostport, path) = rest.split_once('/').map_or((rest, "/".to_string()), |(h, p)| (h, format!("/{p}")));
    let addr = if hostport.contains(':') { hostport.to_string() } else { format!("{hostport}:80") };
    let sock = addr.to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("no address")?;
    let mut s = TcpStream::connect_timeout(&sock, Duration::from_secs(3)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok();
    s.set_write_timeout(Some(Duration::from_secs(3))).ok();
    write!(s, "GET {path} HTTP/1.1\r\nHost: {hostport}\r\nAccept: application/json\r\nConnection: close\r\n\r\n")
        .map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.take(64 * 1024).read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let raw = String::from_utf8_lossy(&raw);
    let (head, body) = raw.split_once("\r\n\r\n").ok_or("bad response")?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return Err(head.lines().next().unwrap_or("").to_string());
    }
    Quota::from_json(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_words_the_quota() {
        let q = Quota::from_json(
            r#"{"enabled":true,"hourLeft":4,"hourLimit":5,"dayLeft":180,"dayLimit":200,"resetMinutes":0}"#,
        )
        .unwrap();
        assert!(q.has_room());
        assert_eq!(q.text(), "Live answers left: 4 of 5 this hour for you, 180 of 200 today for everyone.");
        let q = Quota { hour_left: 0, reset_minutes: 37, ..q };
        assert!(!q.has_room());
        assert!(q.text().contains("more in 37 min"));
        assert!(Quota::from_json("{}").is_err());
    }
}
