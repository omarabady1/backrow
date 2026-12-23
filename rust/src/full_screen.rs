//! Keeps the desktop from showing for a moment when the window starts or stops filling the screen.
//!
//! Windows drops a window's picture when its title bar and borders go or come back, and shows what
//! is behind the window until the next picture is drawn. So for that moment a black window stands
//! right behind this one.

/// Called on the UI thread, before the window starts or stops filling the screen.
#[cfg(not(windows))]
pub fn about_to_change(_filling: bool) {}

#[cfg(windows)]
pub use windows::about_to_change;

#[cfg(windows)]
mod windows {
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Monitor {
        size: u32,
        whole: Rect,
        work: Rect,
        flags: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetActiveWindow() -> Handle;
        fn CreateWindowExW(
            ex_style: u32,
            class: *const u16,
            name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: Handle,
            menu: Handle,
            instance: Handle,
            param: *const c_void,
        ) -> Handle;
        fn SetWindowPos(
            window: Handle,
            after: Handle,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            flags: u32,
        ) -> i32;
        fn GetForegroundWindow() -> Handle;
        fn GetWindowRect(window: Handle, rect: *mut Rect) -> i32;
        fn MonitorFromWindow(window: Handle, flags: u32) -> Handle;
        fn GetMonitorInfoW(monitor: Handle, info: *mut Monitor) -> i32;
        fn ShowWindow(window: Handle, how: i32) -> i32;
        fn SetTimer(
            window: Handle,
            id: usize,
            ms: u32,
            done: unsafe extern "system" fn(Handle, u32, usize, u32),
        ) -> usize;
        fn KillTimer(window: Handle, id: usize) -> i32;
        fn UpdateWindow(window: Handle) -> i32;
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmFlush() -> i32;
    }

    const WS_POPUP: u32 = 0x8000_0000;
    /// A `Static` window filled with black.
    const SS_BLACKRECT: u32 = 4;
    /// Neither in the taskbar nor among the windows Alt+Tab goes through.
    const WS_EX_TOOLWINDOW: u32 = 0x80;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
    const SWP_NOACTIVATE: u32 = 0x10;
    const SWP_SHOWWINDOW: u32 = 0x40;
    const SW_HIDE: i32 = 0;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;

    /// How long the black window stays. The picture is mostly back within a third of a second, but a
    /// busy PC has taken over a second. Behind a window that fills the screen, nobody sees it, so
    /// there it can stay. Otherwise its edges would show.
    const STAYS_FILLING_MS: u32 = 4000;
    const STAYS_MS: u32 = 600;
    const LOOKS_EVERY_MS: u32 = 50;

    thread_local! {
        static BACKDROP: Cell<Handle> = const { Cell::new(null_mut()) };
        /// The window it stands behind, and when it goes.
        static BEHIND: Cell<(Handle, Option<Instant>)> = const { Cell::new((null_mut(), None)) };
        /// Where the window was before it filled the screen.
        static WAS_AT: Cell<Rect> = const { Cell::new(Rect { left: 0, top: 0, right: 0, bottom: 0 }) };
    }

    pub fn about_to_change(filling: bool) {
        // SAFETY: plain calls about this thread's own windows, with pointers to live locals.
        unsafe {
            let window = GetActiveWindow();
            if window.is_null() {
                return;
            }
            let at = if filling {
                let mut was_at = Rect::default();
                GetWindowRect(window, &mut was_at);
                WAS_AT.set(was_at);
                let mut monitor = Monitor {
                    size: size_of::<Monitor>() as u32,
                    ..Monitor::default()
                };
                GetMonitorInfoW(
                    MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
                    &mut monitor,
                );
                monitor.whole
            } else {
                WAS_AT.get()
            };
            if at.right > at.left {
                let stays = if filling { STAYS_FILLING_MS } else { STAYS_MS };
                put_behind(window, at, Duration::from_millis(stays.into()));
            }
        }
    }

    /// Shows the black window at `at`, right behind `window`.
    ///
    /// # Safety
    /// `window` must be a window of this thread.
    unsafe fn put_behind(window: Handle, at: Rect, stays: Duration) {
        // SAFETY: the class name ends in a zero, and the black window lives as long as the app.
        unsafe {
            if BACKDROP.get().is_null() {
                let class: Vec<u16> = "Static\0".encode_utf16().collect();
                BACKDROP.set(CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    class.as_ptr(),
                    null(),
                    WS_POPUP | SS_BLACKRECT,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null(),
                ));
            }
            let backdrop = BACKDROP.get();
            if backdrop.is_null() {
                return;
            }
            let (width, height) = (at.right - at.left, at.bottom - at.top);
            let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            SetWindowPos(backdrop, window, at.left, at.top, width, height, how);
            UpdateWindow(backdrop);
            // It has to be on screen before the window's own picture goes.
            DwmFlush();
            BEHIND.set((window, Some(Instant::now() + stays)));
            SetTimer(backdrop, 1, LOOKS_EVERY_MS, put_away);
        }
    }

    unsafe extern "system" fn put_away(backdrop: Handle, _: u32, timer: usize, _: u32) {
        let (window, until) = BEHIND.get();
        // SAFETY: Windows calls this with the window and timer from `put_behind`.
        unsafe {
            // Once people go to another window, or put this one away, it would be in their way.
            let in_front = GetForegroundWindow() == window;
            if in_front && until.is_some_and(|until| Instant::now() < until) {
                return;
            }
            KillTimer(backdrop, timer);
            ShowWindow(backdrop, SW_HIDE);
        }
    }
}
