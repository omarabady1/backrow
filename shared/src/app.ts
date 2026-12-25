// What the website and the room server know about the apps (in rust/ and android/).

/** Invite links open either app through this scheme: backrow://r/CODE#t=TOKEN. */
export const DEEP_LINK_SCHEME = "backrow";

/** The Windows installer, from the repository's latest release. */
export const WINDOWS_URL = "https://github.com/omarabady1/backrow/releases/latest/download/BackRow-Setup.exe";

/** The Android app. The release "android" always has the newest one. */
export const ANDROID_URL = "https://github.com/omarabady1/backrow/releases/download/android/BackRow.apk";
