//! Finds a newer version in the public releases and downloads it, for the PC app and the phone's. A
//! small list beside each release, `latest.yml` or `android.yml`, says what the newest version is.

use crate::web::{self, Ask, Fetch, Limits};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use url::Url;

/// An installer far bigger than this isn't one.
const MOST_BYTES: u64 = 500 * 1024 * 1024;

pub struct Releases {
    /// Where the list is. The installer's address in it starts from there.
    pub list: String,
    pub allow_private: bool,
    /// Where installers go. Nothing else is kept in it.
    pub folder: PathBuf,
    pub fetch: Fetch,
}

/// What the list says of the newest version.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub file: String,
    pub sha512: String,
    pub size: u64,
}

impl Releases {
    /// The newest version, if it's newer than `current`.
    pub fn newer_than(&self, current: &str) -> Result<Option<Release>, String> {
        let limits = Limits {
            timeout: Duration::from_secs(20),
            max_bytes: 100_000,
            allow_private: self.allow_private,
        };
        let list = web::fetch(&self.list, limits, &self.fetch)?;
        let release = String::from_utf8(list).ok().and_then(|l| Release::read(&l));
        let release = release.ok_or("The list of releases couldn't be read")?;
        if numbers(&release.version) <= numbers(current) {
            // The installer this version came from isn't needed anymore.
            std::fs::remove_dir_all(&self.folder).ok();
            return Ok(None);
        }
        Ok(Some(release))
    }

    /// Where a release's installer is, once it's downloaded and checked. `tell` hears how much of
    /// it is here, in percent, unless all of it was already.
    pub fn get(&self, release: &Release, tell: &mut dyn FnMut(u8)) -> Result<PathBuf, String> {
        let list = Url::parse(&self.list).map_err(|e| e.to_string())?;
        let address = list.join(&release.file).map_err(|e| e.to_string())?;
        let kind = Path::new(address.path()).extension();
        let kind = kind.and_then(|kind| kind.to_str()).unwrap_or_default();
        let name = format!("BackRow-{}.{kind}", release.version);
        let installer = self.folder.join(name);
        if !is_whole(&installer, &release.sha512) {
            self.download(address.as_str(), release, &installer, tell)?;
        }
        Ok(installer)
    }

    fn download(
        &self,
        address: &str,
        release: &Release,
        installer: &Path,
        tell: &mut dyn FnMut(u8),
    ) -> Result<(), String> {
        let say = |e: std::io::Error| format!("Couldn't save the update: {e}");
        std::fs::create_dir_all(&self.folder).map_err(say)?;
        let part = installer.with_extension("part");
        let mut file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&part)
            .map_err(say)?;
        let mut here = file.metadata().map_err(say)?.len();
        if here >= release.size {
            here = 0;
        }
        let ask = Ask {
            timeout: Duration::from_secs(30),
            range: Some((here, release.size - 1)),
        };
        let answer = web::request(address, ask, self.allow_private, &self.fetch)?;
        match answer.status {
            206 => {}
            // It sends the whole file, whatever was asked for.
            200 => here = 0,
            status => return Err(format!("It answered with an error ({status})")),
        }
        file.set_len(here).map_err(say)?;
        file.seek(SeekFrom::Start(here)).map_err(say)?;
        let mut body = answer.body.take(release.size - here);
        let mut buffer = vec![0; 64 * 1024];
        let mut told = None;
        loop {
            let percent = (here * 100 / release.size) as u8;
            if told != Some(percent) {
                told = Some(percent);
                tell(percent);
            }
            let read = body
                .read(&mut buffer)
                .map_err(|_| web::UNREACHABLE.to_string())?;
            if read == 0 {
                break;
            }
            file.write_all(&buffer[..read]).map_err(say)?;
            here += read as u64;
        }
        file.sync_all().map_err(say)?;
        drop(file);
        if here < release.size {
            // The rest comes the next time.
            return Err(web::UNREACHABLE.into());
        }
        if !is_whole(&part, &release.sha512) {
            std::fs::remove_file(&part).ok();
            return Err("The update didn't arrive as it was sent".into());
        }
        std::fs::rename(&part, installer).map_err(say)
    }
}

/// Whether a file is there and is the very one that was released.
pub fn is_whole(file: &Path, sha512: &str) -> bool {
    let Ok(mut file) = File::open(file) else {
        return false;
    };
    let mut hash = Sha512::new();
    std::io::copy(&mut file, &mut hash).is_ok() && BASE64_STANDARD.encode(hash.finalize()) == sha512
}

impl Release {
    /// Reads the few lines that matter of a list as electron-builder writes it.
    fn read(list: &str) -> Option<Release> {
        // The ones at the top level stand for the installer. Its size is only in the list of files.
        let value = |name: &str| {
            let line = list.lines().find_map(|line| line.strip_prefix(name))?;
            Some(line.trim().trim_matches(['\'', '"']).to_string())
        };
        let size = list.lines().find_map(|l| l.trim().strip_prefix("size:"))?;
        let release = Release {
            version: value("version:")?,
            file: value("path:")?,
            sha512: value("sha512:")?,
            size: size.trim().parse().ok()?,
        };
        let is_sound = numbers(&release.version).is_some()
            && !release.file.is_empty()
            && !release.sha512.is_empty()
            && (1..=MOST_BYTES).contains(&release.size);
        is_sound.then_some(release)
    }
}

