//! The room's messages, as in `shared/src/protocol.ts` and `shared/src/playback.ts`.
//! Only what the test player uses is typed; anything else the room sends is skipped.

use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 5;
pub const MAX_NAME_LENGTH: usize = 32;
pub const MAX_CHAT_LENGTH: usize = 500;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Source {
    Url {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Torrent {
        magnet: String,
        info_hash: String,
        file_index: u32,
        file_name: String,
        file_size: u64,
    },
    #[serde(rename_all = "camelCase")]
    File {
        file_name: String,
        file_size: u64,
        duration_sec: Option<f64>,
    },
}

impl Source {
    pub fn title(&self) -> &str {
        match self {
            Source::Url { url, title } => title
                .as_deref()
                .unwrap_or_else(|| url.rsplit('/').next().unwrap_or(url)),
            Source::Torrent { file_name, .. } | Source::File { file_name, .. } => file_name,
        }
    }

    /// Whether both are the same movie: a file's length may be filled in later.
    pub fn same(&self, other: &Source) -> bool {
        match (self, other) {
            (Source::Url { url: a, .. }, Source::Url { url: b, .. }) => a == b,
            (
                Source::Torrent {
                    info_hash: a,
                    file_index: i,
                    ..
                },
                Source::Torrent {
                    info_hash: b,
                    file_index: j,
                    ..
                },
            ) => a == b && i == j,
            (
                Source::File {
                    file_name: a,
                    file_size: i,
                    ..
                },
                Source::File {
                    file_name: b,
                    file_size: j,
                    ..
                },
            ) => a == b && i == j,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Idle,
    Playing,
    Paused,
    Waiting,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastAction {
    pub kind: String,
}

/// The room's one playback state. Positions are true at `updated_at` on the room's clock.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playback {
    pub status: Status,
    pub position_sec: f64,
    pub updated_at: f64,
    pub version: u64,
    pub source: Option<Source>,
    pub last_action: Option<LastAction>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: String,
    pub name: String,
    pub is_host: bool,
    pub connected: bool,
    pub buffering: bool,
    #[serde(default)]
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: u64,
    pub member_id: String,
    pub name: String,
    pub text: String,
    pub movie_time_sec: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberCopy {
    pub own: bool,
    pub duration_sec: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ClientMessage {
    Join {
        invite_token: String,
        member_id: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        host_key: Option<String>,
        protocol_version: u32,
    },
    Ping {
        client_time: f64,
    },
    Play {
        position_sec: f64,
        base_version: u64,
    },
    Pause {
        position_sec: f64,
        base_version: u64,
    },
    Seek {
        position_sec: f64,
        base_version: u64,
    },
    Buffering {
        is_buffering: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        failed: bool,
    },
    SkipWaiting,
    Chat {
        text: String,
    },
    SetSource {
        source: Source,
        rights_confirmed: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        position_sec: Option<f64>,
    },
    Copy {
        copy: Option<MemberCopy>,
    },
    Leave,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ServerMessage {
    Hello {
        protocol_version: u32,
    },
    Joined {
        member_id: String,
        is_host: bool,
        playback: Playback,
        members: Vec<Member>,
        chat: Vec<ChatMessage>,
    },
    State {
        playback: Playback,
    },
    Members {
        members: Vec<Member>,
    },
    Chat {
        message: ChatMessage,
    },
    Pong {
        client_time: f64,
        server_time: f64,
    },
    Closed {
        reason: String,
    },
    Error {
        message: String,
    },
    #[serde(other)]
    Other,
}

/// What `POST /api/rooms` answers.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedRoom {
    pub code: String,
    pub invite_token: String,
    pub host_key: String,
}

/// Splits an invite link into its room code and token: `https://…/r/CODE#t=TOKEN`, or the same
/// with `backrow://`. The link's host is ignored; the player only talks to its own server.
pub fn parse_invite(link: &str) -> Option<(String, String)> {
    let (path, token) = link.trim().split_once("#t=")?;
    let code = path.rsplit_once("/r/").map_or_else(
        || path.strip_prefix("backrow://r/").unwrap_or(""),
        |(_, code)| code,
    );
    let valid_code = code.len() == 6
        && code
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase());
    let valid_token = !token.is_empty()
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    (valid_code && valid_token).then(|| (code.to_string(), token.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_room_sends() {
        let raw = r#"{"type":"joined","memberId":"abcdefgh","isHost":true,
            "playback":{"status":"idle","positionSec":0,"updatedAt":1,"version":2,
              "source":{"kind":"file","fileName":"a.mkv","fileSize":5,"durationSec":null},
              "lastAction":{"kind":"source","memberId":"abcdefgh","name":"N","positionSec":0}},
            "members":[{"id":"abcdefgh","name":"N","isHost":true,"connected":true,"buffering":false,"stats":null}],
            "chat":[],"settings":{"waitForBuffering":true},"subtitles":[],"subtitlePick":null,"subtitleShift":null}"#;
        let ServerMessage::Joined {
            playback, members, ..
        } = serde_json::from_str(raw).unwrap()
        else {
            panic!("not joined");
        };
        assert_eq!(playback.source.unwrap().title(), "a.mkv");
        assert!(!members[0].failed);
        assert_eq!(
            serde_json::from_str::<ServerMessage>(r#"{"type":"subtitles","subtitles":[]}"#)
                .unwrap(),
            ServerMessage::Other
        );
    }

    #[test]
    fn writes_what_the_room_expects() {
        let json = |m: &ClientMessage| serde_json::to_string(m).unwrap();
        assert_eq!(
            json(&ClientMessage::Play {
                position_sec: 1.5,
                base_version: 3
            }),
            r#"{"type":"play","positionSec":1.5,"baseVersion":3}"#
        );
        assert_eq!(
            json(&ClientMessage::Buffering {
                is_buffering: true,
                failed: false
            }),
            r#"{"type":"buffering","isBuffering":true}"#
        );
        let source = Source::File {
            file_name: "a.mkv".into(),
            file_size: 5,
            duration_sec: Some(2.0),
        };
        assert_eq!(
            json(&ClientMessage::SetSource {
                source,
                rights_confirmed: true,
                position_sec: None
            }),
            r#"{"type":"setSource","source":{"kind":"file","fileName":"a.mkv","fileSize":5,"durationSec":2.0},"rightsConfirmed":true}"#
        );
    }

    #[test]
    fn invite_links() {
        let ok = Some(("ABC234".to_string(), "to_k-en".to_string()));
        assert_eq!(parse_invite("https://x.dev/r/ABC234#t=to_k-en"), ok);
        assert_eq!(parse_invite(" backrow://r/ABC234#t=to_k-en "), ok);
        assert_eq!(parse_invite("https://x.dev/r/abc#t=x"), None);
        assert_eq!(parse_invite("https://x.dev/r/ABC234"), None);
    }

    /// The room acts by itself too, and then says no name.
    #[test]
    fn reads_a_wait() {
        let state = r#"{"type":"state","playback":{"status":"waiting","positionSec":21.5,
            "updatedAt":1797978366821,"version":9,"source":null,"lastAction":
            {"kind":"wait","memberId":null,"name":null,"positionSec":21.5}}}"#;
        let message: ServerMessage = serde_json::from_str(state).unwrap();
        let ServerMessage::State { playback } = message else {
            panic!("not a state")
        };
        assert_eq!(playback.status, Status::Waiting);
        assert_eq!(playback.last_action.unwrap().kind, "wait");
    }
}
