//! Shares a movie, or a folder of them, as a torrent on this PC only, for trying the player's
//! torrents without the internet: `cargo run --example share -- MOVIE [KB_PER_SEC]`. Prints the
//! magnet link, then shares until it's stopped.

use librqbit::{
    AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerOptions, Session, SessionOptions,
    create_torrent, limits::LimitsConfig, spawn_utils::BlockingSpawner,
};
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::path::PathBuf;

const PORT: u16 = 47_310;
const TRACKER_PORT: u16 = 47_311;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let movie = PathBuf::from(args.next().expect("a movie file"));
    let speed: Option<u32> = args.next().map(|kb| kb.parse()).transpose()?;

    std::thread::spawn(track);
    let created = create_torrent(
        &movie,
        CreateTorrentOptions {
            trackers: vec![format!("http://127.0.0.1:{TRACKER_PORT}/announce")],
            piece_length: Some(64 * 1024),
            ..Default::default()
        },
        &BlockingSpawner::new(1),
    )
    .await?;

    let folder = if movie.is_dir() {
        movie
    } else {
        movie.parent().expect("a file in a folder").to_path_buf()
    };
    let session = Session::new_with_opts(
        folder.clone(),
        SessionOptions {
            dht: None,
            disable_local_service_discovery: true,
            disable_trackers: true,
            listen: Some(ListenerOptions {
                listen_addr: (Ipv4Addr::LOCALHOST, PORT).into(),
                ipv4_only: true,
                ..Default::default()
            }),
            ratelimits: LimitsConfig {
                upload_bps: speed.and_then(|kb| (kb * 1024).try_into().ok()),
                download_bps: None,
            },
            ..Default::default()
        },
    )
    .await?;
    let options = AddTorrentOptions {
        overwrite: true,
        output_folder: Some(folder.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let shared = session
        .add_torrent(AddTorrent::from_bytes(created.as_bytes()?), Some(options))
        .await?
        .into_handle()
        .expect("it isn't only listed");
    shared.wait_until_completed().await?;
    println!("{}", created.as_magnet());
    std::future::pending().await
}

/// A tracker that only knows about this PC.
fn track() {
    let mut answer = b"d8:intervali60e5:peers6:\x7f\0\0\x01".to_vec();
    answer.extend(PORT.to_be_bytes());
    answer.push(b'e');
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, TRACKER_PORT)).expect("a free port");
    for mut asked in listener.incoming().flatten() {
        let lines = BufReader::new(&asked).lines().map_while(Result::ok);
        lines.take_while(|line| !line.is_empty()).for_each(drop);
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            answer.len()
        );
        asked.write_all(&[head.as_bytes(), &answer].concat()).ok();
    }
}
