//! The connection to a room, on its own thread: joins, pings, and reconnects when it drops.

use crate::protocol::{
    ClientMessage, CreatedRoom, Invite, InviteCode, PROTOCOL_VERSION, ServerMessage,
};
use crate::sync::now_ms;
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Error, Message, WebSocket};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long one read waits, so messages to send never wait longer than this.
const READ_TIMEOUT: Duration = Duration::from_millis(20);
const PING_INTERVAL: Duration = Duration::from_secs(10);
/// A few quick pings right after connecting give the clock a good first estimate.
const QUICK_PINGS: [u64; 4] = [0, 300, 600, 900];
/// A connection can die without closing: this many unanswered pings mean it has.
const MAX_UNANSWERED_PINGS: u32 = 2;
/// How long the room gets to answer when there's reason to think the connection is gone.
const CHECK_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_RECONNECT_DELAY: Duration = Duration::from_secs(10);
const LEAVE_TIMEOUT: Duration = Duration::from_millis(1500);

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

/// Who is joining, sent again on every reconnect.
#[derive(Clone)]
pub struct Identity {
    pub code: String,
    pub invite_token: String,
    pub member_id: String,
    pub name: String,
    pub host_key: Option<String>,
}

pub enum RoomEvent {
    Connected,
    Dropped,
    Message(Box<ServerMessage>),
}

enum Out {
    Say(ClientMessage),
    /// The connection may have gone without a word: finds out now, or connects again now.
    Check,
}

pub struct Room {
    out: Sender<Out>,
    thread: Option<JoinHandle<()>>,
}

impl Room {
    /// `server` is an http or https address. Events go to `on_event`, from the room's thread.
    pub fn join(
        server: &str,
        identity: Identity,
        on_event: impl Fn(RoomEvent) + Send + 'static,
    ) -> Room {
        let (out, outgoing) = channel();
        let url = format!("{}/ws/{}", server.replacen("http", "ws", 1), identity.code);
        let thread = std::thread::spawn(move || run(&url, &identity, &outgoing, &on_event));
        Room {
            out,
            thread: Some(thread),
        }
    }

    pub fn send(&self, message: ClientMessage) {
        self.out.send(Out::Say(message)).ok();
    }

    /// Something happened that connections often don't survive, such as another network or sleep.
    pub fn check(&self) {
        self.out.send(Out::Check).ok();
    }

