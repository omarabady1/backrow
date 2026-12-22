//! libmpv, loaded when the player starts, so nothing has to link against it.
//!
//! mpv does what BackRow needs FFmpeg and a `<video>` for today: it opens the file, decodes
//! picture and sound (AC-3, DTS and HEVC included), draws the subtitles, and keeps them together.

use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::Arc;

const FORMAT_NONE: c_int = 0;
const FORMAT_STRING: c_int = 1;
const FORMAT_FLAG: c_int = 3;
const FORMAT_INT64: c_int = 4;
const FORMAT_DOUBLE: c_int = 5;

const EVENT_SHUTDOWN: c_int = 1;
const EVENT_LOG_MESSAGE: c_int = 2;
const EVENT_END_FILE: c_int = 7;
const EVENT_FILE_LOADED: c_int = 8;
const EVENT_PROPERTY_CHANGE: c_int = 22;

const END_FILE_ERROR: c_int = 4;

#[repr(C)]
struct RawEvent {
    id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct RawProperty {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct RawEndFile {
    reason: c_int,
    error: c_int,
}

#[repr(C)]
struct RawLog {
    prefix: *const c_char,
    level: *const c_char,
    text: *const c_char,
}

#[repr(C)]
pub struct RenderParam {
    pub kind: c_int,
    pub data: *mut c_void,
}

pub type RenderUpdateFn = unsafe extern "C" fn(*mut c_void);

macro_rules! api {
    ($($field:ident = $symbol:literal: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        struct Api {
            $($field: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
            // Unloaded last: the functions above live in it.
            _library: Library,
        }
        impl Api {
            fn load(library: Library) -> Result<Api, String> {
                // SAFETY: the signatures are those of mpv/client.h and mpv/render.h.
                unsafe {
                    Ok(Api {
                        $($field: *library
                            .get(concat!($symbol, "\0").as_bytes())
                            .map_err(|e| format!("This libmpv is missing {}: {e}", $symbol))?,)*
                        _library: library,
                    })
                }
            }
        }
    };
}

api! {
    create = "mpv_create": fn() -> *mut c_void;
    initialize = "mpv_initialize": fn(*mut c_void) -> c_int;
    terminate_destroy = "mpv_terminate_destroy": fn(*mut c_void);
    error_string = "mpv_error_string": fn(c_int) -> *const c_char;
    free = "mpv_free": fn(*mut c_void);
    set_option_string = "mpv_set_option_string": fn(*mut c_void, *const c_char, *const c_char) -> c_int;
    command = "mpv_command": fn(*mut c_void, *const *const c_char) -> c_int;
    command_async = "mpv_command_async": fn(*mut c_void, u64, *const *const c_char) -> c_int;
    set_property_string = "mpv_set_property_string": fn(*mut c_void, *const c_char, *const c_char) -> c_int;
    get_property = "mpv_get_property": fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int;
    observe_property = "mpv_observe_property": fn(*mut c_void, u64, *const c_char, c_int) -> c_int;
    request_log_messages = "mpv_request_log_messages": fn(*mut c_void, *const c_char) -> c_int;
    wait_event = "mpv_wait_event": fn(*mut c_void, f64) -> *mut RawEvent;
    wakeup = "mpv_wakeup": fn(*mut c_void);
    render_create = "mpv_render_context_create": fn(*mut *mut c_void, *mut c_void, *mut RenderParam) -> c_int;
    render_set_update_callback = "mpv_render_context_set_update_callback": fn(*mut c_void, Option<RenderUpdateFn>, *mut c_void);
    render_update = "mpv_render_context_update": fn(*mut c_void) -> u64;
    render_render = "mpv_render_context_render": fn(*mut c_void, *mut RenderParam) -> c_int;
    render_free = "mpv_render_context_free": fn(*mut c_void);
}

/// Next to the program first, so a player folder brings its own copy.
fn open_library() -> Result<Library, String> {
    let names: &[&str] = if cfg!(windows) {
        &["libmpv-2.dll", "mpv-2.dll"]
    } else {
        &["libmpv.so.2", "libmpv.so"]
    };
    let beside: Option<PathBuf> = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.to_path_buf()));
    let mut last = String::new();
    for name in names {
        for path in beside
            .iter()
            .map(|dir| dir.join(name))
            .chain([PathBuf::from(name)])
        {
            // SAFETY: loading libmpv runs only its own start-up code.
            match unsafe { Library::new(&path) } {
                Ok(library) => return Ok(library),
                Err(e) => last = e.to_string(),
            }
        }
    }
    Err(format!("Couldn't load {}: {last}", names[0]))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// The property isn't available right now.
    None,
    Flag(bool),
    Int(i64),
    Double(f64),
    Text(String),
}

#[derive(Clone, Copy)]
pub enum Kind {
    Flag,
    Int,
    Double,
    Text,
}

#[derive(Debug)]
pub enum MpvEvent {
    Property(String, Value),
    FileLoaded,
    /// The file couldn't be opened or played.
    Failed(String),
    Log(String),
}

struct Handle {
    api: Api,
    raw: *mut c_void,
}

// SAFETY: every client API function used here may be called from any thread (mpv/client.h,
// "Threading"); only `wait_event` is limited to one thread at a time, which `watch` ensures.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: this is the last reference, so nothing uses the handle afterwards.
        unsafe { (self.api.terminate_destroy)(self.raw) };
    }
}

