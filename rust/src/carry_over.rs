//! Carries over what BackRow 0.2.0 and before kept on this PC: the name, parties, settings,
//! addons, downloads, and what each movie was watched with. It happens once and only adds what
//! isn't here yet. The released app's own folder stays as it was, so going back stays possible.
//!
//! Most of it is in files of its data folder. The rest its window kept, see `local_storage.rs`.

use crate::addons::{self, write_whole};
use crate::browse;
use crate::copies::{Copies, Copy, MAX_DELAY_SEC};
use crate::library::{self, Download, Settings, State};
use crate::local_storage;
use crate::parties;
use crate::playing::{PickedFrom, PlayingTitle, Show};
use crate::sound::Sound;
use crate::subtitle_search::is_id;
use crate::subtitles::{self, Choice, ForMovie, Look};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What the window kept is tried again at the next starts when it can't be read, this many times.
const MOST_TRIES: u32 = 5;

/// How far it got, in carried-over.json.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Done {
    files: bool,
    window: bool,
    tries: u32,
}

/// Carries over from the released app, if it was on this PC and that hasn't happened yet.
pub fn run() {
    if let Some(old) = crate::folders::released() {
        carry_over(&old, &crate::folders::data(), crate::folders::installed());
    }
}

/// `takes_over` when this is the released app's own update. A copy to try beside it leaves the
/// movies to it: with them on its list too, it could delete them.
fn carry_over(old: &Path, new: &Path, takes_over: bool) {
    let marker = new.join("carried-over.json");
    let mut done: Done = read(&marker).unwrap_or_default();
    if done.files && (done.window || done.tries >= MOST_TRIES) {
        return;
    }
    if !done.files {
        settings_and_downloads(old, new, takes_over);
        addons(old, new);
        past_parties(old, new);
        kept_files(old, new);
        done.files = true;
    }
    done.tries += 1;
    match local_storage::read(old) {
        Ok(kept) => {
            window(&kept, old, new);
            done.window = true;
        }
        Err(e) => eprintln!("Couldn't read what BackRow's window kept: {e}"),
    }
    let json = serde_json::to_vec(&done).unwrap_or_default();
    write_whole(&marker, &json).ok();
}

