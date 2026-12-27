//! What only an Android phone has: Kotlin calling, the surface mpv draws on, and where the
//! system keeps its fonts and certificates.

use crate::own_files::Picked;
use crate::{App, Start};
use jni::objects::{GlobalRef, JByteArray, JObject, JString, JValue};
use jni::sys::{jboolean, jint};
use jni::{JNIEnv, JavaVM};
use std::ffi::c_void;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::os::fd::{AsRawFd, FromRawFd};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{LazyLock, OnceLock};
use std::time::{Duration, Instant};

/// What Kotlin gave before anything else.
struct Phone {
    vm: JavaVM,
    /// Kotlin's `Native` object.
    native: GlobalRef,
    data: PathBuf,
    movies: PathBuf,
    /// Another room server, for testing.
    server: Option<String>,
    certificates: Option<String>,
}

static PHONE: OnceLock<Phone> = OnceLock::new();
static APP: OnceLock<Result<App, String>> = OnceLock::new();
static DRAWING: LazyLock<Sender<Draw>> = LazyLock::new(|| {
    let (tell, told) = mpsc::channel();
    std::thread::spawn(move || Drawing::default().follow(told));
    tell
});

/// What Android says about the surface mpv draws on.
enum Draw {
    On(GlobalRef),
    Size(Size),
    /// The surface goes once this is answered.
    Off(Sender<()>),
    /// The app came, which can be after its surface.
    Started,
}

/// The surface's size, and whether it's the small window that floats over other apps.
#[derive(Clone, Copy, PartialEq)]
struct Size {
    width: i32,
    height: i32,
    floats: bool,
}

/// Where mpv draws. It has a thread of its own, because mpv answers only between two steps of its
/// work, and opening a movie is a step of seconds: the whole screen would stand still for it.
#[derive(Default)]
struct Drawing {
    surface: Option<GlobalRef>,
    size: Option<Size>,
    /// mpv has the surface.
    shown: bool,
    nudged: bool,
}

impl Drawing {
    fn follow(mut self, told: Receiver<Draw>) {
        for draw in told {
            let began = Instant::now();
            match draw {
                Draw::On(surface) => {
                    self.hide();
                    self.surface = Some(surface);
                    self.size = None;
                    self.show();
                }
                Draw::Size(size) => self.fit(size),
                Draw::Off(done) => {
                    self.hide();
                    self.surface = None;
                    done.send(()).ok();
                }
                Draw::Started => self.show(),
            }
            let took = began.elapsed();
            if took > Duration::from_millis(300) {
                log::warn!("mpv took {took:.1?} to hear about its surface");
            }
        }
    }

    fn show(&mut self) {
        let (Some(app), Some(surface), false) = (app(), &self.surface, self.shown) else {
            return;
        };
        self.shown = true;
        // mpv takes the surface as a reference that's good on every thread.
        app.set("wid", &(surface.as_raw() as i64).to_string());
        if let Some(size) = self.size {
            fit(app, size);
        }
        app.set("force-window", "yes");
        app.set("vo", "gpu");
    }

    fn hide(&mut self) {
        if let Some(app) = app().filter(|_| self.shown) {
            app.set("vo", "null");
            app.set("force-window", "no");
            app.set("wid", "0");
        }
        self.shown = false;
    }

    fn fit(&mut self, size: Size) {
        let again = self.size.replace(size) == Some(size);
        let Some(app) = app().filter(|_| self.shown) else {
            return;
        };
        if !again {
            fit(app, size);
        } else {
            // Moving the picture by less than a pixel is how mpv is made to draw it again.
            app.set("video-pan-y", if self.nudged { "0" } else { "0.00001" });
            self.nudged = !self.nudged;
        }
    }
}

/// Android's side of the files a person picks.
struct Files;

impl Picked for Files {
    fn open(&self, address: &str) -> io::Result<File> {
        let file = ask(|env, native| {
            let address = env.new_string(address)?;
            let given = [JValue::Object(&address)];
            env.call_method(native, "openFile", "(Ljava/lang/String;)I", &given)?
                .i()
        });
        match file {
            // SAFETY: Kotlin let go of it, so it's this file's alone.
            Some(file) if file >= 0 => Ok(unsafe { File::from_raw_fd(file) }),
            _ => Err(io::Error::new(
                io::ErrorKind::NotFound,
                "it isn't there anymore, or the phone doesn't let BackRow read it.",
            )),
        }
    }

    fn name(&self, address: &str) -> String {
        let name = ask(|env, native| {
            let address = env.new_string(address)?;
            let given = [JValue::Object(&address)];
            let kind = "(Ljava/lang/String;)Ljava/lang/String;";
            let name = env.call_method(native, "fileName", kind, &given)?.l()?;
            Ok(text(env, &JString::from(name)))
        });
        name.unwrap_or_else(|| "Movie".into())
    }
}

