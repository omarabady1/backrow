//! The room: `Party.kt`.

use crate::app::{Glue, Invited};
use crate::engine::{Command as Do, RoomView};
use crate::protocol::{self, Member, Source, Status, spaced};
use crate::server;
use crate::sync::format_time;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    /// Opens a room, which this person hosts.
    Start {
        name: String,
    },
    /// Goes into the room of an invite code or link.
    Join {
        name: String,
        invite: String,
    },
    /// An invite link was opened outside the app, from the website.
    Invited {
        link: String,
    },
    /// An invite link was pasted on the ticket.
    PasteLink {
        link: String,
    },
    /// Leaves the friends here for the party of that link.
    JoinInvited,
    ForgetInvited,
    /// Takes back having pressed play while the others weren't ready yet.
    NotReady,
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

pub fn take(app: &mut Glue, command: Command) {
    match command {
        Command::Start { name } => {
            app.set_name(&name);
            app.send(Do::StartRoom { name: app.name() });
        }
        Command::Join { name, invite } => {
            app.set_name(&name);
            // As it's on the ticket: the engine lets nobody in without one.
            let invite = on_ticket(invite, app.invited.as_ref());
            app.send(Do::JoinRoom { name, invite });
        }
        Command::Invited { link } => {
            app.invited = None;
            match invited(app.s.room.as_ref(), &link) {
                Invitation::IsHere => {}
                Invitation::Joins => join(app, link),
                Invitation::Asks => {
                    app.invited = Some(Invited {
                        link,
                        asks: true,
                        code: None,
                        has_no_code: false,
                    });
                }
            }
        }
        Command::PasteLink { link } => app.put_on_ticket(link),
        Command::JoinInvited => {
            if let Some(Invited { link, .. }) = app.invited.take() {
                join(app, link);
            }
        }
        Command::ForgetInvited => app.invited = None,
        Command::NotReady => app.send(Do::NotReady),
        Command::Stop => app.send(Do::Stop),
        Command::Remove { id } => app.send(Do::Remove(id)),
        Command::End => app.send(Do::EndRoom),
        Command::ForgetClosed => app.send(Do::ForgetClosed),
    }
}

/// Goes to the party of a link. Someone without a name leaves the room they're in, and gets the
/// ticket to write it on.
fn join(app: &mut Glue, link: String) {
    let name = app.name();
    if name.trim().is_empty() {
        if app.s.room.is_some() {
            app.leave();
        }
        app.put_on_ticket(link);
    } else {
        app.send(Do::JoinRoom { name, invite: link });
    }
}

/// What gets someone in who has this on the ticket. For the code of an invite link, that's the link
/// itself: it says which room it is, and the room server needn't be asked.
fn on_ticket(typed: String, invited: Option<&Invited>) -> String {
    let Some(invited) = invited.filter(|invited| !invited.asks) else {
        return typed;
    };
    let digits = protocol::code_digits(&typed).filter(|digits| !digits.is_empty());
    if typed.trim().is_empty() || (digits.is_some() && digits == invited.code) {
        invited.link.clone()
    } else {
        typed
    }
}

/// What an invite link does that was opened outside the app.
#[derive(Debug, PartialEq)]
enum Invitation {
    /// It's for the room that's open.
    IsHere,
    Joins,
    /// There are friends here, whom it would leave.
    Asks,
}

fn invited(room: Option<&RoomView>, link: &str) -> Invitation {
    let Some(room) = room else {
        return Invitation::Joins;
    };
    if let Ok(protocol::Invited::Link(invite)) = protocol::Invited::parse(link)
        && invite.code == room.code
    {
        return Invitation::IsHere;
    }
    // Watching alone is a room as well, and leaving that one is nothing to ask about.
    if !room.is_host || room.members.len() > 1 || !room.chat.is_empty() {
        Invitation::Asks
    } else {
        Invitation::Joins
    }
}

#[derive(Debug, Serialize)]
pub struct Party {
    /// The person's name for friends, as they last gave it.
    name: String,
    /// Asking the room server for a room, or which one a code is for.
    entering: bool,
    room: Option<Room>,
    closed: Option<Closed>,
    invited: Option<Invited>,
}