    /// Leaves for good, so the room lets this person go at once. Waits briefly for that.
    pub fn leave(mut self) {
        self.send(ClientMessage::Leave);
        if let Some(thread) = self.thread.take() {
            let deadline = Instant::now() + LEAVE_TIMEOUT;
            while !thread.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

/// For what the room server is asked outside a room.
fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .timeout_global(Some(CONNECT_TIMEOUT))
        .tls_config(tls)
        .build()
        .into()
}

fn read<T: serde::de::DeserializeOwned>(body: &str) -> Result<T, String> {
    serde_json::from_str(body)
        .map_err(|_| "The room server gave an answer this player can't read".into())
}

/// Opens a new room. Whoever calls this is its host.
pub fn create(server: &str) -> Result<CreatedRoom, String> {
    let body = agent()
        .post(format!("{server}/api/rooms"))
        .send_empty()
        .and_then(|mut answer| answer.body_mut().read_to_string())
        .map_err(|e| {
            eprintln!("Couldn't open a room: {e}");
            "Couldn't open a room. Check your internet, and try again."
        })?;
    read(&body)
}

/// The short code friends can type for a room. A room server from before there were codes has none.
pub fn invite_code(server: &str, invite: &Invite) -> Option<String> {
    let invite = serde_json::to_string(invite).ok()?;
    let mut answer = agent()
        .post(format!("{server}/api/invites"))
        .header("content-type", "application/json")
        .send(&invite)
        .ok()?;
    let body = answer.body_mut().read_to_string().ok()?;
    read::<InviteCode>(&body).ok().map(|code| code.invite_code)
}

/// The room a code stands for.
pub fn find_invite(server: &str, code: &str) -> Result<Invite, String> {
    let answer = agent().get(format!("{server}/api/invites/{code}")).call();
    let body = answer.and_then(|mut answer| answer.body_mut().read_to_string());
    let body = body.map_err(|e| match e {
        ureq::Error::StatusCode(404) => {
            "No party has that code. Check the digits, or ask for it again."
        }
        ureq::Error::StatusCode(429) => {
            "Too many wrong codes. Wait 10 minutes, or use the invite link."
        }
        e => {
            eprintln!("Couldn't reach the room server: {e}");
            "Couldn't reach the party. Check your internet, and try again."
        }
    })?;
    read(&body)
}

/// Why a connection ended.
enum End {
    /// Closed or stopped answering: connect again.
    Dropped,
    /// Left, or closed by the room for good.
    Done,
}

fn run(url: &str, who: &Identity, outgoing: &Receiver<Out>, on_event: &dyn Fn(RoomEvent)) {
    let mut delay = Duration::from_secs(1);
    loop {
        if let Ok(socket) = connect(url) {
            on_event(RoomEvent::Connected);
            delay = Duration::from_secs(1);
            if let End::Done = talk(socket, who, outgoing, on_event) {
                return;
            }
        }
        on_event(RoomEvent::Dropped);
        // Nothing said while disconnected is worth sending later: it was about another moment.
        let retry = Instant::now() + delay;
        while let Some(left) = retry.checked_duration_since(Instant::now()) {
            match outgoing.recv_timeout(left) {
                Ok(Out::Say(ClientMessage::Leave)) => return,
                Ok(Out::Check) => {
                    delay = Duration::from_secs(1);
                    break;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                _ => {}
            }
        }
        delay = (delay * 2).min(MAX_RECONNECT_DELAY);
    }
}

fn connect(url: &str) -> Result<Socket, String> {
    let uri: tungstenite::http::Uri = url.parse().map_err(|_| "Bad server address")?;
    let host = uri.host().ok_or("Bad server address")?;
    let port = uri
        .port_u16()
        .unwrap_or(if uri.scheme_str() == Some("wss") {
            443
        } else {
            80
        });
    let mut last = "The room server's address wasn't found".to_string();
    for address in (host, port).to_socket_addrs().map_err(|e| e.to_string())? {
        match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            Ok(tcp) => {
                tcp.set_nodelay(true).ok();
                tcp.set_read_timeout(Some(CONNECT_TIMEOUT)).ok();
                tcp.set_write_timeout(Some(CONNECT_TIMEOUT)).ok();
                let (socket, _) = tungstenite::client_tls(url, tcp).map_err(|e| e.to_string())?;
                let tcp = match socket.get_ref() {
                    MaybeTlsStream::Plain(tcp) => tcp,
                    MaybeTlsStream::NativeTls(tls) => tls.get_ref(),
                    _ => return Err("Unknown connection type".into()),
                };
                tcp.set_read_timeout(Some(READ_TIMEOUT))
                    .map_err(|e| e.to_string())?;
                return Ok(socket);
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

fn send(socket: &mut Socket, message: &ClientMessage) -> Result<(), Error> {
    let json = serde_json::to_string(message).expect("messages are plain data");
    socket.send(Message::text(json))
}

fn talk(
    mut socket: Socket,
    who: &Identity,
    outgoing: &Receiver<Out>,
    on_event: &dyn Fn(RoomEvent),
) -> End {
    let join = ClientMessage::Join {
        invite_token: who.invite_token.clone(),
        member_id: who.member_id.clone(),
        name: who.name.clone(),
        host_key: who.host_key.clone(),
        protocol_version: PROTOCOL_VERSION,
        shows_ready: true,
    };
    if send(&mut socket, &join).is_err() {
        return End::Dropped;
    }
    let opened = Instant::now();
    let mut quick = QUICK_PINGS.iter().map(|ms| Duration::from_millis(*ms));
    let mut next_ping = quick.next().map(|after| opened + after);
    let mut regular_ping = opened + PING_INTERVAL;
    let mut unanswered = 0;
    let mut leaving = false;
    let mut answer_by = None;

    loop {
        loop {
            match outgoing.try_recv() {
                Ok(Out::Check) => {
                    next_ping = Some(Instant::now());
                    answer_by = Some(Instant::now() + CHECK_TIMEOUT);
                }
                Ok(Out::Say(message)) => {
                    leaving |= message == ClientMessage::Leave;
                    if send(&mut socket, &message).is_err() {
                        return if leaving { End::Done } else { End::Dropped };
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return End::Done,
            }
        }

        let now = Instant::now();
        if answer_by.is_some_and(|by| now >= by) {
            return End::Dropped;
        }
        let mut ping = false;
        if next_ping.is_some_and(|at| now >= at) {
            next_ping = quick.next().map(|after| opened + after);
            ping = true;
        }
        if now >= regular_ping {
            if unanswered >= MAX_UNANSWERED_PINGS {
                return End::Dropped;
            }
            unanswered += 1;
            regular_ping = now + PING_INTERVAL;
            ping = true;
        }
        if ping {
            let message = ClientMessage::Ping {
                client_time: now_ms(),
            };
            if send(&mut socket, &message).is_err() {
                return End::Dropped;
            }
        }

        match socket.read() {
            Ok(Message::Text(text)) => {
                (unanswered, answer_by) = (0, None);
                // A message this player doesn't know the shape of isn't a reason to stop.
                let message = match serde_json::from_str::<ServerMessage>(&text) {
                    Ok(message) => message,
                    Err(e) => {
                        eprintln!("The room sent something this player can't read: {e}");
                        continue;
                    }
                };
                let closed = matches!(message, ServerMessage::Closed { .. });
                on_event(RoomEvent::Message(Box::new(message)));
                if closed {
                    return End::Done;
                }
            }
            Ok(Message::Close(_)) => return if leaving { End::Done } else { End::Dropped },
            Ok(_) => {}
            Err(Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return if leaving { End::Done } else { End::Dropped },
        }
    }
}
