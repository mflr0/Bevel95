//! Aero's glass behind the bar (the 7 style's Aero look): the screen behind the bar, blurred and
//! coloured as Windows 7's DWM did (`bevel_core::seven::glass`), its reflection over it.
//!
//! The screen is read through Windows' magnifier with the bar left out of the magnifier's own
//! picture (`MagSetWindowFilterList`): the bar stays in screen captures, where it must, for a
//! screen that reaches its person through one (a remote desktop's stream, a virtual machine's
//! window); kept out of them the bar vanished there (the owner, 2026-12-08). The tick reads the
//! screen again, and the glass is made again when it changed.
//! shortcut: Bevel95's own windows by the bar (a tooltip, the Start menu) are blurred into its top
//! rows, where Windows 7 left windows above the bar out; upgrade by leaving them out too.

use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::sync::Mutex;

use bevel_core::fb::{Framebuffer, Rect};
use bevel_core::seven::glass::{self, Colorization, REACH_X, REACH_Y};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::HRGN;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Magnification::{
    MAGIMAGEHEADER, MW_FILTERMODE_EXCLUDE, MagInitialize, MagSetImageScalingCallback, MagSetWindowFilterList,
    MagSetWindowSource, WC_MAGNIFIER,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, LWA_ALPHA, SetLayeredWindowAttributes, WS_CHILD, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_POPUP,
    WS_VISIBLE,
};

use crate::log::log;
use crate::util::wide;

/// The glass last made, and what it was made from.
pub struct Backdrop {
    bar: Rect,
    color: Colorization,
    /// The screen around the bar, the bar left out, as last read.
    around: Framebuffer,
    glass: Framebuffer,
    /// False once `changed` read a new `around`: the glass is made again at the next paint.
    fresh: bool,
}

