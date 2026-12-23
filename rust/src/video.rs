//! Getting mpv's picture into Rune's window, under the controls and chat.
//!
//! On Windows mpv draws into its own Direct3D swap chain (video, subtitles and HDR included) and
//! the window shows that chain in a layer beneath Rune's: nothing is copied. Anywhere else, or if
//! that isn't available, mpv draws into memory and Rune uploads each frame. Without a real
//! graphics card (a virtual machine, say) Rune draws its window on the processor and never makes
//! the layer, which only shows once the window is up: `replace_layer` changes over then.

use crate::mpv::Mpv;
use rune::native_surface::{ByteFrame, Format, PlaneRecycler, StridedByteFrame};
use rune::{ColorInfo, El, NativeSurface, SurfaceFit, Waker};
use std::ffi::c_void;
use std::sync::{Arc, Condvar, Mutex};
#[cfg(windows)]
use std::time::Duration;

/// How long the layer may take to appear. It comes with Rune's change from drawing on the processor
/// to the graphics card, shortly after the window opens.
#[cfg(windows)]
const LAYER_WAIT: Duration = Duration::from_secs(3);

pub type Options = Vec<(String, String)>;

fn options(pairs: &[(&str, &str)]) -> Options {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// What mpv needs to draw into memory.
const SOFTWARE: [(&str, &str); 2] = [("vo", "libmpv"), ("hwdec", "auto-copy-safe")];

/// How the picture gets to the window.
pub enum Video {
    #[cfg(windows)]
    Layer(layer::Layer),
    Software(Software),
}

impl Video {
    /// The ways to show video on this PC, best first, each with the options mpv needs for it.
    pub fn candidates() -> Vec<(bool, Options)> {
        let software = (false, options(&SOFTWARE));
        let forced = std::env::var("BACKROW_VIDEO").is_ok_and(|v| v == "software");
        if cfg!(windows) && !forced {
            let layer = options(&[
                ("vo", "gpu-next"),
                ("gpu-api", "d3d11"),
                ("gpu-context", "d3d11"),
                ("d3d11-output-mode", "composition"),
                ("d3d11-composition-size", "1280x720"),
                ("hwdec", "auto-safe"),
                // Keeps one swap chain for the player's whole life, from before the first file.
                ("force-window", "yes"),
            ]);
            return vec![(true, layer), software];
        }
        vec![software]
    }

    pub fn new(layer: bool, mpv: &Mpv, waker: Waker) -> Result<Video, String> {
        #[cfg(windows)]
        if layer {
            return Ok(Video::Layer(layer::Layer::default()));
        }
        let _ = layer;
        Ok(Video::Software(Software::new(mpv, waker)?))
    }

    /// Shows the picture in `el`.
    pub fn show(&self, el: El) -> El {
        match self {
            #[cfg(windows)]
            Video::Layer(layer) => el.native_view_under(&layer.view),
            Video::Software(software) => el.native_surface(&software.surface, SurfaceFit::Fit),
        }
    }

    /// Tells mpv the size of the picture on screen, in pixels.
    pub fn resize(&self, mpv: &Mpv, width: u32, height: u32) {
        match self {
            #[cfg(windows)]
            Video::Layer(_) => {
                mpv.send(&[
                    "set",
                    "d3d11-composition-size",
                    &format!("{width}x{height}"),
                ]);
            }
            Video::Software(software) => {
                let _ = mpv;
                software.signal.lock.lock().unwrap().size = (width, height);
                software.signal.changed.notify_one();
            }
        }
    }

    /// Connects mpv's swap chain to the window. Called on the UI thread; cheap when nothing
    /// changed. `swapchain` is mpv's `display-swapchain`.
    pub fn attach(&mut self, swapchain: i64) {
        match self {
            #[cfg(windows)]
            Video::Layer(layer) => layer.attach(swapchain),
            Video::Software(_) => {
                let _ = swapchain;
            }
        }
    }

    /// Whether the window is showing a movie through a layer it still hasn't got, after long enough
    /// to be sure it won't. Called on the UI thread, while a movie is on screen.
    pub fn layer_missing(&mut self) -> bool {
        match self {
            #[cfg(windows)]
            Video::Layer(layer) => {
                layer.missing_for() > LAYER_WAIT
                    && std::env::var("BACKROW_VIDEO").as_deref() != Ok("layer")
            }
            Video::Software(_) => false,
        }
    }

    /// Changes over to drawing in memory. The movie, its place and the room carry on.
    pub fn replace_layer(
        &mut self,
        mpv: &Mpv,
        waker: Waker,
        (width, height): (u32, u32),
    ) -> Result<(), String> {
        // mpv only takes `vo=libmpv` once there's a renderer for it.
        let software = Video::Software(Software::new(mpv, waker)?);
        // It waits for its first frame to be drawn, which takes a size.
        software.resize(mpv, width, height);
        // That was for the layer. Without a movie, `libmpv` has nothing to fill a window with.
        mpv.set("force-window", "no")?;
        // The output goes last: changing it is what makes a paused mpv show its frame again.
        for (name, value) in SOFTWARE.iter().rev() {
            mpv.set(name, value)?;
        }
        *self = software;
        Ok(())
    }

    /// For the log.
    pub fn state(&self) -> String {
        match self {
            #[cfg(windows)]
            Video::Layer(layer) => format!(
                "layer {}, in the window: {}",
                layer.view.dcomp_generation(),
                layer.view.in_window()
            ),
            Video::Software(_) => "software video".into(),
        }
    }

    pub fn describe(&self) -> &'static str {
        match self {
            #[cfg(windows)]
            Video::Layer(_) => "graphics card",
            Video::Software(_) => "software",
        }
    }
}

