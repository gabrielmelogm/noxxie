//! Requests to the addresses people paste in messages.
//!
//! The API must never be used to reach what only it can reach (its own
//! network, the cloud's metadata service). So this client only speaks
//! HTTP(S) on ports 80 and 443, and only connects to public addresses. The
//! check is made by the resolver the connection itself uses, so a name can't
//! answer a public address to the check and a private one to the connection;
//! and every redirect passes through it again.

use reqwest::{
    dns::{Addrs, Name, Resolve, Resolving},
    header, Url,
};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
};

const MAX_REDIRECTS: usize = 3;
const USER_AGENT: &str = "Mozilla/5.0 (compatible; LinkPreview/1.0)";
/// The apps are mostly used in Portuguese.
const LANGUAGES: &str = "pt-BR,pt;q=0.9,en;q=0.8";

/// Why a site gave nothing; only for the log.
pub(super) type Failure = String;

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(matches!(a, 0 | 10 | 127)
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..32).contains(&b))
        || (a == 192 && b == 168)
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (18..20).contains(&b))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113))
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let [a, b, ..] = ip.segments();
    // Only global unicast, without what carries another address inside
    // (Teredo, 6to4) or is reserved. Mapped and NAT64 addresses are outside
    // 2000::/3, so they are refused too.
    (a & 0xe000) == 0x2000
        && !(a == 0x2001 && b < 0x0200)
        && !(a == 0x2001 && b == 0x0db8)
        && a != 0x2002
        && !(a == 0x3fff && b < 0x1000)
}

pub(super) fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

