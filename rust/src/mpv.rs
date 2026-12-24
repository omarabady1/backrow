//! libmpv, loaded when the player starts, so nothing has to link against it.
//!
//! mpv does what BackRow needs FFmpeg and a `<video>` for today: it opens the file, decodes
//! picture and sound (AC-3, DTS and HEVC included), draws the subtitles, and keeps them together.

use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::{Arc, Mutex};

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

const END_FILE_EOF: c_int = 0;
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

/// Something mpv can play that isn't a file or a link.
pub trait ByteStream: Send {
    /// Fills some of `buffer`: 0 at the end, None if it can't be read. May wait.
    fn read(&mut self, buffer: &mut [u8]) -> Option<usize>;
    fn seek(&mut self, to: u64) -> bool;
    fn size(&self) -> u64;
}

/// A stream, and a way to end a read that's waiting.
pub type Opened = (Box<dyn ByteStream>, Box<dyn Fn() + Send + Sync>);
/// Opens the stream behind an address, or None if there's nothing there.
pub type OpenStream = Box<dyn Fn() -> Option<Opened> + Send + Sync>;

/// `mpv_stream_cb_info`, from mpv/stream_cb.h.
#[repr(C)]
struct RawStream {
    cookie: *mut c_void,
    read: Option<unsafe extern "C" fn(*mut c_void, *mut c_char, u64) -> i64>,
    seek: Option<unsafe extern "C" fn(*mut c_void, i64) -> i64>,
    size: Option<unsafe extern "C" fn(*mut c_void) -> i64>,
    close: Option<unsafe extern "C" fn(*mut c_void)>,
    cancel: Option<unsafe extern "C" fn(*mut c_void)>,
}

type OpenFn = unsafe extern "C" fn(*mut c_void, *mut c_char, *mut RawStream) -> c_int;

const ERROR_LOADING_FAILED: c_int = -13;

/// mpv calls everything but `cancel` from one thread at a time, so only that part is shared.
struct Cookie {
    stream: std::cell::UnsafeCell<Box<dyn ByteStream>>,
    cancel: Box<dyn Fn() + Send + Sync>,
}

mod stream {
    use super::{Cookie, ERROR_LOADING_FAILED, OpenStream, RawStream};
    use std::ffi::{c_char, c_int, c_void};

    /// # Safety
    /// `open` is the `OpenStream` given to `mpv_stream_cb_add_ro`, `info` mpv's to fill in.
    pub unsafe extern "C" fn open(
        open: *mut c_void,
        _address: *mut c_char,
        info: *mut RawStream,
    ) -> c_int {
        // SAFETY: the player keeps the opener for as long as mpv runs.
        let Some((stream, cancel)) = (unsafe { &*open.cast::<OpenStream>() })() else {
            return ERROR_LOADING_FAILED;
        };
        let cookie = Box::new(Cookie {
            stream: stream.into(),
            cancel,
        });
        // SAFETY: mpv reads what is stored here after this returns.
        unsafe {
            *info = RawStream {
                cookie: Box::into_raw(cookie).cast(),
                read: Some(read),
                seek: Some(seek),
                size: Some(size),
                close: Some(close),
                cancel: Some(cancel_read),
            };
        }
        0
    }

    // SAFETY, for all of these: `cookie` is the `Cookie` made in `open`, until `close`.

    unsafe extern "C" fn read(cookie: *mut c_void, buffer: *mut c_char, length: u64) -> i64 {
        let cookie = unsafe { &*cookie.cast::<Cookie>() };
        // The buffer is mpv's, `length` long; it may hold anything, which bytes allow.
        let buffer =
            unsafe { std::slice::from_raw_parts_mut(buffer.cast::<u8>(), length as usize) };
        let stream = unsafe { &mut *cookie.stream.get() };
        stream.read(buffer).map_or(-1, |read| read as i64)
    }

    unsafe extern "C" fn seek(cookie: *mut c_void, to: i64) -> i64 {
        let cookie = unsafe { &*cookie.cast::<Cookie>() };
        let stream = unsafe { &mut *cookie.stream.get() };
        match u64::try_from(to) {
            Ok(place) if stream.seek(place) => to,
            _ => i64::from(ERROR_LOADING_FAILED),
        }
    }

    unsafe extern "C" fn size(cookie: *mut c_void) -> i64 {
        let cookie = unsafe { &*cookie.cast::<Cookie>() };
        unsafe { &*cookie.stream.get() }.size() as i64
    }

    unsafe extern "C" fn cancel_read(cookie: *mut c_void) {
        (unsafe { &*cookie.cast::<Cookie>() }.cancel)();
    }

    unsafe extern "C" fn close(cookie: *mut c_void) {
        drop(unsafe { Box::from_raw(cookie.cast::<Cookie>()) });
    }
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
    stream_add = "mpv_stream_cb_add_ro": fn(*mut c_void, *const c_char, *mut c_void, OpenFn) -> c_int;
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
    /// It has played to its end.
    Ended,
    /// The file couldn't be opened or played.
    Failed(String),
    Log(String),
}

struct Handle {
    api: Api,
    raw: *mut c_void,
    /// mpv calls these until it's gone. Boxed, because it keeps their addresses.
    #[allow(clippy::vec_box)]
    openers: Mutex<Vec<Box<OpenStream>>>,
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
        let mpv = Mpv(Arc::new(Handle {
            api,
            raw,
            openers: Mutex::default(),
        }));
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

    /// Has `open` provide what's behind `protocol://` addresses.
    pub fn serve(&self, protocol: &str, open: OpenStream) -> Result<(), String> {
        let open = Box::new(open);
        let address = (&raw const *open).cast_mut().cast();
        self.0.openers.lock().unwrap().push(open);
        // SAFETY: the name is copied, and the opener lives as long as mpv (see `Handle`).
        self.check(unsafe {
            (self.0.api.stream_add)(self.0.raw, c(protocol).as_ptr(), address, stream::open)
        })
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
                    match end.reason {
                        END_FILE_EOF => Some(MpvEvent::Ended),
                        END_FILE_ERROR => Some(MpvEvent::Failed(self.error(end.error))),
                        _ => None,
                    }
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