/// One mpv player. Clones share it; it stops when the last one goes.
#[derive(Clone)]
pub struct Mpv(Arc<Handle>);

fn c(text: &str) -> CString {
    CString::new(text.replace('\0', "")).expect("no NULs are left")
}

impl Mpv {
    /// Creates a player with these options set. An option mpv refuses is an error.
    pub fn new(options: &[(String, String)]) -> Result<Mpv, String> {
        let api = Api::load(open_library()?)?;
        // libmpv refuses to start unless numbers use a decimal point. Nothing in this program
        // changes the locale, so C's default is still in place.
        // SAFETY: plain constructor.
        let raw = unsafe { (api.create)() };
        if raw.is_null() {
            return Err("libmpv couldn't start".into());
        }
        let mpv = Mpv(Arc::new(Handle { api, raw }));
        for (name, value) in options {
            // SAFETY: both strings outlive the call.
            let code =
                unsafe { (mpv.0.api.set_option_string)(raw, c(name).as_ptr(), c(value).as_ptr()) };
            mpv.check(code)
                .map_err(|e| format!("{name}={value}: {e}"))?;
        }
        // SAFETY: created above, initialized once.
        mpv.check(unsafe { (mpv.0.api.initialize)(raw) })?;
        Ok(mpv)
    }

    fn check(&self, code: c_int) -> Result<(), String> {
        if code >= 0 {
            return Ok(());
        }
        Err(self.error(code))
    }

    fn error(&self, code: c_int) -> String {
        // SAFETY: returns a static string for every code.
        unsafe { CStr::from_ptr((self.0.api.error_string)(code)) }
            .to_string_lossy()
            .into_owned()
    }

    fn run(&self, args: &[&str], wait: bool) -> Result<(), String> {
        let args: Vec<CString> = args.iter().map(|a| c(a)).collect();
        let mut pointers: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
        pointers.push(std::ptr::null());
        // SAFETY: a NULL-terminated list of strings, copied before either call returns.
        let code = unsafe {
            if wait {
                (self.0.api.command)(self.0.raw, pointers.as_ptr())
            } else {
                (self.0.api.command_async)(self.0.raw, 0, pointers.as_ptr())
            }
        };
        self.check(code)
    }

