//! What only an Android phone has: Kotlin asking for things, the surface mpv draws on, and where the
//! system keeps its fonts and certificates.

use crate::engine::{Command, Engine, Waker};
use jni::objects::{GlobalRef, JObject, JString};
use jni::sys::{jint, jlong};
use jni::{JNIEnv, JavaVM};
use std::ffi::c_void;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

/// What Kotlin gave before anything else.
struct Phone {
    vm: JavaVM,
    /// Kotlin's `Native` object.
    native: GlobalRef,
    server: String,
    certificates: Option<String>,
}

/// Where mpv draws: Android's own surface, and its size.
struct Screen {
    surface: GlobalRef,
    size: Option<(i32, i32)>,
}

static PHONE: OnceLock<Phone> = OnceLock::new();
static ENGINE: OnceLock<Result<Engine, String>> = OnceLock::new();
static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);

/// Whether Kotlin said what's needed to start.
pub fn prepared() -> bool {
    PHONE.get().is_some()
}

/// Starts the engine, or gives the one that runs: it outlives the window.
pub fn engine_with(waker: Waker) -> Result<Engine, String> {
    ENGINE.get_or_init(|| start(waker)).clone()
}

fn start(waker: Waker) -> Result<Engine, String> {
    let phone = PHONE.get().ok_or("The app didn't start properly")?;
    let mut options = vec![
        // There's nothing to draw on until the surface comes.
        ("vo", "null"),
        ("gpu-context", "android"),
        ("opengl-es", "yes"),
        // The phone's video chip: straight to the picture, or else by way of memory.
        ("hwdec", "mediacodec,mediacodec-copy"),
        ("ao", "audiotrack,opensles"),
    ];
    if let Some(certificates) = &phone.certificates {
        options.push(("tls-ca-file", certificates));
    }
    let options: Vec<_> = options
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    let engine = Engine::start(&phone.server, &options, waker)?;
    if let Some(screen) = SCREEN.lock().unwrap().as_ref() {
        show_on(&engine, screen);
    }
    Ok(engine)
}

fn show_on(engine: &Engine, screen: &Screen) {
    // mpv takes the surface as a reference that's good on every thread.
    engine.set("wid", &(screen.surface.as_raw() as i64).to_string());
    if let Some((width, height)) = screen.size {
        engine.set("android-surface-size", &format!("{width}x{height}"));
    }
    engine.set("force-window", "yes");
    engine.set("vo", "gpu");
}

/// Tells FFmpeg where Java is: the video chip is only reached through it.
fn introduce_java(vm: &JavaVM, context: &GlobalRef) -> Result<(), libloading::Error> {
    type SetVm = unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32;
    // SAFETY: libavcodec comes with the app and mpv has it open already; the signatures are those
    // of libavcodec/jni.h, and the context is never let go of.
    unsafe {
        let library = libloading::Library::new("libavcodec.so")?;
        library.get::<SetVm>(b"av_jni_set_java_vm\0")?(
            vm.get_java_vm_pointer().cast(),
            std::ptr::null_mut(),
        );
        library.get::<SetVm>(b"av_jni_set_android_app_ctx\0")?(
            context.as_raw().cast(),
            std::ptr::null_mut(),
        );
        std::mem::forget(library);
    }
    Ok(())
}

/// Has mpv find the phone's fonts, which include Arabic ones.
fn use_system_fonts(data: &Path) -> std::io::Result<()> {
    let config = data.join("fonts.conf");
    let cache = data.join("font-cache");
    std::fs::create_dir_all(&cache)?;
    let mut rules = String::new();
    for name in ["sans-serif", "Arial", "Segoe UI", "Tahoma"] {
        write!(
            rules,
            "<alias binding=\"same\"><family>{name}</family><prefer><family>Roboto</family>\
             <family>Noto Naskh Arabic</family></prefer></alias>"
        )
        .ok();
    }
    std::fs::write(
        &config,
        format!(
            "<?xml version=\"1.0\"?><!DOCTYPE fontconfig SYSTEM \"fonts.dtd\"><fontconfig>\
             <dir>/system/fonts</dir><cachedir>{}</cachedir>{rules}</fontconfig>",
            cache.display()
        ),
    )?;
    // SAFETY: called once, before anything else in the app reads or sets the environment.
    unsafe { std::env::set_var("FONTCONFIG_FILE", &config) };
    Ok(())
}

/// The certificates the phone trusts, in one file, for links.
fn certificates(data: &Path) -> Option<String> {
    let folders = [
        "/apex/com.android.conscrypt/cacerts",
        "/system/etc/security/cacerts",
    ];
    let files = folders.iter().find_map(|f| std::fs::read_dir(f).ok())?;
    let mut all = Vec::new();
    for file in files.flatten() {
        all.extend(std::fs::read(file.path()).unwrap_or_default());
        all.push(b'\n');
    }
    let whole = data.join("certificates.pem");
    std::fs::write(&whole, all).ok()?;
    Some(whole.to_string_lossy().into_owned())
}

