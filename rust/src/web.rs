//! Fetches addresses that came from outside the app: an addon, or something an addon named.
//! Only https to public hosts, checked again at every redirect, so an addon can't make the app
//! reach into the person's own network; and only so many bytes.

use std::io::Read;
use std::sync::Arc;
use std::time::Duration;
use url::{Host, Url};

const MAX_REDIRECTS: usize = 5;

#[derive(Clone, Copy)]
pub struct Limits {
    pub timeout: Duration,
    pub max_bytes: usize,
    /// For an addon the person runs on their own PC or network: such addresses, and plain http there.
    pub allow_private: bool,
}

/// What a server sent back.
pub struct Answer {
    pub status: u16,
    pub location: Option<String>,
    pub body: Box<dyn Read>,
}

/// Asks one address, without following redirects. Tests have their own.
pub type Fetch = Arc<dyn Fn(&Url, Duration) -> Result<Answer, String> + Send + Sync>;

/// The real one.
pub fn fetcher() -> Fetch {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent("BackRow")
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into();
    Arc::new(move |url, timeout| {
        let answer = agent
            .get(url.as_str())
            .config()
            .timeout_global(Some(timeout))
            .build()
            .call()
            .map_err(|e| match e {
                ureq::Error::Timeout(_) => "It took too long to answer".to_string(),
                _ => UNREACHABLE.to_string(),
            })?;
        let location = answer
            .headers()
            .get("location")
            .and_then(|l| l.to_str().ok())
            .map(str::to_string);
        Ok(Answer {
            status: answer.status().as_u16(),
            location,
            body: Box::new(answer.into_body().into_reader()),
        })
    })
}

pub const UNREACHABLE: &str =
    "Couldn't reach it. Check your internet, and the link if you just added it.";

pub fn fetch(address: &str, limits: Limits, fetch: &Fetch) -> Result<Vec<u8>, String> {
    let mut url = check(address, limits.allow_private)?;
    for _ in 0..=MAX_REDIRECTS {
        let answer = fetch(&url, limits.timeout)?;
        if let (300..400, Some(to)) = (answer.status, &answer.location) {
            let next = url
                .join(to)
                .map_err(|_| "It sent BackRow to an address that isn't one".to_string())?;
            url = check(next.as_str(), limits.allow_private)?;
            continue;
        }
        if !(200..300).contains(&answer.status) {
            return Err(format!("It answered with an error ({})", answer.status));
        }
        let mut bytes = Vec::new();
        answer
            .body
            .take(limits.max_bytes as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::TimedOut => "It took too long to answer".to_string(),
                _ => UNREACHABLE.to_string(),
            })?;
        if bytes.len() > limits.max_bytes {
            return Err("Its answer is too big".into());
        }
        return Ok(bytes);
    }
    Err("Too many redirects".into())
}

pub fn check(address: &str, allow_private: bool) -> Result<Url, String> {
    let url = Url::parse(address).map_err(|_| "That isn't a web address".to_string())?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("That address has a sign-in in it".into());
    }
    let private = is_private(&url);
    if private && !allow_private {
        return Err("That address is on a private network".into());
    }
    if url.scheme() != "https" && !(url.scheme() == "http" && private) {
        return Err("The address has to start with https://".into());
    }
    Ok(url)
}

/// This PC, or an address only reachable on a home or office network.
pub fn is_private(url: &Url) -> bool {
    match url.host() {
        // `Url` turns every way of writing an IPv4 address into the plain one.
        Some(Host::Ipv4(ip)) => {
            let [a, b, ..] = ip.octets();
            matches!(a, 0 | 10 | 127 | 224..)
                || (a == 100 && (64..128).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..32).contains(&b))
                || (a == 192 && b == 168)
        }
        // No public site is an IPv6 literal.
        Some(Host::Ipv6(_)) | None => true,
        Some(Host::Domain(name)) => {
            let name = name.to_lowercase();
            let name = name.trim_end_matches('.');
            name.ends_with(".localhost") || name.ends_with(".local") || !name.contains('.')
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        timeout: Duration::from_secs(1),
        max_bytes: 100,
        allow_private: false,
    };

    pub fn answer(status: u16, location: Option<&str>, body: impl Into<Vec<u8>>) -> Answer {
        Answer {
            status,
            location: location.map(str::to_string),
            body: Box::new(std::io::Cursor::new(body.into())),
        }
    }

    fn try_with(
        address: &str,
        web: impl Fn(&str) -> Answer + Send + Sync + 'static,
    ) -> Result<Vec<u8>, String> {
        fetch(
            address,
            LIMITS,
            &(Arc::new(move |url: &Url, _| Ok(web(url.as_str()))) as Fetch),
        )
    }

    #[test]
    fn takes_only_https_to_public_hosts() {
        assert_eq!(
            check("https://addon.test/a", false).unwrap().as_str(),
            "https://addon.test/a"
        );
        for bad in [
            "http://addon.test/",
            "file:///C:/secret.txt",
            "https://localhost/",
            "https://192.168.1.1/",
            "https://2130706433/",
            "https://[::1]/",
            "https://user:pass@addon.test/",
            "nonsense",
        ] {
            assert!(check(bad, false).is_err(), "{bad}");
        }
        assert!(check("http://192.168.1.5:7000/", true).is_ok());
        assert!(check("http://addon.test/", true).is_err());
    }

    #[test]
    fn knows_private_addresses_from_public_ones() {
        let private = |host: &str| is_private(&Url::parse(&format!("http://{host}/")).unwrap());
        for host in [
            "10.1.2.3",
            "172.16.0.1",
            "172.31.9.9",
            "169.254.1.1",
            "100.64.0.1",
            "router",
            "nas.local",
            "a.localhost",
            "localhost.",
        ] {
            assert!(private(host), "{host}");
        }
        for host in ["172.32.0.1", "8.8.8.8", "100.128.0.1", "example.com"] {
            assert!(!private(host), "{host}");
        }
    }

    #[test]
    fn follows_redirects_checking_each_address() {
        let found = try_with("https://a.test/x", |url| match url {
            "https://a.test/x" => answer(302, Some("https://b.test/y"), ""),
            "https://b.test/y" => answer(200, None, "hello"),
            other => panic!("{other}"),
        });
        assert_eq!(found.unwrap(), b"hello");
        let home = try_with("https://a.test/", |_| {
            answer(302, Some("http://192.168.1.1/admin"), "")
        });
        assert!(home.unwrap_err().contains("private"));
    }

    #[test]
    fn gives_up_on_loops_errors_and_big_answers() {
        let problem = |web: fn(&str) -> Answer| try_with("https://a.test/", web).unwrap_err();
        assert!(problem(|_| answer(302, Some("/again"), "")).contains("redirects"));
        assert!(problem(|_| answer(500, None, "no")).contains("500"));
        assert!(problem(|_| answer(200, None, "x".repeat(101))).contains("too big"));
    }
}