#[derive(Default)]
struct Pending {
    /// mpv said there may be a frame.
    updated: bool,
    size: (u32, u32),
    quit: bool,
}

#[derive(Default)]
struct Signal {
    lock: Mutex<Pending>,
    changed: Condvar,
}

/// Frame buffers Rune is done with, to draw the next frames into.
#[derive(Default)]
struct Pool(Mutex<Vec<Vec<u8>>>);

impl PlaneRecycler for Pool {
    fn recycle(&self, [pixels, _]: [Vec<u8>; 2]) {
        let mut free = self.0.lock().unwrap();
        if free.len() < 3 {
            free.push(pixels);
        }
    }
}

pub struct Software {
    surface: NativeSurface,
    signal: Arc<Signal>,
    thread: Option<std::thread::JoinHandle<()>>,
}

unsafe extern "C" fn frame_ready(context: *mut c_void) {
    // SAFETY: the pointer is the `Signal` the drawing thread keeps alive past the renderer.
    let signal = unsafe { &*context.cast::<Signal>() };
    signal.lock.lock().unwrap().updated = true;
    signal.changed.notify_one();
}

impl Software {
    fn new(mpv: &Mpv, waker: Waker) -> Result<Software, String> {
        let surface = NativeSurface::new();
        surface.set_waker(waker);
        let signal = Arc::new(Signal::default());
        let renderer = mpv.software_renderer()?;
        let (screen, shared) = (surface.clone(), signal.clone());
        let thread = std::thread::spawn(move || {
            // SAFETY: `shared` is dropped after `renderer`, at the end of this closure.
            unsafe { renderer.on_update(frame_ready, Arc::as_ptr(&shared).cast_mut().cast()) };
            let pool = Arc::new(Pool::default());
            let mut drawn = (0, 0);
            for id in 1.. {
                let size = {
                    let mut pending = shared.lock.lock().unwrap();
                    while !pending.quit && !pending.updated && pending.size == drawn {
                        pending = shared.changed.wait(pending).unwrap();
                    }
                    if pending.quit {
                        break;
                    }
                    pending.updated = false;
                    pending.size
                };
                let (width, height) = size;
                if !(renderer.has_frame() || size != drawn) || width == 0 || height == 0 {
                    continue;
                }
                drawn = size;
                // mpv draws fastest into rows that start on 64-byte boundaries.
                let stride = (width as usize * 4).next_multiple_of(64);
                let mut pixels = pool.0.lock().unwrap().pop().unwrap_or_default();
                pixels.resize(stride * height as usize, 0);
                if renderer.draw(width, height, stride, &mut pixels).is_err() {
                    continue;
                }
                let frame = ByteFrame::new(
                    width,
                    height,
                    Format::Bgrx,
                    ColorInfo::default(),
                    [pixels, Vec::new()],
                );
                screen
                    .push_strided_bytes_with_recycler(
                        StridedByteFrame::new(frame, stride),
                        id,
                        pool.clone(),
                    )
                    .ok();
            }
            drop(renderer);
            drop(shared);
        });
        Ok(Software {
            surface,
            signal,
            thread: Some(thread),
        })
    }
}

