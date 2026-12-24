//! The room: `Party.kt`.

use crate::app::Glue;
use crate::engine::Command as Do;
use crate::protocol::{Status, spaced};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct Party {
    /// Asking the room server for a room or a code.
    entering: bool,
    room: Option<Room>,
}

#[derive(Serialize)]
struct Room {
    /// The digits friends type, once the room server gave them.
    code: Option<String>,
    online: bool,
    host: bool,
    people: Vec<Person>,
    /// Stopped, and goes on once everyone has pressed play.
    asks_everyone: bool,
    /// The room waits for someone's copy.
    waiting: bool,
    /// How far this phone is from the room, in milliseconds, while playing.
    drift_ms: Option<i64>,
}

#[derive(Serialize)]
struct Person {
    name: String,
    me: bool,
    host: bool,
    /// Pressed play since the movie stopped.
    ready: bool,
    /// Why the room waits for them, if it does.
    trouble: Option<&'static str>,
}

pub fn shows(app: &Glue) -> Party {
    let s = &app.s;
    Party {
        entering: s.opening_room || s.finding_party,
        room: s.room.as_ref().map(|room| Room {
            code: room.invite_code.as_deref().map(spaced),
            online: room.online,
            host: room.is_host,
            people: (room.members.iter())
                .map(|member| Person {
                    name: member.name.clone(),
                    me: member.id == room.member_id,
                    host: member.is_host,
                    ready: member.ready == Some(true),
                    trouble: if !member.connected {
                        Some("reconnecting")
                    } else if member.failed {
                        Some("can't play it")
                    } else if member.buffering {
                        Some("loading")
                    } else {
                        None
                    },
                })
                .collect(),
            asks_everyone: room.asks_everyone(),
            waiting: (room.playback.as_ref()).is_some_and(|p| p.status == Status::Waiting),
            drift_ms: s.drift.map(|drift| (drift * 1000.0).round() as i64),
        }),
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    /// Opens a room, which this person hosts.
    Start { name: String },
    /// Goes into the room of an invite code or link.
    Join { name: String, invite: String },
}

pub fn take(app: &mut Glue, command: Command) {
    match command {
        Command::Start { name } => {
            app.set_name(&name);
            app.send(Do::StartRoom { name: app.name() });
        }
        Command::Join { name, invite } => {
            app.set_name(&name);
            app.send(Do::JoinRoom {
                name: app.name(),
                invite,
            });
        }
    }
}
