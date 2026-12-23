//! Keeps the installed app up to date from the public releases, as the released app does: it
//! reads latest.yml, downloads the installer beside the settings, checks it, and runs it when
//! BackRow closes. What's half downloaded carries on at the next start.

use crate::web::{self, Ask, Fetch, Limits};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use rune::Waker;
use sha2::{Digest, Sha512};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use url::Url;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://github.com/omarabady1/backrow/releases/latest/download/";
/// The app can stay open for days.
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const TRY_AGAIN: Duration = Duration::from_secs(30 * 60);
/// An installer far bigger than this isn't one.
const MOST_BYTES: u64 = 500 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    /// A copy that wasn't installed doesn't update itself.
    #[default]
    Off,
    Checking,
    Newest,
    Downloading {
        version: String,
        percent: u8,
    },
    /// It's installed when BackRow closes.
    Ready {
        version: String,
        installer: PathBuf,
        sha512: String,
    },
    Failed(String),
}

#[derive(Clone, Default)]
pub struct Updates {
    status: Arc<Mutex<Status>>,
    /// Wakes the thread that looks for updates.
    look: Option<Sender<()>>,
}

impl Updates {
    pub fn status(&self) -> Status {
        let status = self.status.lock().unwrap_or_else(|e| e.into_inner());
        status.clone()
    }

    fn set(&self, status: Status) {
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = status;
    }

    /// Looks for a newer version now, not at the next time it's due.
    pub fn check_now(&self) {
        if let Some(look) = &self.look {
            look.send(()).ok();
        }
    }

    /// Looks for a newer version now and then. Only the installed app has something to update.
    pub fn start(&mut self, waker: Waker) {
        // Another place to look, for testing.
        let other = std::env::var("BACKROW_UPDATES").ok();
        if !crate::folders::installed() {
            return;
        }
        let from = Releases {
            allow_private: other.is_some(),
            address: other.unwrap_or_else(|| RELEASES.into()),
            folder: crate::folders::data().join("updates"),
            fetch: web::fetcher(),
        };
        let updates = self.clone();
        let (look, asked) = channel();
        self.look = Some(look);
        std::thread::spawn(move || {
            let tell = |status| {
                updates.set(status);
                waker();
            };
            loop {
                let wait = match from.look(VERSION, &tell) {
                    Ok(true) => return,
                    Ok(false) => EVERY,
                    Err(e) => {
                        eprintln!("Couldn't update: {e}");
                        tell(Status::Failed(e));
                        TRY_AGAIN
                    }
                };
                if asked.recv_timeout(wait) == Err(RecvTimeoutError::Disconnected) {
                    return;
                }
                // Pressed twice, it looks once.
                while asked.try_recv().is_ok() {}
            }
        });
    }

    /// Runs the installer of a version that's ready, once everything else is closed. It waits for
    /// this program to end. `reopen` starts BackRow again after it.
    pub fn install(&self, reopen: bool) {
        let Status::Ready {
            installer, sha512, ..
        } = self.status()
        else {
            return;
        };
        if !is_whole(&installer, &sha512) {
            eprintln!("The installer changed since it was downloaded");
            return;
        }
        // What the released app's updater passes to the same kind of installer.
        let mut command = Command::new(&installer);
        command.args(["--updated", "/S"]);
        if reopen {
            command.arg("--force-run");
            // So that the new one opens in front, as this one was.
            rune::allow_foreground(None);
        }
        // Not in the app's own folder, which couldn't be replaced then.
        if let Some(folder) = installer.parent() {
            command.current_dir(folder);
        }
        if let Err(e) = command.spawn() {
            eprintln!("Couldn't start the installer: {e}");
        }
    }
}

struct Releases {
    /// Where latest.yml is, and the installer beside it.
    address: String,
    allow_private: bool,
    folder: PathBuf,
    fetch: Fetch,
}

/// What latest.yml says of the newest version.
#[derive(Debug, PartialEq)]
struct Release {
    version: String,
    file: String,
    sha512: String,
    size: u64,
}

