//! How mpv should behave on a phone, whatever shows its picture.

/// The same as on Windows, but for the last ones.
pub const OPTIONS: [(&str, &str); 26] = [
    // Only this program decides what mpv does: no settings files, scripts or keys of its own.
    ("config", "no"),
    ("load-scripts", "no"),
    ("ytdl", "no"),
    ("input-default-bindings", "no"),
    ("osc", "no"),
    ("osd-level", "0"),
    ("terminal", "no"),
    ("idle", "yes"),
    ("pause", "yes"),
    ("keep-open", "yes"),
    ("hr-seek", "yes"),
    // The engine picks the subtitles, and turns them on.
    ("sub-auto", "no"),
    ("sid", "no"),
    ("slang", "ara,ar,eng,en"),
    ("subs-fallback", "no"),
    // After a jump, the line that's being said shows too.
    ("demuxer-mkv-subtitle-preroll", "yes"),
    ("sub-font-size", "44"),
    ("sub-border-size", "2.5"),
    ("audio-client-name", "BackRow"),
    ("save-position-on-quit", "no"),
    // A phone has less memory to spare than a PC.
    ("demuxer-max-bytes", "64MiB"),
    ("demuxer-max-back-bytes", "32MiB"),
    // Links come from the host, so only what a link needs may be opened.
    ("load-unsafe-playlists", "no"),
    ("access-references", "no"),
    ("tls-verify", "yes"),
    // It's as loud as the phone's own buttons say.
    ("volume", "100"),
];
