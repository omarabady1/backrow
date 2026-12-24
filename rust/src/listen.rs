//! Finds where people speak in a movie. A second mpv, without a picture or a speaker, writes the
//! sound of a part of it to a file, much faster than it plays.

use crate::align::Span;
use crate::mpv::{Mpv, MpvEvent, OpenStream};
use earshot::{SAMPLE_RATE, SegmenterOptions, segments};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

const PROTOCOL: &str = "backrowsound";
/// Speech detection works in steps of this many samples.
const FRAME: f64 = 256.0;

/// Listens to `length` seconds of a movie from `from`. Gives when speech is heard, and up to when
/// there was sound. None when it can't be listened to, or `stop` says to.
pub fn listen(
    open: OpenStream,
    from: f64,
    length: f64,
    scratch: &Path,
    stop: &AtomicBool,
) -> Option<(Vec<Span>, f64)> {
    let sound = write_sound(open, from, length, scratch, stop).and_then(|()| {
        let bytes = std::fs::read(scratch).ok()?;
        let samples = bytes.as_chunks().0.iter();
        Some(
            samples
                .map(|sample| i16::from_le_bytes(*sample))
                .collect::<Vec<i16>>(),
        )
    });
    std::fs::remove_file(scratch).ok();
    let sound = sound?;
    let rate = SAMPLE_RATE as f64;
    let spoken = segments(&sound[..], &SegmenterOptions::default())
        .map(|part| (part.start_frame(), part.end_frame()))
        .map(|(start, end)| (start as f64 * FRAME / rate, end as f64 * FRAME / rate))
        .map(|(start, end)| (from + start, from + end));
    Some((spoken.collect(), from + sound.len() as f64 / rate))
}

fn write_sound(
    open: OpenStream,
    from: f64,
    length: f64,
    to: &Path,
    stop: &AtomicBool,
) -> Option<()> {
    let options = [
        ("config", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("terminal", "no"),
        ("idle", "yes"),
        ("vid", "no"),
        ("sid", "no"),
        ("sub-auto", "no"),
        ("audio-file-auto", "no"),
        ("cache", "no"),
        ("hr-seek", "yes"),
        ("ao", "pcm"),
        ("ao-pcm-waveheader", "no"),
        ("ao-pcm-file", &to.to_string_lossy()),
        ("audio-format", "s16"),
        ("audio-samplerate", &SAMPLE_RATE.to_string()),
        ("audio-channels", "mono"),
        ("start", &format!("{from:.3}")),
        ("length", &format!("{length:.3}")),
    ]
    .map(|(name, value)| (name.to_string(), value.to_string()));
    let mpv = Mpv::new(&options).ok()?;
    mpv.serve(PROTOCOL, open).ok()?;
    let (events, ended) = channel();
    let watcher = mpv.watch(&[], "no", move |event| {
        if matches!(event, MpvEvent::Ended | MpvEvent::Failed(_)) {
            events.send(event).ok();
        }
    });
    mpv.command(&["loadfile", &format!("{PROTOCOL}://movie")])
        .ok()?;
    let heard = loop {
        match ended.recv_timeout(Duration::from_millis(200)) {
            Ok(event) => break matches!(event, MpvEvent::Ended).then_some(()),
            Err(RecvTimeoutError::Timeout) if !stop.load(Ordering::Relaxed) => {}
            Err(_) => break None,
        }
    };
    // The file is whole once mpv is gone, which is when the last of these goes.
    drop(watcher);
    drop(mpv);
    heard
}
