//! The room's messages, as in `shared/src/protocol.ts` and `shared/src/playback.ts`.
//! Only what this app uses is typed; anything else the room sends is skipped.

use crate::subtitles::{Choice, Language};
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 5;
pub const MAX_NAME_LENGTH: usize = 32;
pub const MAX_CHAT_LENGTH: usize = 500;
/// The room takes no subtitle file longer than this.
pub const MAX_SUBTITLE_CHARS: usize = 512 * 1024;

pub fn is_video_ending(end: &str) -> bool {
    crate::torrents::VIDEO_EXTENSIONS.contains(&end.to_lowercase().as_str())
}

/// The movie or episode a source is, as addons know it. Friends' apps find subtitles by it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TitleRef {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Source {
    Url {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<TitleRef>,
    },
    #[serde(rename_all = "camelCase")]
    Torrent {
        magnet: String,
        info_hash: String,
        file_index: u32,
        file_name: String,
        file_size: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<TitleRef>,
    },
    #[serde(rename_all = "camelCase")]
    File {
        file_name: String,
        file_size: u64,
        duration_sec: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<TitleRef>,
    },
}

impl Source {
    pub fn title(&self) -> &str {
        match self {
            Source::Url { url, title, .. } => title
                .as_deref()
                .unwrap_or_else(|| url.rsplit('/').next().unwrap_or(url)),
            Source::Torrent { file_name, .. } | Source::File { file_name, .. } => file_name,
        }
    }

    /// What it is, when it was picked while browsing.
    pub fn about(&self) -> Option<&TitleRef> {
        match self {
            Source::Url { about, .. }
            | Source::Torrent { about, .. }
            | Source::File { about, .. } => about.as_ref(),
        }
    }

    /// The title for people to read: "Dune.Part.Two.2024.mkv" is "Dune Part Two 2024".
    pub fn movie_name(&self) -> String {
        if let Source::Url {
            title: Some(title), ..
        } = self
        {
            return title.clone();
        }
        let name = self.title();
        let name = match name.rsplit_once('.') {
            Some((start, end)) if is_video_ending(end) => start,
            _ => name,
        };
        name.replace(['_', '.'], " ")
    }

    /// A name for it that stays the same whoever plays it.
    pub fn key(&self) -> String {
        match self {
            Source::Url { url, .. } => format!("u:{url}"),
            Source::Torrent {
                info_hash,
                file_index,
                ..
            } => format!("{info_hash}/{file_index}"),
            Source::File {
                file_name,
                file_size,
                ..
            } => format!("f:{file_size}:{file_name}"),
        }
    }

    /// Whether both are the same movie: a file's length may be filled in later.
    pub fn same(&self, other: &Source) -> bool {
        self.key() == other.key()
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
    /// Who did it; None when the room did.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub position_sec: f64,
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
    /// Their app is older than the room server.
    #[serde(default)]
    pub outdated: bool,
    #[serde(default)]
    pub stats: Option<MemberStats>,
    #[serde(default)]
    pub copy: Option<MemberCopy>,
}

/// How someone's download is doing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberStats {
    pub download_bps: f64,
    pub upload_bps: f64,
    /// 0 to 1.
    pub progress: f64,
    pub peers: u32,
    pub buffered_sec: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomSettings {
    /// Everyone pauses while someone is loading.
    pub wait_for_buffering: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: u64,
    pub member_id: String,
    pub name: String,
    pub text: String,
    pub movie_time_sec: f64,
    #[serde(default)]
    pub sent_at: f64,
}

/// Which copy of the movie someone watches.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberCopy {
    pub own: bool,
    pub duration_sec: Option<f64>,
}

/// Subtitles the host turned on: a track inside the movie file, or a file shared in the room.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SubtitlePick {
    Off,
    File { stream: u32 },
    Shared { id: String },
}

impl SubtitlePick {
    pub fn of(choice: &Choice) -> SubtitlePick {
        match choice {
            Choice::Off => SubtitlePick::Off,
            Choice::File { stream } => SubtitlePick::File { stream: *stream },
            Choice::Online { id, .. } => SubtitlePick::Shared { id: id.clone() },
        }
    }

