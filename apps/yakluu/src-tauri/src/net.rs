//! Fetching from the web (link previews, GIFs): one capped HTTPS getter that
//! never reaches this computer or its local network.

use std::future::Future;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use reqwest::Url;

/// How long one fetch may take, start to finish.
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(5);
/// Most redirects followed.
const MAX_REDIRECTS: usize = 5;

pub type FetchFuture<'a> = Pin<Box<dyn Future<Output = Result<Fetched, String>> + Send + 'a>>;

/// What a fetch brought back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    /// The address finally answered (after redirects).
    pub url: String,
    /// Lower-case, without parameters ("text/html").
    pub content_type: String,
    /// At most `max` bytes.
    pub body: Vec<u8>,
    /// False if the body went on past `max` and was cut.
    pub complete: bool,
}

pub trait Fetch: Send + Sync {
    /// GETs `url`, keeping at most `max` bytes of the body.
    fn get<'a>(&'a self, url: &'a str, max: usize) -> FetchFuture<'a>;
}

/// True for http(s) addresses outside this computer and its local network
/// (judged by the address as written; names aren't looked up).
pub fn allowed_url(url: &str) -> bool {
    let Ok(u) = Url::parse(url) else {
        return false;
    };
    if !matches!(u.scheme(), "http" | "https") {
        return false;
    }
    match u.host() {
        Some(url::Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            !d.is_empty() && d != "localhost" && !d.ends_with(".localhost")
        }
        Some(url::Host::Ipv4(ip)) => public_v4(ip),
        Some(url::Host::Ipv6(ip)) => public_v6(ip),
        None => false,
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || o[0] == 0
        || (o[0] == 100 && (64..128).contains(&o[1])))
}

fn public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return public_v4(v4);
    }
    let first = ip.segments()[0];
    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (first & 0xfe00) == 0xfc00
        || (first & 0xffc0) == 0xfe80)
}

/// The TLS setup shared with Web Push: the ring provider and the web's roots.
pub fn tls_config() -> Result<rustls::ClientConfig, String> {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    Ok(
        rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
}

/// The real getter.
pub struct HttpFetch {
    client: reqwest::Client,
    allow: fn(&str) -> bool,
}

impl HttpFetch {
    pub fn new() -> Result<HttpFetch, String> {
        HttpFetch::with_rule(allowed_url)
    }

    /// With another rule for which addresses (and redirects) may be fetched.
    pub fn with_rule(allow: fn(&str) -> bool) -> Result<HttpFetch, String> {
        let policy = reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error("too many redirects")
            } else if !allow(attempt.url().as_str()) {
                attempt.error("redirected somewhere not allowed")
            } else {
                attempt.follow()
            }
        });
        let client = reqwest::Client::builder()
            .use_preconfigured_tls(tls_config()?)
            .timeout(FETCH_TIMEOUT)
            .redirect(policy)
            .user_agent("Mozilla/5.0 (compatible; YaKluu link preview)")
            .build()
            .map_err(|e| e.to_string())?;
        Ok(HttpFetch { client, allow })
    }
}