/// "0.3.0" as numbers to compare. None for anything else, such as a version still being tried.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = version.split('.').map(|part| part.parse().ok()).collect();
    parts?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::{Answer, tests::answer};
    use std::sync::Arc;

    const INSTALLER: &[u8] = b"an installer of some length";

    fn list(version: &str) -> String {
        let sha512 = BASE64_STANDARD.encode(Sha512::digest(INSTALLER));
        format!(
            "version: {version}\nfiles:\n  - url: BackRow-Setup.exe\n    sha512: {sha512}\n    \
             size: {}\npath: BackRow-Setup.exe\nsha512: {sha512}\nreleaseDate: '2026-12-23'\n",
            INSTALLER.len()
        )
    }

    /// Releases of one version, whose installer is sent as `send` says.
    fn releases(
        folder: &Path,
        version: &'static str,
        send: impl Fn((u64, u64)) -> Answer + Send + Sync + 'static,
    ) -> Releases {
        Releases {
            list: "https://releases.test/latest/latest.yml".into(),
            allow_private: false,
            folder: folder.into(),
            fetch: Arc::new(move |url, ask| {
                Ok(match (url.path(), ask.range) {
                    ("/latest/latest.yml", None) => answer(200, None, list(version)),
                    ("/latest/BackRow-Setup.exe", Some(range)) => send(range),
                    _ => answer(404, None, ""),
                })
            }),
        }
    }

    fn part((first, last): (u64, u64)) -> Answer {
        answer(206, None, &INSTALLER[first as usize..=last as usize])
    }

    /// Finds a version newer than `current` and downloads it.
    fn update(from: &Releases, current: &str) -> Result<PathBuf, String> {
        let release = from.newer_than(current)?.expect("a newer version");
        from.get(&release, &mut |_| {})
    }

    #[test]
    fn gets_a_newer_version_ready() {
        let folder = tempfile::tempdir().unwrap();
        let from = releases(folder.path(), "0.10.0", part);
        let release = from.newer_than("0.9.3").unwrap().unwrap();
        assert_eq!(release.version, "0.10.0");
        let mut told = Vec::new();
        let installer = from.get(&release, &mut |percent| told.push(percent));
        let installer = installer.unwrap();
        assert_eq!((told.first(), told.last()), (Some(&0), Some(&100)));
        assert_eq!(installer.file_name().unwrap(), "BackRow-0.10.0.exe");
        assert_eq!(std::fs::read(&installer).unwrap(), INSTALLER);
        assert!(is_whole(&installer, &release.sha512));

        // It isn't downloaded twice, and goes once it's installed.
        let from = releases(folder.path(), "0.10.0", |_| panic!("downloaded again"));
        assert_eq!(update(&from, "0.9.3"), Ok(installer.clone()));
        assert_eq!(from.newer_than("0.10.0"), Ok(None));
        assert!(!installer.exists());
    }

    #[test]
    fn carries_on_with_half_a_download() {
        let folder = tempfile::tempdir().unwrap();
        let stops = |(first, _)| part((first, first + 9));
        let from = releases(folder.path(), "0.4.0", stops);
        assert!(update(&from, "0.3.0").is_err());
        let from = releases(folder.path(), "0.4.0", |range| {
            assert_eq!(range.0, 10);
            part(range)
        });
        assert!(update(&from, "0.3.0").is_ok());
        // And starts over with a server that only sends it whole.
        let whole = tempfile::tempdir().unwrap();
        std::fs::write(whole.path().join("BackRow-0.4.0.part"), "an inst").unwrap();
        let from = releases(whole.path(), "0.4.0", |_| answer(200, None, INSTALLER));
        assert!(update(&from, "0.3.0").is_ok());
    }

    #[test]
    fn refuses_what_was_not_released() {
        let folder = tempfile::tempdir().unwrap();
        let other = |_| answer(200, None, INSTALLER.to_ascii_uppercase());
        let from = releases(folder.path(), "0.4.0", other);
        assert!(update(&from, "0.3.0").is_err());
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    /// The phone's list is in one place, and each version's app in a release of its own.
    #[test]
    fn finds_an_app_in_another_release() {
        let folder = tempfile::tempdir().unwrap();
        let from = Releases {
            list: "https://releases.test/download/android/android.yml".into(),
            allow_private: false,
            folder: folder.path().into(),
            fetch: Arc::new(|url, _| {
                Ok(match url.path() {
                    "/download/android/android.yml" => {
                        let list = list("0.2.0");
                        let at = "../android-v0.2.0/BackRow.apk";
                        answer(200, None, list.replace("BackRow-Setup.exe", at))
                    }
                    "/download/android-v0.2.0/BackRow.apk" => answer(200, None, INSTALLER),
                    _ => answer(404, None, ""),
                })
            }),
        };
        let app = update(&from, "0.1.9").unwrap();
        assert_eq!(app.file_name().unwrap(), "BackRow-0.2.0.apk");
    }

    #[test]
    fn reads_only_whole_releases() {
        assert_eq!(Release::read(&list("0.4.0")).unwrap().size, 27);
        assert_eq!(Release::read(&list("0.4.0-beta")), None);
        assert_eq!(Release::read("version: 0.4.0"), None);
        assert!(numbers("0.10.0") > numbers("0.9.12"));
        assert!(numbers(env!("CARGO_PKG_VERSION")).is_some());
    }
}
