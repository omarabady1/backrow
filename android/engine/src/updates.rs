//! Finding a newer BackRow and downloading it, for Kotlin's `Updates`, which decides when and
//! hands it to Android to install. Both take as long as they take, on Kotlin's own thread.

use crate::releases::{Release, Releases};
use crate::web;
use jni::JNIEnv;
use jni::objects::{JObject, JString};
use jni::sys::jboolean;

/// From what Kotlin has: the list's address, whether it may be on this network, for testing, and
/// the folder for downloads.
fn releases(env: &mut JNIEnv, list: &JString, private: jboolean, folder: &JString) -> Releases {
    Releases {
        list: text(env, list),
        allow_private: private != 0,
        folder: text(env, folder).into(),
        fetch: web::fetcher(),
    }
}

fn text(env: &mut JNIEnv, text: &JString) -> String {
    env.get_string(text).map(Into::into).unwrap_or_default()
}

/// What went well under `name`, or what went wrong under "problem".
fn answer<'a>(
    env: &JNIEnv<'a>,
    name: &str,
    result: Result<impl serde::Serialize, String>,
) -> JString<'a> {
    let json = match result {
        Ok(value) => serde_json::json!({ name: value }),
        Err(problem) => serde_json::json!({ "problem": problem }),
    };
    env.new_string(json.to_string()).unwrap_or_default()
}

/// The newest release if it's newer than `current`, or null.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Updates_find<'a>(
    mut env: JNIEnv<'a>,
    _: JObject<'a>,
    list: JString<'a>,
    private: jboolean,
    folder: JString<'a>,
    current: JString<'a>,
) -> JString<'a> {
    let from = releases(&mut env, &list, private, &folder);
    let current = text(&mut env, &current);
    answer(&env, "release", from.newer_than(&current))
}

/// Downloads a release that `find` gave, and says which file it is. Kotlin's `progress` hears how
/// far it is.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Updates_download<'a>(
    mut env: JNIEnv<'a>,
    updates: JObject<'a>,
    list: JString<'a>,
    private: jboolean,
    folder: JString<'a>,
    release: JString<'a>,
) -> JString<'a> {
    let from = releases(&mut env, &list, private, &folder);
    let release: Result<Release, _> = serde_json::from_str(&text(&mut env, &release));
    let file = release.map_err(|e| e.to_string()).and_then(|release| {
        from.get(&release, &mut |percent| {
            let percent = i32::from(percent);
            if env
                .call_method(&updates, "progress", "(I)V", &[percent.into()])
                .is_err()
            {
                env.exception_clear().ok();
            }
        })
    });
    answer(&env, "file", file)
}
