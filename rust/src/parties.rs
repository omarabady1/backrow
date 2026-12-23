//! The parties this PC was in, one file each in sessions/, in the released app's format, to read
//! the chat later, go back to the party while its room is open, or start it again.

use crate::addons::write_whole;
use crate::protocol::{ChatMessage, Member, Source};
use crate::sync::now_ms;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MOST: usize = 50;
/// The room server closes a room this long after the last person left.
const ROOM_STAYS_MS: f64 = 7.0 * 24.0 * 60.0 * 60.0 * 1000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    #[default]
    Open,
    Closed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Party {
    pub code: String,
    pub invite_token: String,
    /// This PC hosted it.
    pub hosted: bool,
    pub first_joined_at: f64,
    pub last_seen_at: f64,
    pub state: State,
    pub source: Option<Source>,
    /// Where the movie was when this PC last saw it.
    pub position_sec: f64,
    pub people: Vec<Person>,
    pub chat: Vec<ChatMessage>,
    /// Who this PC was in the room. The released app keeps these two elsewhere.
    #[serde(default)]
    pub member_id: String,
    #[serde(default)]
    pub host_key: Option<String>,
    /// The person's own file that they watched it from.
    #[serde(default)]
    pub own_file: Option<PathBuf>,
}

fn folder() -> PathBuf {
    crate::folders::data().join("sessions")
}

fn is_code(code: &str) -> bool {
    code.len() == 6
        && code
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
}

fn read(file: &Path) -> Option<Party> {
    let party: Party = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    is_code(&party.code).then_some(party)
}

/// Newest first.
pub fn all() -> Vec<Party> {
    all_in(&folder())
}

fn all_in(folder: &Path) -> Vec<Party> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut parties: Vec<Party> = files
        .map(|file| file.path())
        .filter(|file| file.extension().is_some_and(|end| end == "json"))
        .filter_map(|file| read(&file))
        .collect();
    parties.sort_by(|a, b| b.last_seen_at.total_cmp(&a.last_seen_at));
    parties
}

pub fn get(code: &str) -> Option<Party> {
    if !is_code(code) {
        return None;
    }
    read(&folder().join(format!("{code}.json")))
}

/// Saves a party, and forgets the oldest ones past the limit.
pub fn save(party: &Party) {
    save_in(&folder(), party);
}

fn save_in(folder: &Path, party: &Party) {
    if !is_code(&party.code) {
        return;
    }
    let file = folder.join(format!("{}.json", party.code));
    let is_new = !file.exists();
    if let Ok(json) = serde_json::to_vec(party)
        // Best effort: without it, the way back is the invite link.
        && write_whole(&file, &json).is_ok()
        && is_new
    {
        for old in all_in(folder).iter().skip(MOST) {
            std::fs::remove_file(folder.join(format!("{}.json", old.code))).ok();
        }
    }
}

pub fn remove(code: &str) {
    if is_code(code) {
        std::fs::remove_file(folder().join(format!("{code}.json"))).ok();
    }
}

impl Party {
    /// Whether the room should still be there, as far as this PC knows.
    pub fn is_open(&self) -> bool {
        self.state == State::Open && now_ms() - self.last_seen_at < ROOM_STAYS_MS
    }

    /// Whether the person has to say they have the rights before starting it again. The host said
    /// so when it was picked, and a link someone pasted needs nothing.
    pub fn needs_rights(&self) -> bool {
        !self.hosted
            && matches!(
                self.source,
                Some(Source::Torrent { .. } | Source::Url { title: Some(_), .. })
            )
    }

    /// Everyone else who was there.
    pub fn others(&self) -> Vec<&str> {
        let others = self.people.iter().filter(|p| p.id != self.member_id);
        others.map(|p| p.name.as_str()).collect()
    }

    /// Adds what the room says now.
    pub fn take_in(&mut self, members: &[Member], chat: &[ChatMessage]) {
        for member in members {
            match self.people.iter_mut().find(|p| p.id == member.id) {
                Some(person) => person.name.clone_from(&member.name),
                None => self.people.push(Person {
                    id: member.id.clone(),
                    name: member.name.clone(),
                }),
            }
        }
        // The room keeps its latest messages; older ones may only be here.
        if let Some(first) = chat.first() {
            self.chat.retain(|m| m.id < first.id);
            self.chat.extend_from_slice(chat);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn party(code: &str, seen: f64) -> Party {
        Party {
            code: code.into(),
            last_seen_at: seen,
            ..Party::default()
        }
    }

    fn message(id: u64) -> ChatMessage {
        ChatMessage {
            id,
            member_id: "m".into(),
            name: "Laila".into(),
            text: "أهلاً".into(),
            movie_time_sec: 1.0,
            sent_at: 0.0,
        }
    }

    #[test]
    fn keeps_the_newest_and_forgets_the_oldest() {
        let folder = tempfile::tempdir().unwrap();
        for i in 0..MOST + 2 {
            save_in(folder.path(), &party(&format!("AAAA{i:02}"), i as f64));
        }
        let all = all_in(folder.path());
        assert_eq!(all.len(), MOST);
        assert_eq!(all[0].code, format!("AAAA{:02}", MOST + 1));
        assert_eq!(all.last().unwrap().code, "AAAA02");
    }

    #[test]
    fn older_messages_stay() {
        let mut party = party("ABC234", 0.0);
        party.take_in(&[], &[message(1), message(2)]);
        party.take_in(&[], &[message(2), message(3)]);
        let ids: Vec<u64> = party.chat.iter().map(|m| m.id).collect();
        assert_eq!(ids, [1, 2, 3]);
        party.take_in(&[], &[]);
        assert_eq!(party.chat.len(), 3);
    }

    #[test]
    fn a_room_closes_after_a_week() {
        assert!(party("ABC234", now_ms() - 1000.0).is_open());
        assert!(!party("ABC234", now_ms() - ROOM_STAYS_MS - 1000.0).is_open());
        let mut ended = party("ABC234", now_ms());
        ended.state = State::Closed;
        assert!(!ended.is_open());
    }

    #[test]
    fn reads_the_released_apps_party() {
        let json = r#"{"code":"ABC234","inviteToken":"t","hosted":false,"firstJoinedAt":1,
            "lastSeenAt":1797978366821,"state":"closed","source":{"kind":"url","url":"https://x/a.mp4",
            "title":"Charade (1963)","about":{"type":"movie","id":"tt0056923"}},"positionSec":61.5,
            "people":[{"id":"a","name":"Sam"}],"chat":[]}"#;
        let party: Party = serde_json::from_str(json).unwrap();
        assert_eq!(
            party.source.as_ref().unwrap().movie_name(),
            "Charade (1963)"
        );
        assert!(party.needs_rights());
        assert_eq!(party.others(), ["Sam"]);
    }
}