impl Releases {
    /// Gets the newest version ready if it's newer than `current`. Says whether one is.
    fn look(&self, current: &str, tell: &dyn Fn(Status)) -> Result<bool, String> {
        tell(Status::Checking);
        let base = Url::parse(&self.address).map_err(|e| e.to_string())?;
        let at = |file: &str| base.join(file).map_err(|e| e.to_string());
        let limits = Limits {
            timeout: Duration::from_secs(20),
            max_bytes: 100_000,
            allow_private: self.allow_private,
        };
        let list = web::fetch(at("latest.yml")?.as_str(), limits, &self.fetch)?;
        let release = String::from_utf8(list).ok().and_then(|l| Release::read(&l));
        let release = release.ok_or("The list of releases couldn't be read")?;
        if numbers(&release.version) <= numbers(current) {
            // The installer this version came from isn't needed anymore.
            std::fs::remove_dir_all(&self.folder).ok();
            tell(Status::Newest);
            return Ok(false);
        }
        let installer = self.folder.join(format!("BackRow-{}.exe", release.version));
        if !is_whole(&installer, &release.sha512) {
            self.download(at(&release.file)?.as_str(), &release, &installer, tell)?;
        }
        tell(Status::Ready {
            version: release.version,
            installer,
            sha512: release.sha512,
        });
        Ok(true)
    }

    fn download(
        &self,
        address: &str,
        release: &Release,
        installer: &Path,
        tell: &dyn Fn(Status),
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
                tell(Status::Downloading {
                    version: release.version.clone(),
                    percent,
                });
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
fn is_whole(file: &Path, sha512: &str) -> bool {
    let Ok(mut file) = File::open(file) else {
        return false;
    };
    let mut hash = Sha512::new();
    std::io::copy(&mut file, &mut hash).is_ok() && BASE64_STANDARD.encode(hash.finalize()) == sha512
}

impl Release {
    /// Reads the few lines of electron-builder's latest.yml that matter.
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
    use std::cell::RefCell;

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
            address: "https://releases.test/latest/".into(),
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

    #[test]
    fn gets_a_newer_version_ready() {
        let folder = tempfile::tempdir().unwrap();
        let told = RefCell::new(Vec::new());
        let tell = |status| told.borrow_mut().push(status);
        let from = releases(folder.path(), "0.10.0", part);
        assert_eq!(from.look("0.9.3", &tell), Ok(true));
        let Some(Status::Ready {
            version,
            installer,
            sha512,
        }) = told.borrow().last().cloned()
        else {
            panic!("not ready");
        };
        assert_eq!(version, "0.10.0");
        assert_eq!(std::fs::read(&installer).unwrap(), INSTALLER);
        assert!(is_whole(&installer, &sha512));

        // It isn't downloaded twice, and goes once it's installed.
        let from = releases(folder.path(), "0.10.0", |_| panic!("downloaded again"));
        assert_eq!(from.look("0.9.3", &tell), Ok(true));
        assert_eq!(from.look("0.10.0", &tell), Ok(false));
        assert!(!installer.exists());
        assert_eq!(told.borrow().last(), Some(&Status::Newest));
    }

    #[test]
    fn carries_on_with_half_a_download() {
        let folder = tempfile::tempdir().unwrap();
        let stops = |(first, _)| part((first, first + 9));
        let from = releases(folder.path(), "0.4.0", stops);
        assert!(from.look("0.3.0", &|_| {}).is_err());
        let from = releases(folder.path(), "0.4.0", |range| {
            assert_eq!(range.0, 10);
            part(range)
        });
        assert_eq!(from.look("0.3.0", &|_| {}), Ok(true));
        // And starts over with a server that only sends it whole.
        let whole = tempfile::tempdir().unwrap();
        std::fs::write(whole.path().join("BackRow-0.4.0.part"), "an inst").unwrap();
        let from = releases(whole.path(), "0.4.0", |_| answer(200, None, INSTALLER));
        assert_eq!(from.look("0.3.0", &|_| {}), Ok(true));
    }

    #[test]
    fn refuses_what_was_not_released() {
        let folder = tempfile::tempdir().unwrap();
        let other = |_| answer(200, None, INSTALLER.to_ascii_uppercase());
        let from = releases(folder.path(), "0.4.0", other);
        assert!(from.look("0.3.0", &|_| {}).is_err());
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn reads_only_whole_releases() {
        assert_eq!(Release::read(&list("0.4.0")).unwrap().size, 27);
        assert_eq!(Release::read(&list("0.4.0-beta")), None);
        assert_eq!(Release::read("version: 0.4.0"), None);
        assert!(numbers("0.10.0") > numbers("0.9.12"));
        assert!(numbers(VERSION).is_some());
    }
}
