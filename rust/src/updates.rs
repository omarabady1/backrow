//! Keeps the installed app up to date from the public releases, as the released app does: it
//! downloads the installer beside the settings and runs it when BackRow closes. What's half
//! downloaded carries on at the next start.

use crate::releases::{Releases, is_whole};
use rune::Waker;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://github.com/omarabady1/backrow/releases/latest/download/";
/// The app can stay open for days.
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const TRY_AGAIN: Duration = Duration::from_secs(30 * 60);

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
            list: other.unwrap_or_else(|| RELEASES.into()) + "latest.yml",
            folder: crate::folders::data().join("updates"),
            fetch: crate::web::fetcher(),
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
                let wait = match bring(&from, &tell) {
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

/// Gets the newest version ready if it's newer than this one. Says whether one is.
fn bring(from: &Releases, tell: &dyn Fn(Status)) -> Result<bool, String> {
    tell(Status::Checking);
    let Some(release) = from.newer_than(VERSION)? else {
        tell(Status::Newest);
        return Ok(false);
    };
    let installer = from.get(&release, &mut |percent| {
        tell(Status::Downloading {
            version: release.version.clone(),
            percent,
        })
    })?;
    tell(Status::Ready {
        version: release.version,
        installer,
        sha512: release.sha512,
    });
    Ok(true)
}