impl Fetch for HttpFetch {
    fn get<'a>(&'a self, url: &'a str, max: usize) -> FetchFuture<'a> {
        Box::pin(async move {
            if !(self.allow)(url) {
                return Err("That address can't be opened.".into());
            }
            let mut res = self
                .client
                .get(url)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !res.status().is_success() {
                return Err(format!("status {}", res.status()));
            }
            let content_type = res
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let final_url = res.url().to_string();
            let mut body = Vec::new();
            let mut complete = true;
            while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
                let room = max - body.len();
                if chunk.len() > room {
                    body.extend_from_slice(&chunk[..room]);
                    complete = false;
                    break;
                }
                body.extend_from_slice(&chunk);
            }
            Ok(Fetched {
                url: final_url,
                content_type,
                body,
                complete,
            })
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;

    /// Answers from a table; records what was asked.
    #[derive(Default)]
    pub struct FakeFetch {
        pub pages: Mutex<HashMap<String, (String, Vec<u8>)>>,
        pub asked: Mutex<Vec<String>>,
    }

    impl FakeFetch {
        pub fn page(&self, url: &str, content_type: &str, body: impl Into<Vec<u8>>) {
            self.pages
                .lock()
                .unwrap()
                .insert(url.into(), (content_type.into(), body.into()));
        }
    }

    impl Fetch for FakeFetch {
        fn get<'a>(&'a self, url: &'a str, max: usize) -> FetchFuture<'a> {
            Box::pin(async move {
                self.asked.lock().unwrap().push(url.to_string());
                let (ct, body) = self
                    .pages
                    .lock()
                    .unwrap()
                    .get(url)
                    .cloned()
                    .ok_or("not found")?;
                let complete = body.len() <= max;
                Ok(Fetched {
                    url: url.into(),
                    content_type: ct,
                    body: body[..body.len().min(max)].to_vec(),
                    complete,
                })
            })
        }
    }

    #[test]
    fn allowed_url_refuses_private_and_localhost() {
        for ok in [
            "https://example.com/a?b=c",
            "http://93.184.216.34/",
            "https://[2606:4700::1111]/",
        ] {
            assert!(allowed_url(ok), "{ok}");
        }
        for bad in [
            "file:///etc/passwd",
            "ftp://example.com/",
            "javascript:alert(1)",
            "http://localhost:8080/",
            "http://LOCALHOST./",
            "http://ipc.localhost/",
            "http://127.0.0.1/",
            "http://2130706433/",
            "http://0x7f.1/",
            "http://10.0.0.5/",
            "http://192.168.1.1/",
            "http://172.16.0.1/",
            "http://169.254.169.254/latest/meta-data",
            "http://0.0.0.0/",
            "http://100.64.0.1/",
            "http://[::1]/",
            "http://[fd00::1]/",
            "http://[fe80::1]/",
            "http://[::ffff:127.0.0.1]/",
            "not a url",
        ] {
            assert!(!allowed_url(bad), "{bad}");
        }
    }

    /// A one-request-at-a-time HTTP server on 127.0.0.1 giving canned replies
    /// by path. Returns its base address and the paths it was asked for.
    fn serve(replies: Vec<(&'static str, Vec<u8>)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        let replies: HashMap<_, _> = replies.into_iter().collect();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
                log.lock().unwrap().push(path.clone());
                if let Some(r) = replies.get(path.as_str()) {
                    let _ = s.write_all(r);
                }
            }
        });
        (base, asked)
    }

    fn only_test_server(u: &str) -> bool {
        u.starts_with("http://127.0.0.1:") && u.contains("/start") || allowed_url(u)
    }

    #[tokio::test]
    async fn http_fetch_stops_at_cap() {
        let mut big = b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: 200000\r\n\r\n".to_vec();
        big.extend(std::iter::repeat_n(b'a', 200_000));
        let (base, _) = serve(vec![("/start", big)]);
        let f = HttpFetch::with_rule(only_test_server).unwrap();
        let got = f.get(&format!("{base}/start"), 1000).await.unwrap();
        assert_eq!(got.body.len(), 1000);
        assert!(!got.complete);
        assert_eq!(got.content_type, "text/html");
    }

    #[tokio::test]
    async fn http_fetch_refuses_redirect_to_loopback() {
        let (base, asked) = serve(vec![]);
        let port = base.rsplit(':').next().unwrap().to_string();
        let redirect = format!(
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/secret\r\nContent-Length: 0\r\n\r\n"
        );
        // A second server that redirects to the first one's secret page.
        let (start, _) = serve(vec![("/start", redirect.into_bytes())]);
        let f = HttpFetch::with_rule(only_test_server).unwrap();
        assert!(f.get(&format!("{start}/start"), 1000).await.is_err());
        assert!(asked.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn http_fetch_refuses_disallowed_address() {
        let ok = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi".to_vec();
        let (base, asked) = serve(vec![("/start", ok)]);
        let f = HttpFetch::new().unwrap();
        assert!(f.get(&format!("{base}/start"), 10).await.is_err());
        assert!(asked.lock().unwrap().is_empty());
    }
}