fn read<T: DeserializeOwned>(file: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

fn save(file: &Path, value: &impl Serialize) {
    if let Ok(json) = serde_json::to_vec_pretty(value) {
        write_whole(file, &json).ok();
    }
}

fn settings_and_downloads(old: &Path, new: &Path, takes_over: bool) {
    let file = library::file(new);
    let is_new = !file.exists();
    let Some(before) = read::<Value>(&library::file(old)) else {
        return;
    };
    let mut saved: library::Saved = read(&file).unwrap_or_default();
    if is_new {
        saved.settings = settings(&before["settings"]);
        if !takes_over {
            saved.settings.folder = None;
        }
    }
    if takes_over {
        let listed = before["downloads"].as_array().into_iter().flatten();
        let mut all: Vec<Download> = listed.filter_map(|one| download(one, old)).collect();
        all.retain(|one| !saved.downloads.iter().any(|d| d.info_hash == one.info_hash));
        // Oldest first.
        saved.downloads.splice(0..0, all);
    }
    save(&file, &saved);
}

/// Each on its own, so one that can't be read doesn't lose the others.
fn settings(before: &Value) -> Settings {
    let number = |name: &str| before[name].as_f64().map(|n| n.max(0.0) as u32);
    let mut settings = Settings::default();
    if let Some(limit) = number("uploadLimitKBps") {
        settings.upload_limit = limit.max(library::LOWEST_UPLOAD);
    }
    settings.download_limit = number("downloadLimitKBps").unwrap_or_default();
    settings.always_keep = before["alwaysKeep"].as_bool().unwrap_or_default();
    settings.folder = before["downloadFolder"].as_str().map(PathBuf::from);
    settings
}

/// Versions before 0.2.0 noted less, and kept their movies in the data folder at first.
fn download(before: &Value, old: &Path) -> Option<Download> {
    let mut all: Map<String, Value> = before.as_object()?.clone();
    all.retain(|_, value| !value.is_null());
    let info_hash = all.get("infoHash")?.as_str().filter(|hash| is_hash(hash))?;
    let kept = all.get("state") == Some(&serde_json::to_value(State::Kept).ok()?);
    let in_kept = kept || all.get("inKept") == Some(&Value::Bool(true));
    if !all.contains_key("dir") {
        let dir = old.join("downloads").join(info_hash);
        all.insert("dir".into(), dir.to_str()?.into());
    }
    all.insert("inKept".into(), in_kept.into());
    for count in ["sizeBytes", "endedAt", "deleteAt"] {
        // To JavaScript every number is one with a fraction.
        if let Some(number) = all.get(count).and_then(Value::as_f64) {
            all.insert(count.into(), (number.max(0.0) as u64).into());
        }
    }
    serde_json::from_value(Value::Object(all)).ok()
}

/// 40 hex digits: a torrent's, or the released app's name for a file of the person's own.
fn is_hash(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn addons(old: &Path, new: &Path) {
    let before: Vec<addons::Saved> = read(&addons::file(old)).unwrap_or_default();
    let mut all: Vec<addons::Saved> = read(&addons::file(new)).unwrap_or_default();
    for addon in before {
        if !all.iter().any(|a| a.url == addon.url) {
            all.push(addon);
        }
    }
    if !all.is_empty() {
        save(&addons::file(new), &all);
    }
}

fn past_parties(old: &Path, new: &Path) {
    let folder = parties::folder_in(new);
    for party in parties::all_in(&parties::folder_in(old)) {
        if !folder.join(format!("{}.json", party.code)).exists() {
            parties::save_in(&folder, &party);
        }
    }
}

/// Subtitles found online or added from a file, which their movies show again, and torrents'
/// lists of files, which would have to come from someone who's online.
fn kept_files(old: &Path, new: &Path) {
    copy_files(
        &old.join("subtitles"),
        &new.join("cache/subtitles"),
        |name| name.strip_suffix(".srt").is_some_and(is_id),
    );
    copy_files(&old.join("torrents"), &new.join("torrents"), |name| {
        name.strip_suffix(".torrent").is_some_and(is_hash)
    });
}

fn copy_files(from: &Path, to: &Path, wanted: impl Fn(&str) -> bool) {
    std::fs::create_dir_all(to).ok();
    for file in std::fs::read_dir(from).into_iter().flatten().flatten() {
        let name = file.file_name();
        let to = to.join(&name);
        if name.to_str().is_some_and(&wanted) && !to.exists() {
            std::fs::copy(file.path(), to).ok();
        }
    }
}

fn json<T: DeserializeOwned>(kept: &BTreeMap<String, String>, key: &str) -> Option<T> {
    serde_json::from_str(kept.get(key)?).ok()
}

fn window(kept: &BTreeMap<String, String>, old: &Path, new: &Path) {
    let mut remembered = browse::Remembered::open_in(new);
    if remembered.name.trim().is_empty()
        && let Some(name) = kept.get("wp.name")
    {
        remembered.name.clone_from(name);
    }
    for (key, episode) in kept {
        if let Some(show) = key.strip_prefix("backrow.episode.") {
            let episodes = &mut remembered.episodes;
            episodes.entry(show.into()).or_insert(episode.clone());
        }
    }
    let titles: Vec<Value> = json(kept, "backrow.titles").unwrap_or_default();
    for one in titles {
        if let Ok((key, title)) = serde_json::from_value::<(String, OldTitle)>(one) {
            remembered.titles.add_older(movie_key(&key), title.into());
        }
    }
    remembered.save_in(new);

    who_i_was(kept, new);
    subtitle_choices(kept, new);
    own_copies(kept, old, new);
    if let Some(sound) = json::<Sound>(kept, "backrow.sound")
        && Sound::open_in(new).is_none()
    {
        // There the volume was how strong the sound is, 0 to 1. mpv's goes by how loud it seems.
        Sound {
            volume: (sound.volume.clamp(0.0, 1.0).cbrt() * 100.0).round(),
            ..sound
        }
        .save_in(new);
    }
}

/// The released app marked a torrent's movies with "t:".
fn movie_key(key: &str) -> String {
    key.strip_prefix("t:").unwrap_or(key).into()
}

/// Going back to a party as the same person, and as its host, takes the ids it knows.
fn who_i_was(kept: &BTreeMap<String, String>, new: &Path) {
    let folder = parties::folder_in(new);
    for mut party in parties::all_in(&folder) {
        let of = |what: &str| kept.get(&format!("wp.room.{}.{what}", party.code)).cloned();
        if let Some(member_id) = of("member").filter(|_| party.member_id.is_empty()) {
            (party.member_id, party.host_key) = (member_id, of("host"));
            parties::save_in(&folder, &party);
        }
    }
}

fn subtitle_choices(kept: &BTreeMap<String, String>, new: &Path) {
    let mut remembered = subtitles::Remembered::open_in(new);
    if remembered.look == Look::default() {
        // The size used to be kept on its own.
        let size = json(kept, "backrow.subtitleSize").map(|size| Look {
            size,
            ..Look::default()
        });
        let look = json(kept, "backrow.subtitleStyle").or(size);
        remembered.look = look.unwrap_or_default();
    }
    for key in kept.keys() {
        let Some(movie) = key.strip_prefix("backrow.subtitles.") else {
            continue;
        };
        let subtitles = json::<ForMovie>(kept, key)
            .filter(|s| s.choice != Choice::Off || s.last.is_some() || s.offset_sec != 0.0);
        if let Some(mut subtitles) = subtitles {
            subtitles.offset_sec = subtitles::tidy_offset(subtitles.offset_sec);
            let in_torrent = movie.split_once('/').is_some_and(|(hash, _)| is_hash(hash));
            let movie = if in_torrent || movie.starts_with("f:") {
                movie.to_string()
            } else {
                format!("u:{movie}")
            };
            remembered.add_older(&movie, subtitles);
        }
    }
    remembered.save_in(new);
}

/// Files of the person's own, watched instead of what the room plays.
fn own_copies(kept: &BTreeMap<String, String>, old: &Path, new: &Path) {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Chosen {
        id: Option<String>,
        #[serde(default)]
        delay_sec: f64,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct File {
        path: PathBuf,
        size: u64,
        mtime_ms: f64,
    }
    let files: BTreeMap<String, Value> = read(&old.join("local-files.json")).unwrap_or_default();
    let file = |id: &String| serde_json::from_value::<File>(files.get(id)?.clone()).ok();
    let mut copies = Copies::open_in(new);
    for key in kept.keys() {
        let Some(movie) = key.strip_prefix("backrow.copy.") else {
            continue;
        };
        let Some(chosen) = json::<Chosen>(kept, key) else {
            continue;
        };
        if let Some(file) = chosen.id.as_ref().and_then(file) {
            let copy = Copy {
                path: file.path,
                size: file.size,
                modified: file.mtime_ms as u64,
                delay_sec: chosen.delay_sec.clamp(-MAX_DELAY_SEC, MAX_DELAY_SEC),
            };
            copies.add_older(&movie_key(movie), copy);
        }
    }
    copies.save_in(new);
}

/// `PlayingTitle` as the released app kept it.
#[derive(Deserialize)]
struct OldTitle {
    #[serde(rename = "type")]
    kind: String,
    id: Option<String>,
    title: String,
    show: Option<Show>,
    from: Option<OldFrom>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OldFrom {
    addon_id: String,
    group: Option<String>,
    info_hash: Option<String>,
    name: String,
}

impl From<OldTitle> for PlayingTitle {
    fn from(old: OldTitle) -> PlayingTitle {
        PlayingTitle {
            kind: old.kind,
            id: old.id,
            title: old.title,
            show: old.show,
            from: old.from.map(|from| PickedFrom {
                addon_id: from.addon_id,
                group: from.group,
                info_hash: from.info_hash,
                name: from.name,
                description: None,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Library;
    use crate::protocol::Source;
    use crate::subtitles::{Background, Language, Position, Size};
    use serde_json::json;

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";
    const OLD_HASH: &str = "89abcdef0123456789abcdef0123456789abcdef";

    struct Pc {
        folder: tempfile::TempDir,
        old: PathBuf,
        new: PathBuf,
    }

    fn write(file: PathBuf, value: &Value) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, value.to_string()).unwrap();
    }

    fn party(code: &str) -> Value {
        json!({ "code": code, "inviteToken": "token", "hosted": true, "firstJoinedAt": 1.0,
            "lastSeenAt": 2.0, "state": "open", "source": null, "positionSec": 61.5,
            "people": [], "chat": [] })
    }

    /// A PC where 0.2.0 was used for a while.
    fn pc() -> Pc {
        let folder = tempfile::tempdir().unwrap();
        let (old, new) = (folder.path().join("old"), folder.path().join("new"));
        let film = folder.path().join("film.mkv");
        std::fs::write(&film, "film").unwrap();
        let here = Copy::of(&film).unwrap();
        write(
            old.join("backrow.json"),
            &json!({
                "settings": { "uploadLimitKBps": 200, "downloadLimitKBps": 2500, "alwaysKeep": true,
                    "downloadFolder": "D:\\Movies" },
                "downloads": [
                    { "infoHash": OLD_HASH, "name": "Old", "state": "kept", "sizeBytes": 5,
                        "endedAt": 1, "deleteAt": null },
                    { "infoHash": "bad" },
                    { "infoHash": HASH, "name": "New", "state": "pending", "sizeBytes": 7,
                        "endedAt": 1, "deleteAt": 99.5, "dir": "D:\\Movies\\New", "inKept": false,
                        "openedFiles": [1], "progress": 0.5 },
                ],
            }),
        );
        write(
            old.join("addons.json"),
            &json!([{ "url": "https://a.test/manifest.json", "enabled": false }]),
        );
        write(old.join("sessions/ABC234.json"), &party("ABC234"));
        write(old.join("sessions/XYZ789.json"), &party("XYZ789"));
        write(
            old.join("local-files.json"),
            &json!({ HASH: { "path": film, "size": 4, "mtimeMs": here.modified as f64 + 0.25 } }),
        );
        std::fs::create_dir_all(old.join("subtitles")).unwrap();
        std::fs::write(old.join("subtitles/123.srt"), "lines").unwrap();
        std::fs::write(old.join("subtitles/other.srt"), "").unwrap();
        let torrent = format!("{HASH}/3");
        let title = json!([
            [format!("t:{torrent}"), { "type": "series", "id": "tt1:1:2", "title": "Show S1 E2",
                "show": { "id": "tt1", "name": "Show" },
                "from": { "addonId": "a", "group": null, "infoHash": HASH, "name": "720p" } }],
            ["broken"],
        ]);
        let online = json!({ "kind": "online", "id": "123", "language": "ar", "release": "R" });
        local_storage::tests::write(
            &old,
            &[
                ("wp.name", "ليلى"),
                ("wp.room.ABC234.member", "me"),
                ("wp.room.ABC234.host", "key"),
                ("backrow.episode.tt1", "tt1:1:2"),
                ("backrow.titles", &title.to_string()),
                (
                    "backrow.subtitleStyle",
                    r#"{"size":"large","position":"high","background":"box"}"#,
                ),
                (
                    &format!("backrow.subtitles.{torrent}"),
                    &json!({ "choice": online, "last": online, "offsetSec": 0.25 }).to_string(),
                ),
                (
                    "backrow.subtitles.https://x.test/a/b.mp4",
                    r#"{"choice":{"kind":"file","stream":2},"last":null,"offsetSec":0}"#,
                ),
                (
                    &format!("backrow.copy.t:{torrent}"),
                    &json!({ "id": HASH, "delaySec": 1.5 }).to_string(),
                ),
                ("backrow.copy.t:x/0", r#"{"id":null,"delaySec":0}"#),
                ("backrow.sound", r#"{"volume":0.5,"muted":false}"#),
            ],
        );
        Pc { folder, old, new }
    }

    #[test]
    fn the_update_takes_everything_over() {
        let pc = pc();
        carry_over(&pc.old, &pc.new, true);

        let library = Library::open(&pc.new, pc.folder.path().join("movies"));
        let settings = library.settings();
        assert_eq!(
            (settings.upload_limit, settings.download_limit),
            (200, 2500)
        );
        assert!(settings.always_keep);
        assert_eq!(library.folder(), PathBuf::from("D:\\Movies"));
        let downloads = library.downloads();
        assert_eq!(downloads.len(), 2);
        assert_eq!(downloads[0].dir, PathBuf::from("D:\\Movies\\New"));
        assert_eq!(downloads[0].opened_files, [1]);
        assert_eq!(downloads[1].dir, pc.old.join("downloads").join(OLD_HASH));
        assert!(downloads[1].in_kept);

        let addons: Vec<addons::Saved> = read(&addons::file(&pc.new)).unwrap();
        assert!(addons.len() == 1 && !addons[0].enabled);

        let parties = parties::all_in(&parties::folder_in(&pc.new));
        assert_eq!(parties.len(), 2);
        let mine = parties.iter().find(|p| p.code == "ABC234").unwrap();
        assert_eq!(
            (mine.member_id.as_str(), mine.host_key.as_deref()),
            ("me", Some("key"))
        );

        let torrent = Source::Torrent {
            magnet: String::new(),
            info_hash: HASH.into(),
            file_index: 3,
            file_name: String::new(),
            file_size: 0,
            about: None,
        };
        let remembered = browse::Remembered::open_in(&pc.new);
        assert_eq!(remembered.name, "ليلى");
        assert_eq!(remembered.episodes["tt1"], "tt1:1:2");
        let title = remembered.titles.of(&torrent).unwrap();
        assert_eq!(
            (title.kind.as_str(), title.title.as_str()),
            ("series", "Show S1 E2")
        );
        assert_eq!(
            title.from.as_ref().unwrap().info_hash.as_deref(),
            Some(HASH)
        );

        let subtitles = subtitles::Remembered::open_in(&pc.new);
        let look = Look {
            size: Size::Large,
            position: Position::High,
            background: Background::Box,
        };
        assert_eq!(subtitles.look, look);
        let of_torrent = subtitles.of(&torrent.key()).unwrap();
        assert_eq!(of_torrent.offset_sec, 0.25);
        assert!(matches!(&of_torrent.choice,
            Choice::Online { id, language: Language::Arabic, .. } if id == "123"));
        let of_link = subtitles.of("u:https://x.test/a/b.mp4").unwrap();
        assert_eq!(of_link.choice, Choice::File { stream: 2 });
        let files = std::fs::read_dir(pc.new.join("cache/subtitles")).unwrap();
        assert_eq!(files.count(), 1);

        let copy = Copies::open_in(&pc.new)
            .of(&torrent.key())
            .cloned()
            .unwrap();
        assert!(copy.is_there() && copy.delay_sec == 1.5);
        assert_eq!(Sound::open_in(&pc.new).unwrap().volume, 79.0);
    }

    #[test]
    fn a_copy_to_try_leaves_the_movies_alone() {
        let pc = pc();
        carry_over(&pc.old, &pc.new, false);
        let suggested = pc.folder.path().join("movies");
        let library = Library::open(&pc.new, suggested.clone());
        assert!(library.downloads().is_empty());
        assert_eq!(library.folder(), suggested);
        assert_eq!(library.settings().upload_limit, 200);
        assert_eq!(browse::Remembered::open_in(&pc.new).name, "ليلى");
    }

    #[test]
    fn it_happens_once_and_keeps_what_is_newer() {
        let pc = pc();
        let newer = browse::Remembered {
            name: "Sam".into(),
            ..browse::Remembered::default()
        };
        newer.save_in(&pc.new);
        carry_over(&pc.old, &pc.new, true);
        assert_eq!(browse::Remembered::open_in(&pc.new).name, "Sam");
        let parties = parties::folder_in(&pc.new);
        std::fs::remove_file(parties.join("ABC234.json")).unwrap();
        carry_over(&pc.old, &pc.new, true);
        assert_eq!(parties::all_in(&parties).len(), 1);
    }

    #[test]
    fn what_the_window_kept_is_tried_again() {
        let pc = pc();
        let current = pc.old.join("Local Storage/leveldb/CURRENT");
        let right = std::fs::read(&current).unwrap();
        std::fs::write(&current, "MANIFEST-999999\n").unwrap();
        carry_over(&pc.old, &pc.new, true);
        assert_eq!(parties::all_in(&parties::folder_in(&pc.new)).len(), 2);
        assert!(browse::Remembered::open_in(&pc.new).name.is_empty());
        std::fs::write(&current, right).unwrap();
        carry_over(&pc.old, &pc.new, true);
        assert_eq!(browse::Remembered::open_in(&pc.new).name, "ليلى");
        let parties = parties::all_in(&parties::folder_in(&pc.new));
        assert!(parties.iter().any(|p| p.member_id == "me"));
    }
}