    /// None while the picked file isn't shared in the room yet.
    pub fn choice(&self, shared: &[SharedSubtitle]) -> Option<Choice> {
        Some(match self {
            SubtitlePick::Off => Choice::Off,
            SubtitlePick::File { stream } => Choice::File { stream: *stream },
            SubtitlePick::Shared { id } => {
                let found = shared.iter().find(|s| s.id == *id)?;
                Choice::Online {
                    id: found.id.clone(),
                    language: found.language,
                    release: found.release.clone(),
                }
            }
        })
    }
}

/// The host's latest pick. `n` goes up with each, so picking the same again still reaches everyone.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HostPick {
    pub pick: SubtitlePick,
    pub n: u64,
}

/// The host's latest subtitle timing, later being positive.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostShift {
    pub offset_sec: f64,
    pub n: u64,
}

/// A subtitle file someone in the room downloaded or added for the movie that's playing.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedSubtitle {
    pub id: String,
    pub language: Language,
    pub release: String,
    pub shared_by: String,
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
    Stop {
        base_version: u64,
    },
    SkipWaiting,
    Stats {
        stats: Option<MemberStats>,
    },
    SetWaitForBuffering {
        enabled: bool,
    },
    Kick {
        member_id: String,
    },
    EndRoom,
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
    ShareSubtitle {
        id: String,
        language: Language,
        release: String,
        text: String,
    },
    GetSubtitle {
        id: String,
    },
    /// This one and the next are the host's.
    PickSubtitle {
        pick: SubtitlePick,
    },
    ShiftSubtitles {
        offset_sec: f64,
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
        settings: RoomSettings,
        #[serde(default)]
        subtitles: Vec<SharedSubtitle>,
        #[serde(default)]
        subtitle_pick: Option<HostPick>,
        #[serde(default)]
        subtitle_shift: Option<HostShift>,
    },
    Subtitles {
        subtitles: Vec<SharedSubtitle>,
    },
    /// The text of one that was asked for; None when the room doesn't have it.
    Subtitle {
        id: String,
        text: Option<String>,
    },
    SubtitlePick {
        subtitle_pick: Option<HostPick>,
    },
    SubtitleShift {
        subtitle_shift: Option<HostShift>,
    },
    Settings {
        settings: RoomSettings,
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
            serde_json::from_str::<ServerMessage>(r#"{"type":"news","about":[]}"#).unwrap(),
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
            about: None,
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
    fn passes_subtitles_on() {
        let raw = r#"{"type":"subtitles","subtitles":[{"id":"s0123456789ab","language":"ar",
            "release":"Charade","sharedBy":"Sam"}]}"#;
        let ServerMessage::Subtitles { subtitles } = serde_json::from_str(raw).unwrap() else {
            panic!("not subtitles");
        };
        let raw = r#"{"type":"subtitlePick","subtitlePick":
            {"pick":{"kind":"shared","id":"s0123456789ab"},"n":3}}"#;
        let ServerMessage::SubtitlePick {
            subtitle_pick: Some(HostPick { pick, n: 3 }),
        } = serde_json::from_str(raw).unwrap()
        else {
            panic!("not a pick");
        };
        assert_eq!(pick.choice(&[]), None);
        let choice = pick.choice(&subtitles).unwrap();
        assert_eq!(SubtitlePick::of(&choice), pick);
        let json = |m: &ClientMessage| serde_json::to_string(m).unwrap();
        assert_eq!(
            json(&ClientMessage::PickSubtitle {
                pick: SubtitlePick::File { stream: 2 }
            }),
            r#"{"type":"pickSubtitle","pick":{"kind":"file","stream":2}}"#
        );
        assert_eq!(
            json(&ClientMessage::ShiftSubtitles { offset_sec: -0.25 }),
            r#"{"type":"shiftSubtitles","offsetSec":-0.25}"#
        );
        assert_eq!(
            json(&ClientMessage::ShareSubtitle {
                id: "u1".into(),
                language: Language::English,
                release: "x".into(),
                text: "y".into()
            }),
            r#"{"type":"shareSubtitle","id":"u1","language":"en","release":"x","text":"y"}"#
        );
    }

    #[test]
    fn names_a_movie_for_people() {
        let named = |file_name: &str| {
            let source = Source::File {
                file_name: file_name.into(),
                file_size: 5,
                duration_sec: None,
                about: None,
            };
            source.movie_name()
        };
        assert_eq!(named("Dune.Part.Two.2024.mkv"), "Dune Part Two 2024");
        assert_eq!(named("Show_S01E02"), "Show S01E02");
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