/// The files shared with the PC app complain on stderr, which Android throws away. This puts it in
/// the phone's log.
fn log_complaints() {
    let Ok((complaints, stderr)) = io::pipe() else {
        return;
    };
    // SAFETY: both are open, and stderr stays so when this one closes.
    if unsafe { libc::dup2(stderr.as_raw_fd(), libc::STDERR_FILENO) } < 0 {
        return;
    }
    std::thread::spawn(move || {
        for line in BufReader::new(complaints).lines().map_while(Result::ok) {
            // The emulator's own drawing has a lot to say there.
            if !line.starts_with("s_gl") {
                log::warn!("{line}");
            }
        }
    });
}

/// Calls Kotlin's `Native`, from any thread.
fn ask<T>(call: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>) -> Option<T> {
    let phone = PHONE.get()?;
    let mut env = phone.vm.attach_current_thread_as_daemon().ok()?;
    // The threads that call stay, so what they were given has to be let go of here.
    let answer = env.with_local_frame(16, |env| call(env, phone.native.as_obj()));
    if let Err(e) = &answer {
        env.exception_clear().ok();
        log::error!("Kotlin didn't answer: {e}");
    }
    answer.ok()
}

fn start() -> Result<App, String> {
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
    let options = options
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()));
    let start = Start {
        data: phone.data.clone(),
        movies: phone.movies.clone(),
        server: phone.server.clone(),
        picked: Some(Box::new(Files)),
        player: options.collect(),
    };
    App::start(start, changed)
}

fn fit(app: &App, size: Size) {
    let (width, height) = (size.width, size.height);
    app.set("android-surface-size", &format!("{width}x{height}"));
    // mpv makes subtitles as large as goes with the window's height. In a tall window they'd be too
    // large for the picture, so there they go with that. In the small one they'd be too small to
    // read.
    let (by_window, size) = if size.floats {
        ("yes", "66")
    } else if height > width {
        ("no", "66")
    } else {
        ("yes", "44")
    };
    app.set("sub-scale-with-window", by_window);
    app.set("sub-font-size", size);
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

fn app() -> Option<&'static App> {
    APP.get()?.as_ref().ok()
}

/// Tells Kotlin what an area shows now.
fn changed(area: &str, json: &str) {
    ask(|env, native| {
        let (area, json) = (env.new_string(area)?, env.new_string(json)?);
        let given = [JValue::Object(&area), JValue::Object(&json)];
        env.call_method(
            native,
            "changed",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &given,
        )?;
        Ok(())
    });
}

// ---- called by Kotlin's `Native` ----

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Native_prepare(
    mut env: JNIEnv,
    native: JObject,
    context: JObject,
    data: JString,
    movies: JString,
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
    log_complaints();
    let (data, movies) = (text(&mut env, &data), text(&mut env, &movies));
    let server = Some(text(&mut env, &server)).filter(|server| !server.is_empty());
    let data = PathBuf::from(data);
    if let Err(e) = use_system_fonts(&data) {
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
            certificates: certificates(&data),
            data,
            movies: movies.into(),
            server,
        })
        .ok();
}

/// Starts the app's Rust part, or finds it running: it outlives the window. Gives what went
/// wrong, or nothing.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Native_start<'a>(
    env: JNIEnv<'a>,
    _: JObject<'a>,
) -> JString<'a> {
    let problem = match APP.get_or_init(start) {
        Ok(_) => {
            DRAWING.send(Draw::Started).ok();
            ""
        }
        Err(problem) => problem,
    };
    env.new_string(problem).unwrap_or_default()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Native_send(
    mut env: JNIEnv,
    _: JObject,
    area: JString,
    command: JString,
) {
    if let Some(app) = app() {
        app.send(&text(&mut env, &area), &text(&mut env, &command));
    }
}

/// The picture at an addon's address, as the file it is, or null. Waits for it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Native_picture<'a>(
    mut env: JNIEnv<'a>,
    _: JObject<'a>,
    address: JString<'a>,
) -> JByteArray<'a> {
    let address = text(&mut env, &address);
    let picture = app().and_then(|app| app.picture(&address));
    picture
        .and_then(|picture| env.byte_array_from_slice(&picture).ok())
        .unwrap_or_default()
}

/// The surface to draw on came, or, with null, goes when this returns.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Native_surface(
    env: JNIEnv,
    _: JObject,
    surface: JObject,
) {
    if surface.is_null() {
        let (done, gone) = mpsc::channel();
        DRAWING.send(Draw::Off(done)).ok();
        gone.recv().ok();
    } else if let Ok(surface) = env.new_global_ref(surface) {
        DRAWING.send(Draw::On(surface)).ok();
    }
}

/// The surface's size. The same one again draws the picture again.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_backrow_phone_Native_surfaceSize(
    _: JNIEnv,
    _: JObject,
    width: jint,
    height: jint,
    floats: jboolean,
) {
    let floats = floats != 0;
    let size = Size {
        width,
        height,
        floats,
    };
    DRAWING.send(Draw::Size(size)).ok();
}
