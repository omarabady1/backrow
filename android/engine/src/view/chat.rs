//! What people said in the room: `Chat.kt`. It's an area of its own, as it's long and seldom changes.

use crate::app::Glue;
use crate::engine::Command as Do;
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct Chat<'a> {
    said: Vec<Said<'a>>,
}

#[derive(Serialize)]
struct Said<'a> {
    id: u64,
    /// The id of who wrote it, who may be gone since.
    who: &'a str,
    name: &'a str,
    text: &'a str,
    /// The movie's time when it was sent.
    at: f64,
}

pub fn shows(app: &Glue) -> Chat<'_> {
    let room = app.s.room.as_ref();
    let said = room.map_or(&[][..], |room| &room.chat).iter();
    Chat {
        said: said
            .map(|message| Said {
                id: message.id,
                who: &message.member_id,
                name: &message.name,
                text: &message.text,
                at: message.movie_time_sec,
            })
            .collect(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    Send { text: String },
}

pub fn take(app: &mut Glue, command: Command) {
    match command {
        Command::Send { text } => app.send(Do::Chat(text)),
    }
}