    /// Runs a command and waits for it to be accepted.
    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        self.run(args, true)
    }

    /// Queues a command without waiting for the player.
    pub fn send(&self, args: &[&str]) {
        self.run(args, false).ok();
    }

    pub fn set(&self, name: &str, value: &str) -> Result<(), String> {
        // SAFETY: both strings outlive the call.
        self.check(unsafe {
            (self.0.api.set_property_string)(self.0.raw, c(name).as_ptr(), c(value).as_ptr())
        })
    }

    pub fn double(&self, name: &str) -> Option<f64> {
        let mut value = 0.0f64;
        // SAFETY: FORMAT_DOUBLE writes one f64.
        let code = unsafe {
            (self.0.api.get_property)(
                self.0.raw,
                c(name).as_ptr(),
                FORMAT_DOUBLE,
                (&raw mut value).cast(),
            )
        };
        (code >= 0).then_some(value)
    }

    pub fn text(&self, name: &str) -> Option<String> {
        let mut value: *mut c_char = null_mut();
        // SAFETY: FORMAT_STRING writes one string that we free with mpv_free.
        unsafe {
            let code = (self.0.api.get_property)(
                self.0.raw,
                c(name).as_ptr(),
                FORMAT_STRING,
                (&raw mut value).cast(),
            );
            if code < 0 || value.is_null() {
                return None;
            }
            let text = CStr::from_ptr(value).to_string_lossy().into_owned();
            (self.0.api.free)(value.cast());
            Some(text)
        }
    }

    /// Sends everything that happens to `on_event`, from a thread of its own.
    pub fn watch(
        &self,
        properties: &[(&str, Kind)],
        log_level: &str,
        on_event: impl Fn(MpvEvent) + Send + 'static,
    ) -> Watcher {
        for (name, kind) in properties {
            let format = match kind {
                Kind::Flag => FORMAT_FLAG,
                Kind::Int => FORMAT_INT64,
                Kind::Double => FORMAT_DOUBLE,
                Kind::Text => FORMAT_STRING,
            };
            // SAFETY: the name is copied.
            unsafe { (self.0.api.observe_property)(self.0.raw, 0, c(name).as_ptr(), format) };
        }
        // SAFETY: the level is only read.
        unsafe { (self.0.api.request_log_messages)(self.0.raw, c(log_level).as_ptr()) };
        let mpv = self.clone();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = std::thread::spawn(move || {
            while !stopping.load(std::sync::atomic::Ordering::Relaxed) {
                // SAFETY: only this thread waits for events; the event is read before the next wait.
                let event = unsafe { &*(mpv.0.api.wait_event)(mpv.0.raw, -1.0) };
                if event.id == EVENT_SHUTDOWN {
                    return;
                }
                // SAFETY: `event` came from mpv just now.
                if let Some(event) = unsafe { mpv.read_event(event) } {
                    on_event(event);
                }
            }
        });
        Watcher {
            mpv: self.clone(),
            stop,
            thread: Some(thread),
        }
    }

    /// # Safety
    /// `event` must be the last one `wait_event` returned.
    unsafe fn read_event(&self, event: &RawEvent) -> Option<MpvEvent> {
        // SAFETY: `data` has the type mpv/client.h gives for each event id.
        unsafe {
            match event.id {
                EVENT_FILE_LOADED => Some(MpvEvent::FileLoaded),
                EVENT_END_FILE => {
                    let end = &*event.data.cast::<RawEndFile>();
                    (end.reason == END_FILE_ERROR).then(|| MpvEvent::Failed(self.error(end.error)))
                }
                EVENT_LOG_MESSAGE => {
                    let log = &*event.data.cast::<RawLog>();
                    let part = |p| CStr::from_ptr(p).to_string_lossy();
                    Some(MpvEvent::Log(format!(
                        "[{}] {}",
                        part(log.prefix),
                        part(log.text).trim_end()
                    )))
                }
                EVENT_PROPERTY_CHANGE => {
                    let property = &*event.data.cast::<RawProperty>();
                    let value = match property.format {
                        FORMAT_FLAG => Value::Flag(*property.data.cast::<c_int>() != 0),
                        FORMAT_INT64 => Value::Int(*property.data.cast::<i64>()),
                        FORMAT_DOUBLE => Value::Double(*property.data.cast::<f64>()),
                        FORMAT_STRING => Value::Text(
                            CStr::from_ptr(*property.data.cast::<*const c_char>())
                                .to_string_lossy()
                                .into_owned(),
                        ),
                        FORMAT_NONE => Value::None,
                        _ => return None,
                    };
                    let name = CStr::from_ptr(property.name).to_string_lossy().into_owned();
                    Some(MpvEvent::Property(name, value))
                }
                _ => None,
            }
        }
    }

    /// The software picture: mpv draws frames into memory this program owns.
    pub fn software_renderer(&self) -> Result<Renderer, String> {
        const PARAM_API_TYPE: c_int = 1;
        let mut raw = null_mut();
        let mut params = [
            RenderParam {
                kind: PARAM_API_TYPE,
                data: c"sw".as_ptr().cast_mut().cast(),
            },
            RenderParam {
                kind: 0,
                data: null_mut(),
            },
        ];
        // SAFETY: a zero-terminated parameter list, read during the call.
        self.check(unsafe {
            (self.0.api.render_create)(&raw mut raw, self.0.raw, params.as_mut_ptr())
        })?;
        Ok(Renderer {
            mpv: self.clone(),
            raw,
        })
    }
}

