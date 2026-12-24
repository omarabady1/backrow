//! A torrent's files on this PC. Torrents name their files as they like, so names are made ones
//! that Windows takes. And BackRow 0.2.0 put a torrent of several files one folder deeper: what
//! it downloaded is found there, so the movie carries on instead of starting over.

use librqbit::storage::filesystem::{FilesystemStorage, FilesystemStorageFactory};
use librqbit::storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage};
use librqbit::{ManagedTorrentShared, TorrentMetadata};
use std::collections::HashSet;
use std::io::IoSlice;
use std::path::{Path, PathBuf};

/// Names Windows keeps for devices, whatever comes after a dot.
const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

/// librqbit's usual storage in `folder`, with the names here.
#[derive(Clone)]
pub struct MovieFiles {
    pub folder: PathBuf,
}

pub struct Files {
    folder: PathBuf,
    files: FilesystemStorage,
}

impl MovieFiles {
    /// Where in the folder each of the torrent's files is.
    fn places(&self, torrent: &TorrentMetadata) -> Vec<PathBuf> {
        let parts: Vec<Vec<String>> = torrent
            .info
            .iter_file_details()
            .map(|file| {
                file.filename
                    .iter_components()
                    .map(|part| part.into())
                    .collect()
            })
            .collect();
        places(
            &self.folder,
            &torrent.info.name().unwrap_or_default(),
            &parts,
        )
    }

    /// Where one of the torrent's files is.
    pub fn path(&self, torrent: &TorrentMetadata, file: usize) -> Option<PathBuf> {
        Some(self.folder.join(self.places(torrent).get(file)?))
    }
}

impl StorageFactory for MovieFiles {
    type Storage = Files;

    fn create(
        &self,
        shared: &ManagedTorrentShared,
        torrent: &TorrentMetadata,
    ) -> anyhow::Result<Files> {
        Ok(Files {
            folder: self.folder.clone(),
            files: FilesystemStorageFactory::default().create(shared, torrent)?,
        })
    }

    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}

impl TorrentStorage for Files {
    fn init(
        &mut self,
        shared: &ManagedTorrentShared,
        torrent: &TorrentMetadata,
    ) -> anyhow::Result<()> {
        let mut file_infos = torrent.file_infos.clone();
        for (file, place) in file_infos.iter_mut().zip(
            MovieFiles {
                folder: self.folder.clone(),
            }
            .places(torrent),
        ) {
            file.relative_filename = place;
        }
        let renamed = TorrentMetadata {
            info: torrent.info.clone(),
            torrent_bytes: torrent.torrent_bytes.clone(),
            info_bytes: torrent.info_bytes.clone(),
            file_infos,
        };
        self.files.init(shared, &renamed)
    }

    fn pread_exact(&self, file: usize, offset: u64, buffer: &mut [u8]) -> anyhow::Result<()> {
        self.files.pread_exact(file, offset, buffer)
    }

    fn pwrite_all(&self, file: usize, offset: u64, bytes: &[u8]) -> anyhow::Result<()> {
        self.files.pwrite_all(file, offset, bytes)
    }

    fn pwrite_all_vectored(
        &self,
        file: usize,
        offset: u64,
        bytes: [IoSlice<'_>; 2],
    ) -> anyhow::Result<usize> {
        self.files.pwrite_all_vectored(file, offset, bytes)
    }

    fn ensure_file_length(&self, file: usize, length: u64) -> anyhow::Result<()> {
        self.files.ensure_file_length(file, length)
    }

    fn take(&self) -> anyhow::Result<Box<dyn TorrentStorage>> {
        self.files.take()
    }

    /// The library deletes downloads, a whole folder at a time.
    fn remove_file(&self, _: usize, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }

    fn remove_directory_if_empty(&self, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }
}

/// Where in its folder each of a torrent's files goes, given what the torrent calls them.
fn places(folder: &Path, torrent: &str, files: &[Vec<String>]) -> Vec<PathBuf> {
    let mut taken = HashSet::new();
    let places: Vec<PathBuf> = files
        .iter()
        .enumerate()
        .map(|(number, parts)| {
            let mut place: PathBuf = parts.iter().map(|part| safe(part)).collect();
            // Two names can come out the same. Windows also ignores case.
            if !taken.insert(place.to_string_lossy().to_lowercase()) {
                let name = place.file_name().unwrap_or_default().to_string_lossy();
                place.set_file_name(format!("{number} {name}"));
            }
            place
        })
        .collect();
    let deeper = PathBuf::from(safe(torrent));
    let is_there = |place: &PathBuf| folder.join(&deeper).join(place).is_file();
    if places.iter().any(is_there) {
        return places.iter().map(|place| deeper.join(place)).collect();
    }
    places
}

/// The name without what Windows refuses, as BackRow 0.2.0 wrote it.
fn safe(name: &str) -> String {
    let plain: String = name
        .chars()
        .filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c))
        .collect();
    // Windows drops these from the end by itself.
    let plain = plain.trim_end_matches(['.', ' ']);
    let start = plain.split('.').next().unwrap_or_default();
    let start = start.trim_end().to_lowercase();
    let numbered = ["com", "lpt"].iter().any(|device| {
        let number = start.strip_prefix(device);
        number.is_some_and(|n| n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit()))
    });
    if plain.is_empty() || numbered || DEVICES.contains(&start.as_str()) {
        return format!("_{plain}");
    }
    plain.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(all: &[&[&str]]) -> Vec<Vec<String>> {
        let parts = |file: &&[&str]| file.iter().map(|part| part.to_string()).collect();
        all.iter().map(parts).collect()
    }

    #[test]
    fn makes_names_that_windows_takes() {
        assert_eq!(safe("Charade: 1963?.mp4"), "Charade 1963.mp4");
        assert_eq!(safe("What.If..."), "What.If");
        assert_eq!(safe(".."), "_");
        assert_eq!(safe("CON.mp4"), "_CON.mp4");
        assert_eq!(safe("com1"), "_com1");
        assert_eq!(safe("Contact.mp4"), "Contact.mp4");
        assert_eq!(safe("فيلم.mkv"), "فيلم.mkv");
    }

    #[test]
    fn stays_inside_its_folder() {
        let folder = tempfile::tempdir().unwrap();
        let files = names(&[&["..", "..", "a.mp4"], &["/etc", "b"], &["A?"], &["a"]]);
        let places = places(folder.path(), "Film", &files);
        let expected = ["_/_/a.mp4", "etc/b", "A", "3 a"];
        assert_eq!(places, expected.map(PathBuf::from));
    }

    #[test]
    fn finds_what_the_released_app_downloaded() {
        let folder = tempfile::tempdir().unwrap();
        let files = names(&[&["Sub", "a.srt"], &["film.mp4"]]);
        let fresh = places(folder.path(), "Film (1963)", &files);
        assert_eq!(fresh[1], PathBuf::from("film.mp4"));
        let deeper = folder.path().join("Film (1963)");
        std::fs::create_dir(&deeper).unwrap();
        std::fs::write(deeper.join("film.mp4"), "part").unwrap();
        let found = places(folder.path(), "Film (1963)", &files);
        assert_eq!(found[0], Path::new("Film (1963)").join("Sub/a.srt"));
        assert_eq!(found[1], Path::new("Film (1963)").join("film.mp4"));
    }
}