fn rect(r: &RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// The screen the blur reads around `bar`, kept on `monitor` (Windows repeats the edge pixels).
fn reach(bar: Rect, monitor: Rect) -> Rect {
    let (x, y) = ((bar.x - REACH_X).max(monitor.x), (bar.y - REACH_Y).max(monitor.y));
    let (right, bottom) =
        ((bar.right() + REACH_X).min(monitor.right()), (bar.bottom() + REACH_Y).min(monitor.bottom()));
    Rect::new(x, y, right - x, bottom - y)
}

/// What the magnifier last showed (its callback runs inside `MagSetWindowSource`).
static SHOWN: Mutex<Option<Framebuffer>> = Mutex::new(None);

/// The magnifier's picture, kept as the screen's own pixels: 32-bit, blue first.
unsafe extern "system" fn shown(
    _: HWND,
    src: *mut core::ffi::c_void,
    head: MAGIMAGEHEADER,
    _: *mut core::ffi::c_void,
    _: MAGIMAGEHEADER,
    _: RECT,
    _: RECT,
    _: HRGN,
) -> windows_sys::core::BOOL {
    let (w, h, stride) = (head.width as usize, head.height as usize, head.stride as usize);
    if src.is_null() || stride < 4 * w || head.cbSize < stride * h {
        return 0;
    }
    // SAFETY: the magnifier hands `cbSize` bytes of picture at `src` for the call.
    let bytes = unsafe { std::slice::from_raw_parts(src.cast::<u8>(), head.cbSize) };
    let mut fb = Framebuffer::new(w as i32, h as i32, 0);
    for (y, row) in bytes.chunks_exact(stride).take(h).enumerate() {
        for (x, p) in row.as_chunks::<4>().0.iter().take(w).enumerate() {
            fb.set(x as i32, y as i32, 0xFF00_0000 | u32::from_le_bytes([p[0], p[1], p[2], 0]));
        }
    }
    *SHOWN.lock().unwrap_or_else(|e| e.into_inner()) = Some(fb);
    1
}

/// One magnifier, made for the one size it reads and never resized: the bar it leaves out (null:
/// its filter is set at the next read), and the read it last served.
#[derive(Clone, Copy)]
struct Reader {
    mag: HWND,
    left_out: HWND,
    size: (i32, i32),
    used: u32,
}

const NO_READER: Reader = Reader { mag: null_mut(), left_out: null_mut(), size: (0, 0), used: 0 };

/// The magnifiers' host window (never shown) and one magnifier for each size read lately (the
/// bar's, the previews', a flyout's): making one costs about 90 ms, a read at its size about 5.
#[derive(Clone, Copy)]
struct Mag {
    host: HWND,
    readers: [Reader; 3],
    reads: u32,
}

thread_local! {
    /// The magnifiers; null until made.
    static MAGNIFIER: Cell<Mag> = const { Cell::new(Mag { host: null_mut(), readers: [NO_READER; 3], reads: 0 }) };
    /// Our other windows the glass never shows (Windows 7's previews and box of hidden icons,
    /// which stand over the bar's top rows with their shadow: DWM's glass showed no window above it).
    static ALSO_OUT: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
}

/// Leaves `hwnd` out of every glass read from now on, as the bar is.
pub fn leave_out(hwnd: HWND) {
    ALSO_OUT.with_borrow_mut(|out| {
        if !out.contains(&hwnd) {
            out.push(hwnd);
        }
    });
    refilter();
}

/// Each magnifier's filter is set again at its next read.
fn refilter() {
    let mut m = MAGNIFIER.get();
    for r in &mut m.readers {
        r.left_out = null_mut();
    }
    MAGNIFIER.set(m);
}

/// Takes `hwnd` off the windows left out (before it is destroyed: the magnifier refuses a list
/// that names a window gone).
pub fn let_in(hwnd: HWND) {
    ALSO_OUT.with_borrow_mut(|out| out.retain(|&w| w != hwnd));
    refilter();
}

/// The screen's `r` as it shows, but for the bar and our windows left out (`leave_out`): what
/// Aero Peek's fade begins from (`peek.rs`). None: it could not be read.
pub fn screen(r: Rect) -> Option<Framebuffer> {
    behind(crate::bar::BAR_HWND.load(std::sync::atomic::Ordering::SeqCst) as HWND, r)
}

/// `screen`, other windows `out` left out too (Aero Peek's desktop: every window it hides), read
/// by a magnifier made for it: one that has read takes a new list of windows only later (100 ms
/// later it had, at once it had not: 2026-12-10, Windows 11), so it read them still there.
pub fn screen_without(r: Rect, out: &[HWND]) -> Option<Framebuffer> {
    let host = MAGNIFIER.get().host;
    if host.is_null() || r.w <= 0 || r.h <= 0 {
        return None;
    }
    let bar = crate::bar::BAR_HWND.load(std::sync::atomic::Ordering::SeqCst) as HWND;
    let mut left_out: Vec<HWND> = std::iter::once(bar).chain(ALSO_OUT.with_borrow(|o| o.clone())).chain(out.iter().copied()).collect();
    // SAFETY: our own magnifier, made, given its list and read once, then destroyed; `left_out` holds
    // that many windows; its picture comes back through `shown`, within the call.
    unsafe {
        let mag = CreateWindowExW(0, WC_MAGNIFIER, null(), WS_CHILD | WS_VISIBLE, 0, 0, r.w, r.h, host, null_mut(), GetModuleHandleW(null()), null());
        if mag.is_null() {
            return None;
        }
        let read = MagSetImageScalingCallback(mag, Some(shown)) != 0
            && MagSetWindowFilterList(mag, MW_FILTERMODE_EXCLUDE, left_out.len() as i32, left_out.as_mut_ptr()) != 0
            && MagSetWindowSource(mag, RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }) != 0;
        DestroyWindow(mag);
        let fb = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).take();
        fb.filter(|f| read && f.width == r.w && f.height == r.h)
    }
}