fn text(env: &mut JNIEnv, text: &JString) -> String {
    env.get_string(text).map(Into::into).unwrap_or_default()
}

fn send(command: Command) {
    if let Some(Ok(engine)) = ENGINE.get() {
        engine.send(command);
    }
}

/// Asks Kotlin for something, by the name of its function.
pub(crate) fn ask(what: &str) {
    let Some(phone) = PHONE.get() else { return };
    if let Ok(mut env) = phone.vm.attach_current_thread_as_daemon()
        && env.call_method(&phone.native, what, "()V", &[]).is_err()
    {
        env.exception_clear().ok();
        log::error!("Kotlin didn't take {what}");
    }
}

/// Has the person choose a movie on the phone.
pub fn pick_movie() {
    ask("pickMovie");
}

/// Opens the movie that comes with the app.
pub fn play_sample() {
    ask("playSample");
}

/// Fills the screen sideways and keeps it on while there's a movie.
pub fn watch(on: bool) {
    ask(if on { "watch" } else { "unwatch" });
}

// ---- called by Kotlin's `Native` ----

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Native_prepare(
    mut env: JNIEnv,
    native: JObject,
    context: JObject,
    data: JString,
    server: JString,
) {
    if PHONE.get().is_some() {
        return;
    }
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("BackRow")
            .with_max_level(log::LevelFilter::Info),
    );
    let (data, server) = (text(&mut env, &data), text(&mut env, &server));
    let data = Path::new(&data);
    if let Err(e) = use_system_fonts(data) {
        log::error!("No fonts for subtitles: {e}");
    }
    let (Ok(vm), Ok(native), Ok(context)) = (
        env.get_java_vm(),
        env.new_global_ref(native),
        env.new_global_ref(context),
    ) else {
        return log::error!("Java didn't give what's needed to start");
    };
    if let Err(e) = introduce_java(&vm, &context) {
        log::error!("The video chip can't be used: {e}");
    }
    // FFmpeg keeps its address.
    std::mem::forget(context);
    PHONE
        .set(Phone {
            vm,
            native,
            server,
            certificates: certificates(data),
        })
        .ok();
}

/// The Kotlin app starts the engine itself. Gives what went wrong, or nothing.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Native_start<'a>(
    env: JNIEnv<'a>,
    _: JObject<'a>,
) -> JString<'a> {
    let problem = match engine_with(Box::new(|| ask("changed"))) {
        Ok(_) => String::new(),
        Err(problem) => problem,
    };
    env.new_string(problem).unwrap_or_default()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Native_snapshot<'a>(
    env: JNIEnv<'a>,
    _: JObject<'a>,
) -> JString<'a> {
    let snapshot = match ENGINE.get() {
        Some(Ok(engine)) => engine.snapshot(),
        _ => Default::default(),
    };
    let json = serde_json::to_string(&snapshot).expect("snapshots are plain data");
    env.new_string(json).unwrap_or_default()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Native_send(
    mut env: JNIEnv,
    _: JObject,
    command: JString,
) {
    let command = text(&mut env, &command);
    match serde_json::from_str(&command) {
        Ok(command) => send(command),
        Err(e) => log::error!("Kotlin sent {command}: {e}"),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Native_open(
    mut env: JNIEnv,
    _: JObject,
    address: JString,
    name: JString,
    size: jlong,
) {
    send(Command::Open {
        address: text(&mut env, &address),
        name: text(&mut env, &name),
        size: size.max(0) as u64,
    });
}

/// The surface to draw on came, or, with null, goes when this returns.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Native_surface(
    env: JNIEnv,
    _: JObject,
    surface: JObject,
) {
    let engine = ENGINE.get().and_then(|engine| engine.as_ref().ok());
    let mut screen = SCREEN.lock().unwrap();
    if let Some(engine) = engine.filter(|_| screen.is_some()) {
        engine.set("vo", "null");
        engine.set("force-window", "no");
        engine.set("wid", "0");
    }
    *screen = None;
    if surface.is_null() {
        return;
    }
    let Ok(surface) = env.new_global_ref(surface) else {
        return;
    };
    let new = Screen {
        surface,
        size: None,
    };
    if let Some(engine) = engine {
        show_on(engine, &new);
    }
    *screen = Some(new);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Native_surfaceSize(
    _: JNIEnv,
    _: JObject,
    width: jint,
    height: jint,
) {
    let mut screen = SCREEN.lock().unwrap();
    let Some(screen) = screen.as_mut() else {
        return;
    };
    screen.size = Some((width, height));
    if let Some(Ok(engine)) = ENGINE.get() {
        engine.set("android-surface-size", &format!("{width}x{height}"));
    }
}