#[derive(Debug, Serialize)]
struct Room {
    /// Tells this room from the next.
    id: String,
    /// The digits friends type, once the room server gave them.
    code: Option<String>,
    /// The room server gave none, so there's only the link.
    has_no_code: bool,
    /// The invite link, which opens the room on BackRow's website or in the app on a PC.
    link: String,
    online: bool,
    host: bool,
    people: Vec<Person>,
    /// Stopped, and goes on once everyone has pressed play.
    asks_everyone: bool,
    /// The movie waits, and goes on by itself.
    waits: Option<Waits>,
    can_remove: bool,
    deed: Option<Deed>,
    /// How far this phone is from the room, in milliseconds, while playing.
    drift_ms: Option<i64>,
}

/// Who the movie waits for, and why.
#[derive(Debug, PartialEq, Serialize)]
struct Waits {
    title: String,
    why: &'static str,
    /// The id of someone who may not come back, to go on without.
    remove: Option<String>,
}

#[derive(Debug, Serialize)]
struct Person {
    id: String,
    name: String,
    me: bool,
    host: bool,
    /// Connected; the room keeps the seat of someone who was cut off for a while.
    here: bool,
    /// Pressed play since the movie stopped.
    ready: bool,
    /// How they're doing, in a word or two.
    state: String,
    /// The room waits for them.
    holds_up: bool,
    /// How their download is doing, or whose copy they watch.
    detail: Option<String>,
}

/// What was last done to the movie, and by whom.
#[derive(Debug, Serialize)]
struct Deed {
    /// Goes up with each.
    number: u64,
    /// "Paused by Sam"
    line: String,
    /// It's still so, as with a pause. Others are only news for a moment.
    lasts: bool,
}

/// How a party ended for this person.
#[derive(Debug, Serialize)]
struct Closed {
    /// As the room says it: ended, kicked, full, badInvite, replaced or gone.
    reason: String,
    movie: Option<String>,
    people: usize,
    messages: usize,
}

pub fn shows(app: &Glue) -> Party {
    let s = &app.s;
    Party {
        name: app.name(),
        entering: s.opening_room || s.finding_party,
        room: s.room.as_ref().map(|room| Room::of(room, s.drift)),
        closed: s.closed.as_ref().map(|closed| Closed {
            reason: closed.reason.clone(),
            movie: closed.source.as_ref().map(Source::movie_name),
            people: closed.people,
            messages: closed.messages,
        }),
        // The ticket comes once the room they were in is gone.
        invited: (app.invited.clone()).filter(|invited| invited.asks || s.room.is_none()),
    }
}

