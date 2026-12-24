//! Someone else in the party, for trying the apps with: plays a movie without showing it, presses
//! play when the room asks, and prints how far apart the two are.
//!
//! `friend SERVER start|CODE MOVIE SECONDS`

use backrow_phone::{Command, Engine};
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [server, invite, movie, seconds] = args.as_slice() else {
        panic!("friend SERVER start|CODE MOVIE SECONDS");
    };
    let options = [("vo", "null"), ("ao", "null")].map(|(k, v)| (k.to_string(), v.to_string()));
    let engine = Engine::start(server, &options, Box::new(|| ())).expect("mpv starts");
    let open = || {
        engine.send(Command::Open {
            address: movie.clone(),
            name: movie.rsplit('/').next().unwrap().into(),
            size: std::fs::metadata(movie).map_or(0, |file| file.len()),
        });
    };
    let name = "Friend".to_string();
    let starts = invite == "start";
    engine.send(if starts {
        Command::Start { name }
    } else {
        Command::Join {
            name,
            invite: invite.clone(),
        }
    });
    let end = Instant::now() + Duration::from_secs(seconds.parse().expect("seconds"));
    let (mut opened, mut said, mut pressed) = (false, String::new(), Instant::now());
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(250));
        let now = engine.snapshot();
        let Some(room) = &now.room else {
            if let Some(notice) = &now.notice {
                println!("{notice}");
            }
            continue;
        };
        if !opened && room.online && (starts || now.needs_file.is_some()) {
            opened = true;
            open();
        }
        let ready = room.people.iter().any(|person| person.me && person.ready);
        if room.asks_everyone && !ready && pressed.elapsed() > Duration::from_secs(4) {
            pressed = Instant::now();
            engine.send(Command::TogglePlay);
        }
        let line = format!(
            "code={} here={} playing={} at={:.0} drift={:?} {}",
            room.code.as_deref().unwrap_or("-").replace(' ', ""),
            room.people.len(),
            now.playing,
            now.time,
            room.drift_ms,
            now.notice.as_deref().unwrap_or("")
        );
        if line != said {
            println!("{line}");
            said = line;
        }
    }
    engine.send(Command::Leave);
    std::thread::sleep(Duration::from_millis(500));
}
