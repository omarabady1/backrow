//! Keeps the desktop from showing for a moment when the window fills the screen (Windows).

/// Called before the window starts or stops filling the screen, on the UI thread.
#[cfg(not(windows))]
pub fn about_to_change(_filling: bool) {}

#[cfg(windows)]
pub use windows::about_to_change;

#[cfg(windows)]
mod windows {
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Default)]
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
        fn SetClassLongPtrW(window: Handle, index: i32, value: isize) -> usize;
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

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetStockObject(which: i32) -> Handle;
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(window: Handle, which: u32, value: *const i32, size: u32) -> i32;
        fn DwmFlush() -> i32;
    }

    thread_local! {
        static CURTAIN: Cell<Handle> = const { Cell::new(null_mut()) };
    }

    unsafe extern "system" fn curtain_away(window: Handle, _: u32, id: usize, _: u32) {
        unsafe {
            KillTimer(window, id);
            ShowWindow(window, 0);
        }
    }

    pub fn about_to_change(filling: bool) {
        // For the trial on Windows: which of the remedies to use.
        let ways = std::env::var("BACKROW_FULL").unwrap_or_default();
        unsafe {
            let window = GetActiveWindow();
            if window.is_null() {
                return;
            }
            if ways.contains('b') {
                SetClassLongPtrW(window, -10, GetStockObject(4) as isize);
            }
            if ways.contains('t') {
                DwmSetWindowAttribute(window, 3, &1, 4);
            }
            if ways.contains('c') && filling {
                curtain(window);
            }
        }
    }

    /// A black window as large as the screen, right behind this one.
    unsafe fn curtain(window: Handle) {
        unsafe {
            let mut monitor = Monitor {
                size: size_of::<Monitor>() as u32,
                ..Monitor::default()
            };
            if GetMonitorInfoW(MonitorFromWindow(window, 2), &mut monitor) == 0 {
                return;
            }
            let mut curtain = CURTAIN.get();
            if curtain.is_null() {
                let class: Vec<u16> = "Static\0".encode_utf16().collect();
                // A tool window that never takes the focus; a popup, filled with black.
                curtain = CreateWindowExW(
                    0x0800_0080,
                    class.as_ptr(),
                    null(),
                    0x8000_0004,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null(),
                );
                CURTAIN.set(curtain);
            }
            let at = &monitor.whole;
            let (width, height) = (at.right - at.left, at.bottom - at.top);
            // Shown without being activated.
            SetWindowPos(curtain, window, at.left, at.top, width, height, 0x50);
            UpdateWindow(curtain);
            DwmFlush();
            SetTimer(curtain, 1, 600, curtain_away);
        }
    }
}