/// The screen's `r` without the window `bar`, read through Windows' magnifier. None: the
/// magnifier could not be made or read (logged).
fn behind(bar: HWND, r: Rect) -> Option<Framebuffer> {
    let mut m = MAGNIFIER.get();
    // SAFETY: plain calls; the class names are valid null-terminated strings, the windows are ours.
    let k = unsafe {
        let module = GetModuleHandleW(null());
        if m.host.is_null() {
            let stat = wide("Static");
            if MagInitialize() != 0 {
                m.host = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW,
                    stat.as_ptr(),
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    module,
                    null(),
                );
            }
            if m.host.is_null() {
                log("Aero: Windows' magnifier could not be made; the bar is drawn as Basic");
                return None;
            }
            SetLayeredWindowAttributes(m.host, 0, 255, LWA_ALPHA);
        }
        // A magnifier whose window changes size after it read once fails inside Windows (an access
        // violation in magnification.dll, 2026-12-09: the bar's read, then a preview's): one is
        // made for each size read instead, in place of the one read least lately.
        m.reads = m.reads.wrapping_add(1);
        let k = match m.readers.iter().position(|x| !x.mag.is_null() && x.size == (r.w, r.h)) {
            Some(k) => k,
            None => {
                let k = (0..m.readers.len()).min_by_key(|&k| if m.readers[k].mag.is_null() { 0 } else { m.readers[k].used }).unwrap_or(0);
                if !m.readers[k].mag.is_null() {
                    DestroyWindow(m.readers[k].mag);
                }
                let mag = CreateWindowExW(0, WC_MAGNIFIER, null(), WS_CHILD | WS_VISIBLE, 0, 0, r.w, r.h, m.host, null_mut(), module, null());
                if mag.is_null() || MagSetImageScalingCallback(mag, Some(shown)) == 0 {
                    log("Aero: Windows' magnifier could not be made; the bar is drawn as Basic");
                    if !mag.is_null() {
                        DestroyWindow(mag);
                    }
                    m.readers[k] = NO_READER;
                    MAGNIFIER.set(m);
                    return None;
                }
                m.readers[k] = Reader { mag, left_out: null_mut(), size: (r.w, r.h), used: 0 };
                k
            }
        };
        m.readers[k].used = m.reads;
        k
    };
    let reader = &mut m.readers[k];
    if reader.left_out != bar {
        let mut out: Vec<HWND> = std::iter::once(bar).chain(ALSO_OUT.with_borrow(|o| o.clone())).collect();
        // SAFETY: `reader.mag` is our magnifier; `out` holds that many windows.
        if unsafe { MagSetWindowFilterList(reader.mag, MW_FILTERMODE_EXCLUDE, out.len() as i32, out.as_mut_ptr()) } == 0 {
            log("Aero: the magnifier would not leave the bar out");
            MAGNIFIER.set(m);
            return None;
        }
        reader.left_out = bar;
    }
    let mag = reader.mag;
    MAGNIFIER.set(m);
    let source = RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
    // SAFETY: `mag` is our magnifier; its picture comes back through `shown`, within the call.
    let read = unsafe { MagSetWindowSource(mag, source) != 0 };
    let fb = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).take();
    fb.filter(|f| read && f.width == r.w && f.height == r.h)
}

/// The glass behind the bar window `hwnd` at `bar` on `monitor` (screen pixels), made again only
/// when the bar moved, the colour changed or `changed` dropped it; with Enable transparency
/// cleared (`clear` false) one opaque colour, nothing read. None: the screen could not be read,
/// and the bar is drawn as Basic.
pub fn glass_for(
    hwnd: HWND,
    bar: &RECT,
    monitor: &RECT,
    color: Colorization,
    clear: bool,
    last: &mut Option<Backdrop>,
) -> Option<Framebuffer> {
    let bar = rect(bar);
    let monitor = rect(monitor);
    // DWM's reflection over the glass, stretched over the bar's screen.
    let reflected = |mut g: Framebuffer| {
        glass::reflect(&mut g, bar.x - monitor.x, bar.y - monitor.y, monitor.w, monitor.h);
        g
    };
    if !clear {
        *last = None;
        return Some(reflected(Framebuffer::new(bar.w.max(0), bar.h.max(0), color.opaque())));
    }
    if let Some(b) = last.as_ref().filter(|b| b.fresh && b.bar == bar && b.color == color) {
        return Some(b.glass.clone());
    }
    let at = reach(bar, monitor);
    // The screen as `changed` last read it while the bar stays, else read now.
    let around = match last.take().filter(|b| b.bar == bar) {
        Some(b) => b.around,
        None => behind(hwnd, at)?,
    };
    let glass = reflected(glass::glass(&around, bar.x - at.x, bar.y - at.y, bar.w, bar.h, &color));
    *last = Some(Backdrop { bar, color, around, glass: glass.clone(), fresh: true });
    Some(glass)
}