/// Stops the event thread when dropped, so nothing is delivered afterwards.
pub struct Watcher {
    mpv: Mpv,
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        // SAFETY: interrupts the wait from any thread.
        unsafe { (self.mpv.0.api.wakeup)(self.mpv.0.raw) };
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}

pub struct Renderer {
    mpv: Mpv,
    raw: *mut c_void,
}

// SAFETY: the render API may be used from any one thread at a time, and `Renderer` isn't `Sync`.
unsafe impl Send for Renderer {}

impl Renderer {
    /// `callback` runs on mpv's threads whenever there may be a new frame.
    ///
    /// # Safety
    /// `context` must stay valid until this renderer is dropped.
    pub unsafe fn on_update(&self, callback: RenderUpdateFn, context: *mut c_void) {
        // SAFETY: passed on to the caller.
        unsafe {
            (self.mpv.0.api.render_set_update_callback)(self.raw, Some(callback), context);
        }
    }

    /// Whether there is a new frame to draw.
    pub fn has_frame(&self) -> bool {
        const UPDATE_FRAME: u64 = 1;
        // SAFETY: called outside the update callback.
        unsafe { (self.mpv.0.api.render_update)(self.raw) & UPDATE_FRAME != 0 }
    }

    /// Draws the current frame as BGRX, `width` × `height`, rows `stride` bytes apart.
    pub fn draw(
        &self,
        width: u32,
        height: u32,
        stride: usize,
        pixels: &mut [u8],
    ) -> Result<(), String> {
        const PARAM_SW_SIZE: c_int = 17;
        const PARAM_SW_FORMAT: c_int = 18;
        const PARAM_SW_STRIDE: c_int = 19;
        const PARAM_SW_POINTER: c_int = 20;
        assert!(stride >= width as usize * 4 && pixels.len() >= stride * height as usize);
        let mut size = [width as c_int, height as c_int];
        let mut stride = stride;
        let mut params = [
            RenderParam {
                kind: PARAM_SW_SIZE,
                data: size.as_mut_ptr().cast(),
            },
            RenderParam {
                kind: PARAM_SW_FORMAT,
                data: c"bgr0".as_ptr().cast_mut().cast(),
            },
            RenderParam {
                kind: PARAM_SW_STRIDE,
                data: (&raw mut stride).cast(),
            },
            RenderParam {
                kind: PARAM_SW_POINTER,
                data: pixels.as_mut_ptr().cast(),
            },
            RenderParam {
                kind: 0,
                data: null_mut(),
            },
        ];
        // SAFETY: the buffer holds `height` rows of `stride` bytes, checked above.
        self.mpv
            .check(unsafe { (self.mpv.0.api.render_render)(self.raw, params.as_mut_ptr()) })
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: freed once, before the player it belongs to (`self.mpv` is still held).
        unsafe {
            (self.mpv.0.api.render_set_update_callback)(self.raw, None, null_mut());
            (self.mpv.0.api.render_free)(self.raw);
        }
    }
}
