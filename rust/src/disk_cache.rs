//! Answers and pictures from addons, kept on disk so lists open at once and still open when an
//! addon is down. Each lives in a file named by its address; the oldest go once it's full.

use sha1::{Digest, Sha1};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

/// Clean up once per this many writes.
const PRUNE_EVERY: u32 = 100;

pub struct DiskCache {
    dir: PathBuf,
    max_bytes: u64,
    writes: AtomicU32,
}

impl DiskCache {
    pub fn open(dir: &Path, max_bytes: u64) -> DiskCache {
        // Without the folder nothing is kept, and everything still works.
        std::fs::create_dir_all(dir).ok();
        DiskCache {
            dir: dir.to_path_buf(),
            max_bytes,
            writes: AtomicU32::new(0),
        }
    }

    /// What's kept for an address, and how old it is.
    pub fn get(&self, address: &str) -> Option<(Vec<u8>, Duration)> {
        let file = self.file(address);
        let bytes = std::fs::read(&file).ok()?;
        let written = std::fs::metadata(&file).ok()?.modified().ok()?;
        let age = SystemTime::now()
            .duration_since(written)
            .unwrap_or_default();
        Some((bytes, age))
    }

    /// Best effort: a full disk only means asking again next time.
    pub fn set(&self, address: &str, bytes: &[u8]) {
        let file = self.file(address);
        let write = self.writes.fetch_add(1, Ordering::Relaxed) + 1;
        let part = file.with_extension(format!("{write}.tmp"));
        if std::fs::write(&part, bytes).is_err() || std::fs::rename(&part, &file).is_err() {
            std::fs::remove_file(&part).ok();
        }
        if write.is_multiple_of(PRUNE_EVERY) {
            self.prune();
        }
    }

    /// Lets the oldest go, down to the size it may have.
    pub fn prune(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<_> = entries
            .flatten()
            .filter_map(|entry| {
                let info = entry.metadata().ok().filter(|info| info.is_file())?;
                Some((info.modified().ok()?, info.len(), entry.path()))
            })
            .collect();
        files.sort_by_key(|(written, ..)| std::cmp::Reverse(*written));
        let mut total = 0;
        for (_, size, path) in files {
            total += size;
            if total > self.max_bytes {
                std::fs::remove_file(path).ok();
            }
        }
    }

    fn file(&self, address: &str) -> PathBuf {
        self.dir.join(name_of(address))
    }
}

/// Forty letters and digits that stand for an address.
pub fn name_of(address: &str) -> String {
    Sha1::digest(address.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_up_to_its_size() {
        let dir = tempfile::tempdir().unwrap();
        let cache = DiskCache::open(dir.path(), 10);
        cache.set("https://a.test/old", b"123456");
        std::thread::sleep(Duration::from_millis(20));
        cache.set("https://a.test/new", b"abcdef");
        assert!(cache.get("https://a.test/old").is_some());
        cache.prune();
        assert!(cache.get("https://a.test/old").is_none());
        let (bytes, age) = cache.get("https://a.test/new").unwrap();
        assert_eq!(bytes, b"abcdef");
        assert!(age < Duration::from_secs(5));
    }
}
