//! The room, as the phone's screens show it, and what the person does there.

use crate::engine::{self, RoomView};
use crate::protocol::{ChatMessage, Member, Source, Status, spaced};
use crate::sync::format_time;
use serde::{Deserialize, Serialize};

/// What the person did. Kotlin sends these as JSON.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    Start {
        name: String,
    },
    /// Goes into the room of an invite code or link.
    Join {
        name: String,
        invite: String,
    },
    Leave,
    /// Takes back having pressed play while the others weren't ready yet.
    NotReady,
    Chat {
        text: String,
    },
    /// Back to the start, for everyone.
    Stop,
    Remove {
        id: String,
    },
    /// The host's.
    End,
    /// The person has read how the party ended.
    ForgetClosed,
}

impl From<Command> for engine::Command {
    fn from(command: Command) -> Self {
        match command {
            Command::Start { name } => Self::StartRoom { name },
            Command::Join { name, invite } => Self::JoinRoom { name, invite },
            Command::Leave => Self::LeaveRoom,
            Command::NotReady => Self::NotReady,
            Command::Chat { text } => Self::Chat(text),
            Command::Stop => Self::Stop,
            Command::Remove { id } => Self::Remove(id),
            Command::End => Self::EndRoom,
            Command::ForgetClosed => Self::ForgetClosed,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Party {
    /// Asking the room server for a room, or which one a code is for.
    pub entering: bool,
    pub room: Option<Room>,
    pub closed: Option<Closed>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Room {
    /// Tells this room from the next.
    pub id: String,
    /// The digits friends type, once the room server gave them.
    pub code: Option<String>,
    pub online: bool,
    pub host: bool,
    pub people: Vec<Person>,
    /// Stopped, and goes on once everyone has pressed play.
    pub asks_everyone: bool,
    /// The room waits for someone's copy.
    pub waiting: bool,
    pub can_remove: bool,
    pub deed: Option<Deed>,
    /// How far this phone is from the room, in milliseconds, while playing.
    pub drift_ms: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub me: bool,
    pub host: bool,
    /// Connected; the room keeps the seat of someone who was cut off for a while.
    pub here: bool,
    /// Pressed play since the movie stopped.
    pub ready: bool,
    /// How they're doing, in a word or two.
    pub state: String,
    /// The room waits for them.
    pub holds_up: bool,
    /// How their download is doing, or whose copy they watch.
    pub detail: Option<String>,
}

/// What was last done to the movie, and by whom.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Deed {
    /// Goes up with each.
    pub number: u64,
    /// "Paused by Sam"
    pub line: String,
    /// It's still so, as with a pause. Others are only news for a moment.
    pub lasts: bool,
}

/// How a party ended for this person.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Closed {
    /// As the room says it: ended, kicked, full, badInvite, replaced or gone.
    pub reason: String,
    pub movie: Option<String>,
    pub people: usize,
    pub messages: usize,
}

/// A chat message. The chat goes to Kotlin by itself, as it's long and seldom changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Said {
    pub id: u64,
    /// The `Person::id` of who wrote it, who may be gone since.
    pub who: String,
    pub name: String,
    pub text: String,
    /// The movie's time when it was sent.
    pub at: f64,
}

pub fn view(s: &engine::Snapshot) -> Party {
    Party {
        entering: s.opening_room || s.finding_party,
        room: s.room.as_ref().map(|room| Room::of(room, s.drift)),
        closed: s.closed.as_ref().map(|closed| Closed {
            reason: closed.reason.clone(),
            movie: closed.source.as_ref().map(Source::movie_name),
            people: closed.people,
            messages: closed.messages,
        }),
    }
}

pub fn chat(s: &engine::Snapshot) -> Vec<Said> {
    let chat = s.room.as_ref().map_or(&[][..], |room| &room.chat);
    chat.iter().map(Said::of).collect()
}

impl Said {
    fn of(message: &ChatMessage) -> Said {
        Said {
            id: message.id,
            who: message.member_id.clone(),
            name: message.name.clone(),
            text: message.text.clone(),
            at: message.movie_time_sec,
        }
    }
}

impl Room {
    fn of(room: &RoomView, drift: Option<f64>) -> Room {
        let status = room.playback.as_ref().map(|playback| playback.status);
        Room {
            id: room.code.clone(),
            code: room.invite_code.as_deref().map(spaced),
            online: room.online,
            host: room.is_host,
            people: room.members.iter().map(|m| person(room, m)).collect(),
            asks_everyone: room.asks_everyone(),
            waiting: status == Some(Status::Waiting),
            can_remove: room.can_remove(),
            deed: deed(room),
            drift_ms: drift.map(|drift| (drift * 1000.0).round() as i64),
        }
    }
}

fn person(room: &RoomView, member: &Member) -> Person {
    let (state, holds_up) = state(room, member);
    let detail = match (member.stats, member.copy) {
        (Some(stats), _) => Some(format!(
            "{:.1} Mbps · {} sharing",
            stats.download_bps * 8.0 / 1e6,
            stats.peers
        )),
        (None, Some(copy)) if copy.own && !own_files(room) => {
            Some("Watching their own copy".into())
        }
        _ => None,
    };
    Person {
        id: member.id.clone(),
        name: member.name.clone(),
        me: member.id == room.member_id,
        host: member.is_host,
        here: member.connected,
        ready: member.connected && member.ready == Some(true),
        state,
        holds_up,
        detail,
    }
}

/// The movie is a file of the host's, so everyone opens their own.
fn own_files(room: &RoomView) -> bool {
    let source = room.playback.as_ref().and_then(|p| p.source.as_ref());
    matches!(source, Some(Source::File { .. }))
}

/// How someone is doing, and whether that holds the room up: `member_state` in the Windows
/// app's `people_view.rs`.
fn state(room: &RoomView, member: &Member) -> (String, bool) {
    if !member.connected {
        return ("Cut off".into(), member.ready.is_some());
    }
    let percent = member
        .stats
        .filter(|stats| stats.progress < 1.0)
        .map(|stats| format!("{:.0}%", (stats.progress * 100.0).floor()));
    let holds_up = if member.failed {
        Some("Can't play it")
    } else if member.buffering && member.copy.is_none() && own_files(room) {
        Some("Picking a copy")
    } else if member.buffering {
        Some("Catching up")
    } else {
        None
    };
    if let Some(word) = holds_up {
        let percent = percent.map_or(String::new(), |percent| format!(", {percent}"));
        return (format!("{word}{percent}"), true);
    }
    let paused_it = room.playback.as_ref().is_some_and(|playback| {
        let last = playback.last_action.as_ref();
        playback.status == Status::Paused
            && last.is_some_and(|last| {
                last.kind == "pause" && last.name.as_deref() == Some(&member.name)
            })
    });
    let word = if member.ready == Some(true) {
        "Ready".into()
    } else if member.outdated {
        "Old version".into()
    } else if paused_it {
        "Paused it".into()
    } else if let Some(percent) = percent {
        format!("{percent} here")
    } else if room.playback.as_ref().is_none_or(|p| p.source.is_none()) {
        "Here".into()
    } else {
        "Watching".into()
    };
    (word, false)
}

/// Who did what to the movie, in the words of `done_by` in the Windows app's `player.rs`.
fn deed(room: &RoomView) -> Option<Deed> {
    let playback = room.playback.as_ref()?;
    let action = playback.last_action.as_ref()?;
    // Set apart, so that an Arabic name at the start doesn't turn the English line around.
    let who = format!(
        "\u{2068}{}\u{2069}",
        action.name.as_deref().unwrap_or("someone")
    );
    let at = format_time(action.position_sec);
    let is_paused = playback.status == Status::Paused;
    let line = match action.kind.as_str() {
        "wait" if is_paused => {
            // Once they're back or out, it's a pause like any other.
            let gone = |m: &Member| !m.connected && action.name.as_ref() == Some(&m.name);
            match room.members.iter().any(gone) {
                true => format!("{who} lost connection"),
                false => "Paused".into(),
            }
        }
        "play" if room.waits_for_all() => "Everyone's ready".into(),
        "play" => format!("Played by {who}"),
        "pause" => format!("Paused by {who}"),
        "seek" => format!("Skipped to {at} by {who}"),
        "stop" => format!("Stopped by {who}"),
        "source" => format!("New movie from {who}"),
        "resume" => "Everyone's caught up".into(),
        "empty" => format!("Paused at {at} when everyone left"),
        // The room says itself who it waits for.
        _ => return None,
    };
    Some(Deed {
        number: playback.version,
        line,
        lasts: room.asks_everyone() || (action.kind == "pause" && is_paused),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_kotlin_sends() {
        let read = |json| serde_json::from_str::<Command>(json).unwrap();
        assert_eq!(read(r#"{"do":"notReady"}"#), Command::NotReady);
        assert_eq!(read(r#"{"do":"remove","id":"a1"}"#), Command::Remove { id: "a1".into() });
    }

    fn party(status: &str, action: &str, members: &str) -> RoomView {
        let playback = format!(
            r#"{{"status":"{status}","positionSec":61,"updatedAt":0,"version":7,
            "source":{{"kind":"file","fileName":"Dune.mkv","fileSize":1,"durationSec":null}},
            "lastAction":{{"kind":"{action}","name":"Sam","positionSec":61}}}}"#
        );
        RoomView {
            member_id: "me".into(),
            members: serde_json::from_str(members).unwrap(),
            playback: Some(serde_json::from_str(&playback).unwrap()),
            ..RoomView::default()
        }
    }

    #[test]
    fn says_how_everyone_is_doing() {
        let room = party(
            "paused",
            "pause",
            r#"[{"id":"h","name":"Sam","isHost":true,"connected":true,"buffering":false,"ready":false},
            {"id":"me","name":"Omar","isHost":false,"connected":true,"buffering":false,"ready":true},
            {"id":"c","name":"Lina","isHost":false,"connected":true,"buffering":true,"ready":false},
            {"id":"d","name":"Zed","isHost":false,"connected":false,"buffering":false,"ready":false}]"#,
        );
        let view = Room::of(&room, None);
        let states: Vec<_> = (view.people.iter().map(|p| (p.state.as_str(), p.holds_up))).collect();
        let expected = [
            ("Paused it", false),
            ("Ready", false),
            ("Picking a copy", true),
            ("Cut off", true),
        ];
        assert_eq!(states, expected);
        assert!(view.asks_everyone && !view.can_remove);
        let deed = view.deed.unwrap();
        assert_eq!((deed.number, deed.lasts), (7, true));
        assert_eq!(deed.line, "Paused by \u{2068}Sam\u{2069}");
    }

    #[test]
    fn anyone_can_remove_while_the_host_is_cut_off() {
        let members = r#"[{"id":"h","name":"Sam","isHost":true,"connected":false,"buffering":false,"ready":false},
            {"id":"me","name":"Omar","isHost":false,"connected":true,"buffering":false,"ready":false}]"#;
        let view = Room::of(&party("paused", "wait", members), None);
        assert!(view.can_remove);
        assert_eq!(
            view.deed.unwrap().line,
            "\u{2068}Sam\u{2069} lost connection"
        );
    }

    #[test]
    fn a_pause_alone_asks_nobody() {
        let members = r#"[{"id":"me","name":"Omar","isHost":true,"connected":true,"buffering":false,"ready":false}]"#;
        let view = Room::of(&party("paused", "pause", members), None);
        assert!(!view.asks_everyone && view.can_remove);
    }
}
