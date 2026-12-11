//! A small blocking HTTP/1.1 client for one streamed POST (feature `live`): plain TCP for
//! `http://`, TLS through the system OpenSSL (`native-tls`) for `https://`. It supports what an
//! SSE reply needs: chunked transfer encoding, `Content-Length`, or a body that runs until the
//! connection closes. No redirects, proxies or keep-alive (each request uses its own
//! connection, so cancelling one never affects another).

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::time::Duration;

use super::{TransportError, TransportErrorKind};

/// A parsed `http(s)://host[:port]/path` URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Url {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Url {
    pub(crate) fn parse(url: &str) -> Result<Url, TransportError> {
        let bad = |m: &str| TransportError::new(TransportErrorKind::Config, format!("invalid base URL: {m}"));
        let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = url.strip_prefix("http://") {
            (false, r)
        } else {
            return Err(bad("it must start with http:// or https://"));
        };
        let (authority, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        if authority.is_empty() || authority.contains('@') {
            return Err(bad("missing host (credentials in the URL are not supported)"));
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.parse::<u16>().map_err(|_| bad("bad port"))?),
            _ => (authority.to_string(), if https { 443 } else { 80 }),
        };
        Ok(Url { https, host, port, path: path.to_string() })
    }

    /// `path` joined with `suffix` (one slash between them).
    pub(crate) fn join(&self, suffix: &str) -> Url {
        let mut u = self.clone();
        u.path = format!("{}/{}", self.path.trim_end_matches('/'), suffix.trim_start_matches('/'));
        u
    }

    fn host_header(&self) -> String {
        let default = if self.https { 443 } else { 80 };
        if self.port == default { self.host.clone() } else { format!("{}:{}", self.host, self.port) }
    }
}

trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

/// An open response: status, headers and a body reader. Dropping it closes the connection.
pub(crate) struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    body: Box<dyn Read + Send>,
}

impl Response {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

impl Read for Response {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.body.read(buf)
    }
}

/// Opens a connection. Returns the stream and a clone of the TCP socket, which another
/// thread may `shutdown` to break a blocked read at once (cancellation).
fn connect(
    url: &Url,
    connect_timeout: Duration,
    read_timeout: Duration,
) -> Result<(Box<dyn Stream>, TcpStream), TransportError> {
    let conn_err =
        |e: io::Error| TransportError::new(TransportErrorKind::Connect, format!("{}:{}: {e}", url.host, url.port));
    let addrs: Vec<_> = (url.host.as_str(), url.port).to_socket_addrs().map_err(conn_err)?.collect();
    let mut last = None;
    let mut tcp = None;
    for a in addrs {
        match TcpStream::connect_timeout(&a, connect_timeout) {
            Ok(s) => {
                tcp = Some(s);
                break;
            }
            Err(e) => last = Some(e),
        }
    }
    let tcp = tcp.ok_or_else(|| conn_err(last.unwrap_or_else(|| io::Error::other("no address"))))?;
    tcp.set_read_timeout(Some(read_timeout)).map_err(conn_err)?;
    tcp.set_write_timeout(Some(connect_timeout)).map_err(conn_err)?;
    let _ = tcp.set_nodelay(true);
    let handle = tcp.try_clone().map_err(conn_err)?;
    if url.https {
        let connector = native_tls::TlsConnector::new()
            .map_err(|e| TransportError::new(TransportErrorKind::Connect, format!("TLS setup: {e}")))?;
        let tls = connector.connect(&url.host, tcp).map_err(|e| {
            TransportError::new(TransportErrorKind::Connect, format!("TLS handshake with {}: {e}", url.host))
        })?;
        Ok((Box::new(tls), handle))
    } else {
        Ok((Box::new(tcp), handle))
    }
}