/// Resolves names to their public addresses only.
struct PublicOnly {
    /// See [`super::LinkPreviews::with_hosts`].
    hosts: Arc<HashMap<String, SocketAddr>>,
}

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_ascii_lowercase();
        let fixed = self.hosts.get(&host).copied();
        Box::pin(async move {
            if let Some(address) = fixed {
                return Ok(Box::new(std::iter::once(address)) as Addrs);
            }
            let public: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|address| is_public(address.ip()))
                .collect();
            if public.is_empty() {
                return Err("o endereço não é público".into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

/// Whether the API may ask for this address. Names are checked again when
/// they are resolved.
pub(super) fn allowed(url: &Url) -> bool {
    // An address written as a number never goes through the resolver.
    let public = match url.host_str() {
        Some(host) => host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse()
            .map_or(true, is_public),
        None => false,
    };
    public
        && matches!(url.scheme(), "http" | "https")
        && matches!(url.port_or_known_default(), Some(80 | 443))
        && url.username().is_empty()
        && url.password().is_none()
}

pub(super) struct Client {
    http: reqwest::Client,
    /// Empty outside the tests (see [`super::LinkPreviews::with_hosts`]).
    hosts: Arc<HashMap<String, SocketAddr>>,
}

/// An answer whose body was not read yet.
pub(super) struct Answer {
    /// Where the redirects ended.
    pub url: Url,
    /// `type/subtype`, lowercase; empty when the site doesn't say.
    pub kind: String,
    pub charset: Option<String>,
    response: reqwest::Response,
}

impl Client {
    pub fn new(hosts: HashMap<String, SocketAddr>) -> Self {
        let hosts = Arc::new(hosts);
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .referer(false)
            // A proxy would resolve the names itself.
            .no_proxy()
            .dns_resolver(Arc::new(PublicOnly {
                hosts: hosts.clone(),
            }))
            .timeout(super::DEADLINE)
            .build()
            .expect("HTTP client");
        Self { http, hosts }
    }

    /// The address asked: the same, except for the servers of the tests, which
    /// have no certificate.
    fn address(&self, url: &Url) -> Url {
        let mut url = url.clone();
        if url.host_str().is_some_and(|h| self.hosts.contains_key(h)) {
            let _ = url.set_scheme("http");
        }
        url
    }

    /// Asks for an address, following up to [`MAX_REDIRECTS`] redirects.
    pub async fn open(&self, url: &Url) -> Result<Answer, Failure> {
        let mut url = url.clone();
        for _ in 0..=MAX_REDIRECTS {
            if !allowed(&url) {
                return Err("endereço não permitido".into());
            }
            let response = self
                .http
                .get(self.address(&url))
                .header(
                    header::ACCEPT,
                    "text/html,application/json,image/*;q=0.9,*/*;q=0.5",
                )
                .header(header::ACCEPT_LANGUAGE, LANGUAGES)
                .send()
                .await
                .map_err(|error| format!("{:?}", error.without_url()))?;
            let status = response.status();
            if status.is_redirection() {
                url = response
                    .headers()
                    .get(header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|to| url.join(to).ok())
                    .ok_or("redirecionamento sem destino")?;
                continue;
            }
            if !status.is_success() {
                return Err(format!("status {status}"));
            }
            let content_type = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let mut parts = content_type.split(';').map(str::trim);
            return Ok(Answer {
                url,
                kind: parts.next().unwrap_or_default().to_owned(),
                charset: parts
                    .find_map(|part| part.strip_prefix("charset="))
                    .map(|charset| charset.trim_matches(['"', '\'']).to_owned()),
                response,
            });
        }
        Err("redirecionamentos demais".into())
    }
}

impl Answer {
    /// The first `limit` bytes of the body.
    pub async fn start(mut self, limit: usize) -> Result<Vec<u8>, Failure> {
        let mut bytes = Vec::new();
        while bytes.len() < limit {
            let Some(chunk) = self
                .response
                .chunk()
                .await
                .map_err(|error| format!("{:?}", error.without_url()))?
            else {
                break;
            };
            let left = limit - bytes.len();
            bytes.extend_from_slice(&chunk[..chunk.len().min(left)]);
        }
        Ok(bytes)
    }

    /// The whole body, refused when it is larger than `limit`.
    pub async fn whole(self, limit: usize) -> Result<Vec<u8>, Failure> {
        let declared = self.response.content_length().unwrap_or(0);
        if declared > limit as u64 {
            return Err("resposta grande demais".into());
        }
        let bytes = self.start(limit + 1).await?;
        if bytes.len() > limit {
            return Err("resposta grande demais".into());
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses() {
        for ip in [
            "8.8.8.8",
            "1.1.1.1",
            "172.32.0.1",
            "100.128.0.1",
            "2606:4700::1111",
        ] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "0.0.0.0",
            "10.0.0.1",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.192",
            "192.168.1.1",
            "198.18.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "64:ff9b::a9fe:a9fe",
            "2002:7f00:1::",
            "2001:0:4136:e378::1",
            "2001:db8::1",
            "fc00::1",
            "fd00:ec2::254",
            "fe80::1",
            "ff02::1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn only_plain_web_addresses() {
        let check = |url: &str| allowed(&Url::parse(url).unwrap());
        assert!(check("https://exemplo.com/a?b=c"));
        assert!(check("http://exemplo.com:80/"));
        assert!(check("http://exemplo.com:443/"));
        assert!(check("https://1.1.1.1/"));
        for url in [
            "http://exemplo.com:8080/",
            "https://exemplo.com:22/",
            "ftp://exemplo.com/",
            "file:///etc/passwd",
            "http://ana:senha@exemplo.com/",
            "http://ana@exemplo.com/",
            "http://127.0.0.1/",
            "http://169.254.169.254/latest/meta-data/",
            // Other ways to write 127.0.0.1.
            "http://2130706433/",
            "http://0x7f.1/",
            "http://0177.0.0.1/",
            "http://127.1/",
            "http://[::1]/",
            "http://[::ffff:10.0.0.1]/",
        ] {
            assert!(!check(url), "{url}");
        }
    }

    #[tokio::test]
    async fn names_with_private_addresses_do_not_resolve() {
        let resolver = PublicOnly {
            hosts: Arc::default(),
        };
        let error = resolver
            .resolve("localhost".parse().unwrap())
            .await
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "o endereço não é público");
    }

    #[tokio::test]
    async fn the_connection_uses_the_checked_resolver() {
        let client = Client::new(HashMap::new());
        let error = client
            .open(&Url::parse("http://localhost/").unwrap())
            .await
            .err()
            .unwrap();
        assert!(error.contains("o endereço não é público"), "{error}");
    }
}
