//! Posters, backdrops and addons' logos: asked for when they're first drawn, newest first, and kept
//! decoded while there's room.

use crate::addons::Addons;
use rune::{Image, ImageCache, ImageLimits, Pixels, SurfaceFit, Waker};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const WORKERS: usize = 6;
/// Scrolling fast past more than this lets the oldest go unasked.
const MAX_WAITING: usize = 120;
const MAX_DECODED_BYTES: usize = 120 * 1024 * 1024;
/// A picture that didn't come is asked for again after this.
const TRY_AGAIN: Duration = Duration::from_secs(60);

/// A picture is new for this long after it came: longer than its fade.
const FADES: Duration = Duration::from_secs(1);

/// The size a kind of picture is drawn at, in points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Size {
    Poster,
    Backdrop,
    Thumbnail,
    /// What Home offers to carry on with.
    Still,
    AddonLogo,
}

impl Size {
    fn points(self) -> [f32; 2] {
        match self {
            Size::Poster => [180.0, 270.0],
            Size::Backdrop => [1280.0, 720.0],
            Size::Thumbnail => [180.0, 102.0],
            Size::Still => [272.0, 153.0],
            Size::AddonLogo => [40.0, 40.0],
        }
    }

    pub fn fit(self) -> SurfaceFit {
        match self {
            Size::Poster | Size::Backdrop | Size::Thumbnail | Size::Still => SurfaceFit::Fill,
            Size::AddonLogo => SurfaceFit::Fit,
        }
    }
}

pub type Want = (String, Size);

/// What came of asking for a picture: its bytes, unless it couldn't be had.
pub type Arrived = (Want, Option<Vec<u8>>);

pub enum Picture {
    OnItsWay,
    Here {
        pixels: Pixels,
        /// It was waited for, and came just now.
        is_new: bool,
    },
    /// Show the name instead.
    None,
}

enum Kept {
    Asked,
    /// With when it was first ready to show, once it is.
    Image(Image, Option<Instant>),
    Failed(Instant),
}

struct Queue {
    wants: Mutex<Vec<Want>>,
    more: Condvar,
}

pub struct Pictures {
    /// A picture has been decoded, or couldn't be had, since `any_new` was last asked.
    decoded: Arc<AtomicBool>,
    cache: ImageCache,
    /// Each with when it was last drawn, by `drawn`.
    kept: RefCell<HashMap<Want, (Kept, u64)>>,
    drawn: Cell<u64>,
    queue: Arc<Queue>,
}

impl Pictures {
    /// `arrived` hears of each picture on a thread of its own.
    pub fn new(
        addons: &Arc<Addons>,
        waker: Waker,
        arrived: impl Fn(Arrived) + Clone + Send + 'static,
    ) -> Pictures {
        let queue = Arc::new(Queue {
            wants: Mutex::default(),
            more: Condvar::new(),
        });
        for _ in 0..WORKERS {
            let (queue, addons, arrived) = (queue.clone(), addons.clone(), arrived.clone());
            std::thread::spawn(move || {
                loop {
                    let want = {
                        let wants = queue.wants.lock().unwrap();
                        let mut wants = queue
                            .more
                            .wait_while(wants, |wants| wants.is_empty())
                            .unwrap();
                        // The one big picture before the many small ones.
                        let big = wants.iter().rposition(|(_, size)| *size == Size::Backdrop);
                        let next = big.unwrap_or(wants.len() - 1);
                        wants.remove(next)
                    };
                    let bytes = addons.image(&want.0).ok();
                    arrived((want, bytes));
                }
            });
        }
        let decoded = Arc::new(AtomicBool::new(false));
        let tell = decoded.clone();
        let ready: Waker = Arc::new(move || {
            tell.store(true, Ordering::Release);
            waker();
        });
        Pictures {
            decoded,
            cache: ImageCache::new(ready)
                .with_default_limits(ImageLimits::new().with_first_frame_only(true)),
            kept: RefCell::default(),
            drawn: Cell::new(0),
            queue,
        }
    }

    /// Whether pictures became ready to show since this was last asked.
    pub fn any_new(&self) -> bool {
        self.decoded.swap(false, Ordering::AcqRel)
    }

    /// The picture at an address, asked for if it isn't here.
    pub fn get(&self, address: &str, size: Size) -> Picture {
        let now = self.drawn.get() + 1;
        self.drawn.set(now);
        let want = (address.to_string(), size);
        let mut kept = self.kept.borrow_mut();
        if let Some((what, drawn)) = kept.get_mut(&want) {
            *drawn = now;
            match what {
                Kept::Asked => return Picture::OnItsWay,
                Kept::Image(image, _) if image.error().is_some() => return Picture::None,
                Kept::Image(image, ready) => {
                    return match image.size() {
                        Some([_, height]) if height > 0 => Picture::Here {
                            pixels: image.pixels().clone(),
                            is_new: ready.get_or_insert_with(Instant::now).elapsed() < FADES,
                        },
                        _ => Picture::OnItsWay,
                    };
                }
                Kept::Failed(at) if at.elapsed() < TRY_AGAIN => return Picture::None,
                Kept::Failed(_) => {}
            }
        }
        kept.insert(want.clone(), (Kept::Asked, now));
        let mut wants = self.queue.wants.lock().unwrap();
        wants.push(want);
        if wants.len() > MAX_WAITING {
            let old = wants.remove(0);
            kept.remove(&old);
        }
        self.queue.more.notify_one();
        Picture::OnItsWay
    }

    pub fn arrived(&self, (want, bytes): Arrived, scale: f32) {
        let mut kept = self.kept.borrow_mut();
        let drawn = kept.get(&want).map_or(0, |(_, drawn)| *drawn);
        let what = match bytes {
            Some(bytes) => {
                let (points, fit) = (want.1.points(), want.1.fit());
                let image = self.cache.load_resized(bytes, points, scale, fit);
                // Otherwise the cache says when it is.
                if image.size().is_some() || image.error().is_some() {
                    self.decoded.store(true, Ordering::Release);
                }
                Kept::Image(image, None)
            }
            None => {
                // Its name shows instead.
                self.decoded.store(true, Ordering::Release);
                Kept::Failed(Instant::now())
            }
        };
        kept.insert(want, (what, drawn));
        make_room(&mut kept);
    }
}

/// Lets go of the pictures not drawn for longest.
fn make_room(kept: &mut HashMap<Want, (Kept, u64)>) {
    let bytes = |what: &Kept| match what {
        Kept::Image(image, _) => image.decoded_bytes(),
        _ => 0,
    };
    let mut total: usize = kept.values().map(|(what, _)| bytes(what)).sum();
    if total <= MAX_DECODED_BYTES {
        return;
    }
    let mut oldest: Vec<_> = kept
        .iter()
        .filter(|(_, (what, _))| matches!(what, Kept::Image(..)))
        .map(|(want, (what, drawn))| (*drawn, want.clone(), bytes(what)))
        .collect();
    oldest.sort_unstable_by_key(|(drawn, ..)| *drawn);
    for (_, want, size) in oldest {
        // Some room to spare, so this isn't needed again at the next picture.
        if total <= MAX_DECODED_BYTES / 4 * 3 {
            break;
        }
        kept.remove(&want);
        total -= size;
    }
}