/// Sends a POST with a JSON body and returns the response once its headers arrived.
/// `headers` are extra request headers (the caller adds `Authorization`).
pub(crate) fn post(
    url: &Url,
    headers: &[(&str, String)],
    body: &[u8],
    connect_timeout: Duration,
    read_timeout: Duration,
    on_socket: impl FnOnce(TcpStream),
) -> Result<Response, TransportError> {
    let (mut stream, handle) = connect(url, connect_timeout, read_timeout)?;
    on_socket(handle);
    let mut head = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: openui-gtk/{}\r\nContent-Type: application/json\r\nAccept: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n",
        url.path,
        url.host_header(),
        env!("CARGO_PKG_VERSION"),
        body.len()
    );
    for (k, v) in headers {
        head.push_str(k);
        head.push_str(": ");
        head.push_str(v);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    let write_err =
        |e: io::Error| TransportError::new(TransportErrorKind::Connect, format!("sending the request: {e}"));
    stream.write_all(head.as_bytes()).map_err(write_err)?;
    stream.write_all(body).map_err(write_err)?;
    stream.flush().map_err(write_err)?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    read_line(&mut reader, &mut status_line)?;
    let mut parts = status_line.split_whitespace();
    let version = parts.next().unwrap_or("");
    let status = parts.next().and_then(|s| s.parse::<u16>().ok());
    let Some(status) = status.filter(|_| version.starts_with("HTTP/1.")) else {
        return Err(TransportError::new(TransportErrorKind::Protocol, "the server did not answer with HTTP/1.x"));
    };
    let mut headers = Vec::new();
    let mut total = 0;
    loop {
        let mut line = String::new();
        read_line(&mut reader, &mut line)?;
        total += line.len();
        if total > 64 * 1024 {
            return Err(TransportError::new(TransportErrorKind::Protocol, "response headers too large"));
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let find = |n: &str| headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.clone());
    let body: Box<dyn Read + Send> =
        if find("transfer-encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked")) {
            Box::new(Chunked { inner: reader, left: 0, done: false })
        } else if let Some(n) = find("content-length").and_then(|v| v.parse::<u64>().ok()) {
            Box::new(reader.take(n))
        } else {
            Box::new(reader)
        };
    Ok(Response { status, headers, body })
}

fn read_line(r: &mut impl BufRead, out: &mut String) -> Result<(), TransportError> {
    match r.read_line(out) {
        Ok(0) => {
            Err(TransportError::new(TransportErrorKind::Disconnected, "the connection closed before the response"))
        }
        Ok(_) => Ok(()),
        Err(e) => Err(io_error(e)),
    }
}

/// Maps a read error to a transport error (timeouts are their own kind).
pub(crate) fn io_error(e: io::Error) -> TransportError {
    match e.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => {
            TransportError::new(TransportErrorKind::Timeout, "no data from the server within the idle timeout")
        }
        _ => TransportError::new(TransportErrorKind::Disconnected, format!("reading the response: {e}")),
    }
}

/// `Transfer-Encoding: chunked` body decoder.
struct Chunked<R> {
    inner: R,
    left: u64,
    done: bool,
}

impl<R: BufRead> Read for Chunked<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done || buf.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            let mut line = String::new();
            if self.inner.read_line(&mut line)? == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "chunked body ended early"));
            }
            let size = line.trim().split(';').next().unwrap_or("").trim();
            let size = u64::from_str_radix(size, 16)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad chunk size"))?;
            if size == 0 {
                // Trailers up to the blank line.
                loop {
                    let mut t = String::new();
                    if self.inner.read_line(&mut t)? == 0 || t.trim().is_empty() {
                        break;
                    }
                }
                self.done = true;
                return Ok(0);
            }
            self.left = size;
        }
        let want = buf.len().min(self.left as usize);
        let n = self.inner.read(&mut buf[..want])?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "chunked body ended inside a chunk"));
        }
        self.left -= n as u64;
        if self.left == 0 {
            let mut crlf = String::new();
            self.inner.read_line(&mut crlf)?;
        }
        Ok(n)
    }
}

/// Breaks any blocked read on `socket` (used by cancellation).
pub(crate) fn shutdown(socket: &TcpStream) {
    let _ = socket.shutdown(Shutdown::Both);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_parsing() {
        let u = Url::parse("https://api.example.com/v1").unwrap();
        assert_eq!((u.https, u.host.as_str(), u.port, u.path.as_str()), (true, "api.example.com", 443, "/v1"));
        assert_eq!(u.join("chat/completions").path, "/v1/chat/completions");
        let u = Url::parse("http://127.0.0.1:8080").unwrap();
        assert_eq!((u.port, u.path.as_str()), (8080, "/"));
        assert_eq!(u.join("/chat/completions").path, "/chat/completions");
        assert!(Url::parse("ftp://x").is_err());
        assert!(Url::parse("https://user:pw@x/").is_err());
    }

    #[test]
    fn chunked_decoding() {
        let body = b"4\r\nWiki\r\n6;ext=1\r\npedia \r\n0\r\nX-T: 1\r\n\r\n";
        let mut c = Chunked { inner: BufReader::new(&body[..]), left: 0, done: false };
        let mut out = String::new();
        c.read_to_string(&mut out).unwrap();
        assert_eq!(out, "Wikipedia ");
        let mut c = Chunked { inner: BufReader::new(&b"4\r\nWi"[..]), left: 0, done: false };
        assert!(c.read_to_string(&mut String::new()).is_err());
    }
}
