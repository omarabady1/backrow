//! Reads what the released app's window kept in Chromium's localStorage: a LevelDB database in
//! its data folder. Only a copy is ever opened, so the released app's own files stay as they are.

use rusty_leveldb::{DB, LdbIterator, Options};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

/// The page the released app shows, which is whose localStorage it is.
const PAGE: &[u8] = b"_app://backrow\0";
/// A window's settings, even with hundreds of movies. Anything far bigger isn't that.
const MOST_BYTES: u64 = 200 * 1024 * 1024;

/// Everything the page kept, or nothing when it never kept any.
pub fn read(data: &Path) -> Result<BTreeMap<String, String>, String> {
    let from = data.join("Local Storage").join("leveldb");
    if !from.join("CURRENT").is_file() {
        return Ok(BTreeMap::new());
    }
    static COPIES: AtomicU32 = AtomicU32::new(0);
    let number = COPIES.fetch_add(1, Ordering::Relaxed);
    let name = format!("backrow-carry-over-{}-{number}", std::process::id());
    let copy = std::env::temp_dir().join(name);
    let all = copy_folder(&from, &copy)
        .map_err(|e| e.to_string())
        .and_then(|()| read_all(&copy));
    std::fs::remove_dir_all(&copy).ok();
    all
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::remove_dir_all(to).ok();
    std::fs::create_dir_all(to)?;
    let mut total = 0;
    for file in std::fs::read_dir(from)? {
        let file = file?;
        // Only says that the database is in use, and Windows doesn't let it be read then.
        if file.file_name() == "LOCK" || !file.file_type()?.is_file() {
            continue;
        }
        total += file.metadata()?.len();
        if total > MOST_BYTES {
            return Err(std::io::Error::other("it's too big"));
        }
        std::fs::copy(file.path(), to.join(file.file_name()))?;
    }
    Ok(())
}

fn read_all(copy: &Path) -> Result<BTreeMap<String, String>, String> {
    let options = Options {
        create_if_missing: false,
        ..Options::default()
    };
    let mut database = DB::open(copy, options).map_err(|e| e.to_string())?;
    let mut entries = database.new_iter().map_err(|e| e.to_string())?;
    let mut all = BTreeMap::new();
    while let Some((key, value)) = entries.next() {
        let key = key.strip_prefix(PAGE).and_then(text);
        if let (Some(key), Some(value)) = (key, text(&value)) {
            all.insert(key, value);
        }
    }
    Ok(all)
}

/// Chromium keeps text as Latin-1 when it fits and as UTF-16 otherwise, and says which first.
fn text(bytes: &[u8]) -> Option<String> {
    match bytes.split_first()? {
        (1, latin) => Some(latin.iter().map(|b| char::from(*b)).collect()),
        (0, wide) if wide.len().is_multiple_of(2) => {
            let units = wide
                .as_chunks()
                .0
                .iter()
                .map(|two| u16::from_le_bytes(*two));
            Some(String::from_utf16_lossy(&units.collect::<Vec<_>>()))
        }
        _ => None,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Keeps these as the released app's window would, for the tests of carrying over.
    pub fn write(data: &Path, all: &[(&str, &str)]) {
        let folder = data.join("Local Storage").join("leveldb");
        std::fs::create_dir_all(&folder).unwrap();
        let mut database = DB::open(folder, Options::default()).unwrap();
        let chromium = |text: &str| {
            if text.chars().all(|c| u32::from(c) < 256) {
                let latin = text.chars().map(|c| c as u8);
                std::iter::once(1).chain(latin).collect::<Vec<u8>>()
            } else {
                let wide = text.encode_utf16().flat_map(u16::to_le_bytes);
                std::iter::once(0).chain(wide).collect()
            }
        };
        database.put(b"VERSION", b"1").unwrap();
        database.put(b"META:app://backrow", b"\x08\x01").unwrap();
        for (key, value) in all {
            let key = [PAGE, &chromium(key)].concat();
            database.put(&key, &chromium(value)).unwrap();
        }
        database.flush().unwrap();
    }

    #[test]
    fn reads_names_in_every_script() {
        let data = tempfile::tempdir().unwrap();
        assert!(read(data.path()).unwrap().is_empty());
        write(
            data.path(),
            &[("wp.name", "ليلى"), ("name", "Zoë"), ("ليل", "")],
        );
        let all = read(data.path()).unwrap();
        assert_eq!(all["wp.name"], "ليلى");
        assert_eq!(all["name"], "Zoë");
        assert_eq!(all["ليل"], "");
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn says_when_it_cannot_be_read() {
        let data = tempfile::tempdir().unwrap();
        let folder = data.path().join("Local Storage").join("leveldb");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("CURRENT"), "MANIFEST-000001\n").unwrap();
        assert!(read(data.path()).is_err());
    }
}
