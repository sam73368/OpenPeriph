//! Petit client HTTP et HTTPS, commun aux lumières connectées et aux mises à jour.

use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_millis(1500);
/// Un serveur sur Internet répond moins vite qu'une lampe de la maison.
const TIMEOUT_WEB: Duration = Duration::from_secs(15);

type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[allow(deprecated)] // le pont Hue ne connaît pas les algorithmes post-quantiques
pub fn crypto() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

/// Connexion gardée ouverte.
pub struct Http {
    host: String,
    conn: BufReader<Box<dyn Stream>>,
}

pub struct Reply {
    pub status: u16,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

fn tcp(host: &str, to: SocketAddr, wait: Duration) -> Res<TcpStream> {
    let t = TcpStream::connect_timeout(&to, wait).map_err(|_| format!("{host} ne répond pas"))?;
    t.set_read_timeout(Some(wait)).map_err(err)?;
    t.set_write_timeout(Some(wait)).map_err(err)?;
    let _ = t.set_nodelay(true);
    Ok(t)
}

/// Autorités de certification reconnues par les navigateurs.
pub fn public_roots() -> rustls::RootCertStore {
    webpki_roots::TLS_SERVER_ROOTS.iter().cloned().collect()
}

impl Http {
    pub fn plain(host: &str, to: SocketAddr) -> Res<Self> {
        Ok(Self { host: host.into(), conn: BufReader::new(Box::new(tcp(host, to, TIMEOUT)?)) })
    }

    pub fn tls(host: &str, to: SocketAddr, cfg: rustls::ClientConfig) -> Res<Self> {
        let wait = if to.ip().is_loopback() || matches!(to.ip(), std::net::IpAddr::V4(a) if a.is_private()) { TIMEOUT } else { TIMEOUT_WEB };
        let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(err)?;
        let mut c = rustls::ClientConnection::new(Arc::new(cfg), name).map_err(err)?;
        let mut t = tcp(host, to, wait)?;
        while c.is_handshaking() {
            c.complete_io(&mut t).map_err(err)?;
        }
        Ok(Self { host: host.into(), conn: BufReader::new(Box::new(rustls::StreamOwned::new(c, t))) })
    }

    /// Serveur public : son certificat doit être valide pour ce nom.
    pub fn web(host: &str, port: u16, roots: rustls::RootCertStore) -> Res<Self> {
        let cfg = rustls::ClientConfig::builder_with_provider(crypto()).with_safe_default_protocol_versions().map_err(err)?.with_root_certificates(roots).with_no_client_auth();
        let mut last = "pas de connexion Internet".to_string();
        // IPv4 d'abord : une adresse IPv6 annoncée mais coupée ferait attendre pour rien.
        let mut all: Vec<SocketAddr> = (host, port).to_socket_addrs().map_err(|_| last.clone())?.collect();
        all.sort_by_key(|a| a.is_ipv6());
        for a in all.into_iter().take(3) {
            match Self::tls(host, a, cfg.clone()) {
                Ok(h) => return Ok(h),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Envoie une requête et lit la réponse entière. `progress` reçoit (lu, total).
    pub fn request(&mut self, method: &str, path: &str, accept: &str, body: Option<&Value>, max: usize, progress: &dyn Fn(usize, usize)) -> Res<Reply> {
        let b = body.map(|b| b.to_string()).unwrap_or_default();
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nUser-Agent: OpenPeriph/{}\r\nAccept: {accept}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{b}",
            self.host,
            env!("CARGO_PKG_VERSION"),
            b.len()
        );
        let s = self.conn.get_mut();
        s.write_all(req.as_bytes()).and_then(|_| s.flush()).map_err(err)?;
        let next = |c: &mut BufReader<Box<dyn Stream>>| -> Res<String> {
            let mut line = String::new();
            // Une ligne d'en-tête ne dépasse jamais cette taille.
            c.by_ref().take(16384).read_line(&mut line).map_err(err)?;
            Ok(line.trim_end().to_string())
        };
        let first = next(&mut self.conn)?;
        let status = first.split(' ').nth(1).and_then(|c| c.parse::<u16>().ok()).ok_or("réponse illisible")?;
        let (mut len, mut chunked, mut location) = (None, false, None);
        for n in 0.. {
            let h = next(&mut self.conn)?;
            if h.is_empty() {
                break;
            }
            if n > 200 {
                return Err("réponse illisible".into());
            }
            let Some((name, v)) = h.split_once(':') else { continue };
            match name.to_lowercase().as_str() {
                "content-length" => len = v.trim().parse::<usize>().ok(),
                "transfer-encoding" => chunked = v.to_lowercase().contains("chunked"),
                "location" => location = Some(v.trim().to_string()),
                _ => {}
            }
        }
        let too_long = || "réponse trop longue".to_string();
        let mut data = vec![];
        if chunked {
            loop {
                let n = usize::from_str_radix(next(&mut self.conn)?.split(';').next().unwrap_or("").trim(), 16).map_err(err)?;
                if n > max || data.len() + n > max {
                    return Err(too_long());
                }
                let at = data.len();
                data.resize(at + n, 0);
                self.conn.read_exact(&mut data[at..]).map_err(err)?;
                next(&mut self.conn)?;
                progress(data.len(), 0);
                if n == 0 {
                    break;
                }
            }
        } else if let Some(n) = len {
            if n > max {
                return Err(too_long());
            }
            while data.len() < n {
                let at = data.len();
                data.resize((at + 65536).min(n), 0);
                self.conn.read_exact(&mut data[at..]).map_err(err)?;
                progress(data.len(), n);
            }
        } else {
            self.conn.by_ref().take(max as u64).read_to_end(&mut data).map_err(err)?;
        }
        Ok(Reply { status, location, body: data })
    }

    pub fn call(&mut self, method: &str, path: &str, body: Option<&Value>) -> Res<Value> {
        let r = self.request(method, path, "application/json", body, 4 << 20, &|_, _| {})?;
        if !(200..300).contains(&r.status) {
            return Err(format!("réponse inattendue ({})", r.status));
        }
        serde_json::from_slice(&r.body).map_err(|_| "réponse illisible".into())
    }
}
