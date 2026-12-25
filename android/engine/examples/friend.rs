//! Someone else in the party, for trying the app with: plays a movie without showing it, presses
//! play when the room asks, answers in the chat, and prints how far apart the two are.
//!
//! `friend SERVER start|CODE MOVIE SECONDS`
//!
//! A line it's given, such as `movie {"do":"togglePlay"}`, is what the person does. After `quiet`
//! it no longer presses play by itself.

use backrow_phone::{App, Start};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static QUIET: AtomicBool = AtomicBool::new(false);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [server, invite, movie, seconds] = args.as_slice() else {
        panic!("friend SERVER start|CODE MOVIE SECONDS");
    };
    let folder = std::env::temp_dir().join(format!("backrow-friend-{}", std::process::id()));
    let start = Start {
        data: folder.join("data"),
        movies: folder.join("movies"),
        server: Some(server.clone()),
        picked: None,
        player: vec![("vo".into(), "null".into()), ("ao".into(), "null".into())],
    };
    let app = std::sync::Arc::new(App::start(start, |_, _| ()).expect("mpv starts"));
    let told = app.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            match line.split_once(' ') {
                Some((area, command)) => told.send(area, command),
                None => QUIET.store(line == "quiet", Ordering::Relaxed),
            }
        }
    });
    let send = |area: &str, command: Value| app.send(area, &command.to_string());
    let starts = invite == "start";
    send(
        "party",
        if starts {
            json!({"do": "start", "name": "Friend"})
        } else {
            json!({"do": "join", "name": "Friend", "invite": invite})
        },
    );
    let end = Instant::now() + Duration::from_secs(seconds.parse().expect("seconds"));
    let (mut opened, mut said, mut pressed) = (false, String::new(), Instant::now());
    let mut linked = false;
    let (mut heard, mut answers) = (0, Vec::<(Instant, String)>::new());
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(250));
        let all = app.all();
        let shows = |area: &str| -> Value {
            let found = all.iter().find(|(name, _)| name == area);
            found.map_or(Value::Null, |(_, json)| serde_json::from_str(json).unwrap())
        };
        let (movie_now, clock, party) = (shows("movie"), shows("clock"), shows("party"));
        let notice = movie_now["notice"].as_str().unwrap_or("");
        let room = &party["room"];
        if let Some(closed) = party["closed"].as_object() {
            println!("closed={}", closed["reason"]);
            break;
        }
        if room.is_null() {
            if !notice.is_empty() {
                println!("{notice}");
            }
            continue;
        }
        if !linked && room["online"] == true {
            linked = true;
            println!("link={}", room["link"].as_str().unwrap_or("-"));
        }
        let needs_file = !movie_now["needs_file"].is_null();
        if !opened && room["online"] == true && (starts || needs_file) {
            opened = true;
            send("movie", json!({"do": "open", "address": movie}));
        }
        let people = room["people"].as_array().unwrap();
        let ready = people.iter().any(|p| p["me"] == true && p["ready"] == true);
        let asks = room["asks_everyone"] == true;
        let presses = asks && !ready && !QUIET.load(Ordering::Relaxed);
        if presses && pressed.elapsed() > Duration::from_secs(4) {
            pressed = Instant::now();
            send("movie", json!({"do": "togglePlay"}));
        }
        for message in shows("chat")["said"].as_array().unwrap().iter().skip(heard) {
            heard += 1;
            let (name, text) = (&message["name"], message["text"].as_str().unwrap());
            println!("{name} at {:.0}: {text}", message["at"].as_f64().unwrap());
            if name != "Friend" {
                // Late enough for the other's chat to be closed by then.
                let at = Instant::now() + Duration::from_secs(8);
                answers.push((at, format!("You said {text}")));
            }
        }
        answers.retain(|(at, text)| {
            let waits = *at > Instant::now();
            if !waits {
                send("chat", json!({"do": "send", "text": text}));
            }
            waits
        });
        let subtitles = shows("subtitles");
        let tabs = subtitles["tabs"].as_array().into_iter().flatten();
        let on = tabs
            .flat_map(|tab| tab["rows"].as_array().into_iter().flatten())
            .find(|row| row["on"] == true)
            .and_then(|row| row["name"].as_str());
        // It doesn't move then, though it goes on by itself.
        let waits = !room["waits"].is_null();
        let line = format!(
            "code={} here={} playing={}{} at={:.0} drift={:?} subtitles={} {}{notice}",
            room["code"].as_str().unwrap_or("-").replace(' ', ""),
            people.len(),
            movie_now["playing"] == true && !waits,
            if waits { " waits" } else { "" },
            clock["time"].as_f64().unwrap_or(0.0),
            room["drift_ms"].as_i64(),
            on.unwrap_or("-"),
            shows("download")["line"].as_str().unwrap_or(""),
        );
        if line != said {
            println!("{line}");
            said = line;
        }
    }
    send("movie", json!({"do": "leave"}));
    std::thread::sleep(Duration::from_millis(500));
    std::fs::remove_dir_all(folder).ok();
}