/// The glass behind `r` (screen pixels: a preview's frame) on `monitor`, the bar `bar` and the
/// window `leave_out` was given unseen, its reflection laid; with Enable transparency cleared
/// (`clear` false) one opaque colour. None: the screen could not be read.
pub fn glass_at(bar: HWND, r: Rect, monitor: &RECT, color: Colorization, clear: bool) -> Option<Framebuffer> {
    let mut g = bare_glass_at(bar, r, monitor, color, clear)?;
    let monitor = rect(monitor);
    glass::reflect(&mut g, r.x - monitor.x, r.y - monitor.y, monitor.w, monitor.h);
    Some(g)
}

/// `glass_at` without the reflection (a flyout's frame lays its own: `seven::flyout`).
pub fn bare_glass_at(bar: HWND, r: Rect, monitor: &RECT, color: Colorization, clear: bool) -> Option<Framebuffer> {
    if !clear {
        return Some(Framebuffer::new(r.w.max(0), r.h.max(0), color.opaque()));
    }
    let at = reach(r, rect(monitor));
    Some(glass::glass(&behind(bar, at)?, r.x - at.x, r.y - at.y, r.w, r.h, &color))
}

/// What `bare_glass_at` blurs: the screen round `r` on `monitor` (the bar `bar` and the windows
/// `leave_out` was given unseen) and where that is. A window that follows what is behind it
/// compares it with the last one before it blurs again. None: the screen could not be read.
pub fn backdrop_at(bar: HWND, r: Rect, monitor: &RECT) -> Option<(Framebuffer, Rect)> {
    let at = reach(r, rect(monitor));
    Some((behind(bar, at)?, at))
}

/// Whether the screen behind the bar window `hwnd` changed since the glass was made.
pub fn changed(hwnd: HWND, b: &mut Backdrop, monitor: &RECT) -> bool {
    match behind(hwnd, reach(b.bar, rect(monitor))) {
        Some(now) if now != b.around => {
            b.around = now;
            b.fresh = false;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blur_reads_around_the_bar_on_its_monitor() {
        let monitor = Rect::new(0, 0, 1920, 1080);
        assert_eq!(reach(Rect::new(0, 1040, 1920, 40), monitor), Rect::new(0, 1033, 1920, 47));
        assert_eq!(reach(Rect::new(100, 0, 500, 40), monitor), Rect::new(90, 0, 520, 47));
    }

    /// Two sizes read in turn, as the bar's glass and a preview's are: a magnifier resized after a
    /// read failed inside Windows (2026-12-09). It reads the screen and touches nothing.
    #[test]
    fn the_glass_reads_two_sizes_in_turn() {
        let stat = wide("Static");
        // SAFETY: a window of ours, never shown, stands for the bar.
        let bar = unsafe {
            CreateWindowExW(WS_EX_TOOLWINDOW, stat.as_ptr(), null(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), GetModuleHandleW(null()), null())
        };
        let sizes = [Rect::new(0, 0, 640, 47), Rect::new(0, 0, 210, 150)];
        // No magnifier where no desktop shows (a service's session): nothing to try.
        if behind(bar, sizes[0]).is_some() {
            for i in 1..40 {
                let r = sizes[i % 2];
                let fb = behind(bar, r).expect("read again");
                assert_eq!((fb.width, fb.height), (r.w, r.h));
            }
        }
        // SAFETY: ours.
        unsafe { DestroyWindow(bar) };
    }
}