impl Drop for Software {
    fn drop(&mut self) {
        self.signal.lock.lock().unwrap().quit = true;
        self.signal.changed.notify_one();
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}

#[cfg(windows)]
mod layer {
    use rune::NativeView;
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    /// The layer beneath Rune's own, which shows mpv's swap chain.
    pub struct Layer {
        pub view: NativeView,
        /// Which layer (Rune makes a new one if the graphics card resets) shows which chain.
        shown: (u64, i64),
        /// Since when a movie has been waiting for the layer.
        missing: Option<Instant>,
    }

    impl Default for Layer {
        fn default() -> Self {
            Layer {
                view: NativeView::new(),
                shown: (0, 0),
                missing: None,
            }
        }
    }

    type Hresult = i32;

    /// Calls the COM method at `slot` of `object`.
    ///
    /// # Safety
    /// `object` must be a live COM object whose method at `slot` takes `args` and returns an HRESULT.
    macro_rules! com {
        ($object:expr, $slot:expr $(, $arg:expr => $ty:ty)*) => {{
            let object: *mut c_void = $object;
            let vtable = *object.cast::<*const *const c_void>();
            let method: unsafe extern "system" fn(*mut c_void $(, $ty)*) -> Hresult =
                std::mem::transmute(*vtable.add($slot));
            method(object $(, $arg)*)
        }};
    }

    // Places in the interfaces' method tables, from dcomp.h.
    const VISUAL_SET_CONTENT: usize = 15;
    const DEVICE_COMMIT: usize = 3;

    impl Layer {
        pub fn missing_for(&mut self) -> Duration {
            if self.view.dcomp_generation() != 0 {
                if let Some(since) = self.missing.take()
                    && std::env::var_os("BACKROW_LOG").is_some()
                {
                    eprintln!("backrow: the layer took {:?}", since.elapsed());
                }
                return Duration::ZERO;
            }
            self.missing.get_or_insert_with(Instant::now).elapsed()
        }

        pub fn attach(&mut self, swapchain: i64) {
            let wanted = (self.view.dcomp_generation(), swapchain);
            if wanted == self.shown || wanted.0 == 0 {
                return;
            }
            let (Some(visual), Some(device)) = (self.view.dcomp_visual(), self.view.dcomp_device())
            else {
                return;
            };
            let content = swapchain as usize as *mut c_void;
            // SAFETY: Rune keeps the visual and its device alive while it reports them, and this
            // is the UI thread, which owns them. The swap chain belongs to mpv's video output,
            // which `force-window` keeps for the player's whole life; the visual takes its own
            // reference to it.
            let done = unsafe {
                com!(visual, VISUAL_SET_CONTENT, content => *mut c_void) >= 0
                    && com!(device, DEVICE_COMMIT) >= 0
            };
            if done {
                self.shown = wanted;
                if std::env::var_os("BACKROW_LOG").is_some() {
                    eprintln!("backrow: mpv's swap chain {swapchain:#x} is in the window");
                }
            }
        }
    }
}
