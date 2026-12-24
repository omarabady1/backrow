//! Someone who shares a movie as a torrent, for trying the app with. Prints the torrent's hash
//! once it's shared, and goes on until it's stopped.
//!
//! `seed MOVIE PORT TRACKER`

use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerMode, ListenerOptions, Session,
    SessionOptions, create_torrent, spawn_utils::BlockingSpawner,
};
use std::num::NonZeroU32;
use std::path::PathBuf;

/// Slow enough to see a download going on.
const BYTES_PER_SEC: u32 = 300_000;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [movie, port, tracker] = args.as_slice() else {
        panic!("seed MOVIE PORT TRACKER");
    };
    let movie = PathBuf::from(movie).canonicalize()?;
    let options = CreateTorrentOptions {
        trackers: vec![tracker.clone()],
        piece_length: Some(64 * 1024),
        ..Default::default()
    };
    let torrent = create_torrent(&movie, options, &BlockingSpawner::new(1)).await?;
    let folder = movie.parent().expect("a file is in a folder").to_path_buf();
    let session = Session::new_with_opts(
        folder.clone(),
        SessionOptions {
            dht: None,
            persistence: None,
            ipv4_only: true,
            listen: Some(ListenerOptions {
                mode: ListenerMode::TcpOnly,
                listen_addr: ([127, 0, 0, 1], port.parse()?).into(),
                ..Default::default()
            }),
            ratelimits: LimitsConfig {
                upload_bps: NonZeroU32::new(BYTES_PER_SEC),
                download_bps: None,
            },
            ..Default::default()
        },
    )
    .await?;
    let shared = session
        .add_torrent(
            AddTorrent::from_bytes(torrent.as_bytes()?),
            Some(AddTorrentOptions {
                overwrite: true,
                output_folder: Some(folder.to_string_lossy().into_owned()),
                ..Default::default()
            }),
        )
        .await?
        .into_handle()
        .expect("it's added");
    shared.wait_until_completed().await?;
    println!("{}", torrent.info_hash().as_string());
    std::future::pending::<()>().await;
    Ok(())
}
