//! Where the room server lives. The address is read from a file in the public repository at every
//! start, so the server can move without a new version of the app.

use crate::addons::write_whole;
use crate::web::{self, Fetch, Limits};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{LazyLock, RwLock};
use std::time::Duration;
use url::Url;

const BUILT_IN: &str = "https://backrow.abadyapps.workers.dev";
const ADDRESS_FILE: &str = "https://raw.githubusercontent.com/omarabady1/backrow/main/server.json";
const KEPT_IN: &str = "server.json";

static ADDRESS: RwLock<Option<String>> = RwLock::new(None);

#[derive(Serialize, Deserialize)]
struct Config {
    #[serde(rename = "serverOrigin")]
    origin: String,
}

/// Another server named in BACKROW_SERVER, for testing.
static OTHER: LazyLock<Option<String>> = LazyLock::new(|| {
    let named = std::env::var("BACKROW_SERVER").ok();
    named.map(|s| s.trim_end_matches('/').to_string())
});

/// The room server's address as it's known now.
pub fn address() -> String {
    if let Some(other) = &*OTHER {
        return other.clone();
    }
    let known = ADDRESS.read().unwrap_or_else(|e| e.into_inner());
    known.clone().unwrap_or_else(|| BUILT_IN.into())
}

fn set(address: String) {
    *ADDRESS.write().unwrap_or_else(|e| e.into_inner()) = Some(address);
}

/// Goes by the address of last time, and finds out whether it changed.
pub fn look_up(data: &Path, fetch: Fetch) {
    if OTHER.is_some() {
        return;
    }
    let file = data.join(KEPT_IN);
    let kept = std::fs::read(&file).ok().and_then(|json| parse(&json));
    if let Some(kept) = kept {
        set(kept);
    }
    std::thread::spawn(move || {
        let limits = Limits {
            max_bytes: 10_000,
            timeout: Duration::from_secs(10),
            allow_private: false,
        };
        match web::fetch(ADDRESS_FILE, limits, &fetch).map(|json| parse(&json)) {
            Ok(Some(address)) => {
                let json = serde_json::to_vec(&Config {
                    origin: address.clone(),
                });
                write_whole(&file, &json.unwrap_or_default()).ok();
                set(address);
            }
            Ok(None) => eprintln!("The server address file didn't hold an https address"),
            Err(e) => eprintln!("Couldn't read the server address: {e}"),
        }
    });
}

/// The address in the file, if it's an https one and nothing more than that.
fn parse(json: &[u8]) -> Option<String> {
    let config: Config = serde_json::from_slice(json).ok()?;
    let url = Url::parse(&config.origin).ok()?;
    let is_plain = url.scheme() == "https" && url.origin().ascii_serialization() == config.origin;
    is_plain.then_some(config.origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_a_plain_https_address() {
        let parse = |origin: &str| parse(format!(r#"{{"serverOrigin":"{origin}"}}"#).as_bytes());
        assert_eq!(parse("https://a.test").as_deref(), Some("https://a.test"));
        assert_eq!(parse("http://a.test"), None);
        assert_eq!(parse("https://a.test/path"), None);
        assert_eq!(parse("https://u:p@a.test"), None);
        assert_eq!(super::parse(b"{}"), None);
    }
}