impl Room {
    fn of(room: &RoomView, drift: Option<f64>) -> Room {
        Room {
            id: room.code.clone(),
            code: room.invite_code.as_deref().map(spaced),
            has_no_code: room.has_no_code,
            link: format!(
                "{}/r/{}#t={}",
                server::address(),
                room.code,
                room.invite_token
            ),
            online: room.online,
            host: room.is_host,
            people: room.members.iter().map(|m| person(room, m)).collect(),
            asks_everyone: room.asks_everyone(),
            waits: waits(room),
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

/// In the words of `waiting_for` in the Windows app's `player.rs`.
fn waits(room: &RoomView) -> Option<Waits> {
    let playback = room.playback.as_ref()?;
    if !room.online {
        // Alone, the movie needs no room to go on.
        return (room.members.len() > 1 && playback.source.is_some()).then(|| Waits {
            title: "Connecting again".into(),
            why: "The connection dropped. The movie waits for you.",
            remove: None,
        });
    }
    if playback.status != Status::Waiting {
        return None;
    }
    let names = |holds: fn(&Member) -> bool| -> Vec<String> {
        let held = room.members.iter().filter(|m| holds(m));
        held.map(|m| match m.id == room.member_id {
            true => "you".into(),
            false => format!("\u{2068}{}\u{2069}", m.name),
        })
        .collect()
    };
    let gone = names(|m| !m.connected);
    let broken = names(|m| m.connected && m.failed);
    let (who, why) = if !gone.is_empty() {
        let why = "The connection dropped. The movie goes on once they're back.";
        (gone, why)
    } else if !broken.is_empty() {
        let why = "The movie doesn't play there yet. It goes on for everyone once it does.";
        (broken, why)
    } else {
        let slow = names(|m| m.buffering);
        // "Waiting for you" would sound as if there's something to do.
        if slow == ["you"] {
            return Some(Waits {
                title: "Getting the movie ready".into(),
                why: match room.members.len() {
                    1 => "It goes on by itself.",
                    _ => "Everyone waits for this phone. The movie goes on by itself.",
                },
                remove: None,
            });
        }
        (slow, "The movie goes on by itself once everyone is ready.")
    };
    let stuck = (room.members.iter())
        .find(|m| (!m.connected || m.failed) && m.id != room.member_id)
        .filter(|_| room.can_remove());
    Some(Waits {
        title: match who.as_slice() {
            [] => "Waiting for everyone".into(),
            who => format!("Waiting for {}", who.join(", ")),
        },
        why,
        remove: stuck.map(|m| m.id.clone()),
    })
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
        assert_eq!(
            read(r#"{"do":"remove","id":"a1"}"#),
            Command::Remove { id: "a1".into() }
        );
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
    fn an_opened_invite_asks_before_leaving_friends() {
        let link = "backrow://r/ABC234#t=token";
        assert_eq!(invited(None, link), Invitation::Joins);
        let mut room = RoomView {
            code: "ZZZ999".into(),
            is_host: true,
            ..RoomView::default()
        };
        assert_eq!(invited(Some(&room), link), Invitation::Joins);
        room.is_host = false;
        assert_eq!(invited(Some(&room), link), Invitation::Asks);
        room.code = "ABC234".into();
        assert_eq!(invited(Some(&room), link), Invitation::IsHere);
    }

    #[test]
    fn a_links_code_on_the_ticket_is_as_good_as_the_link() {
        let link = "backrow://r/ABC234#t=token";
        let mut invited = Invited {
            link: link.into(),
            asks: false,
            code: Some("48217390".into()),
            has_no_code: false,
        };
        assert_eq!(on_ticket("4821 7390".into(), Some(&invited)), link);
        assert_eq!(on_ticket("1111 2222".into(), Some(&invited)), "1111 2222");
        assert_eq!(on_ticket("4821 7390".into(), None), "4821 7390");
        // The code hasn't come yet, or there is none.
        invited.code = None;
        assert_eq!(on_ticket(" ".into(), Some(&invited)), link);
        assert_eq!(on_ticket("nonsense".into(), Some(&invited)), "nonsense");
    }

    #[test]
    fn says_who_the_movie_waits_for() {
        let members = |sam: &str| {
            let me = r#"{"id":"me","name":"Omar","isHost":true,"connected":true,"buffering":true,"ready":false}"#;
            format!(r#"[{me},{{"id":"s","name":"Sam","isHost":false,{sam},"ready":false}}]"#)
        };
        let mut room = party(
            "waiting",
            "wait",
            &members(r#""connected":true,"buffering":true"#),
        );
        room.online = true;
        let all = waits(&room).unwrap();
        assert_eq!(all.title, "Waiting for you, \u{2068}Sam\u{2069}");
        assert_eq!(all.remove, None);
        room.members[1].buffering = false;
        assert_eq!(waits(&room).unwrap().title, "Getting the movie ready");
        let mut room = party(
            "waiting",
            "wait",
            &members(r#""connected":false,"buffering":false"#),
        );
        (room.online, room.is_host) = (true, true);
        let gone = waits(&room).unwrap();
        assert_eq!(gone.title, "Waiting for \u{2068}Sam\u{2069}");
        assert_eq!(gone.remove.as_deref(), Some("s"));
        room.online = false;
        assert_eq!(waits(&room).unwrap().title, "Connecting again");
        room.members.truncate(1);
        assert_eq!(waits(&room), None);
    }

    #[test]
    fn a_pause_alone_asks_nobody() {
        let members = r#"[{"id":"me","name":"Omar","isHost":true,"connected":true,"buffering":false,"ready":false}]"#;
        let view = Room::of(&party("paused", "pause", members), None);
        assert!(!view.asks_everyone);
    }
}
