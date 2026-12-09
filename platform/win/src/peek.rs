//! Aero Peek (Windows 7's style under Aero): the pointer resting on a window's preview shows that
//! window alone over the desktop; resting on the bar's Show desktop button shows the desktop. DWM
//! does it with Explorer's own undocumented call (dwmapi's ordinal 113: on, the window shown, the
//! window kept in front, the kind, a reserved word); our bar, previews and desktop stay, as they
//! carry DWMWA_EXCLUDED_FROM_PEEK. Since Windows 8 DWM hides the other windows where Windows 7
//! left their glass outlines.
//!
//! A peek outlives the process that began it (tried 2026-12-09 on Windows 11): the bar ends it at
//! its exit (`end`), and the watcher (restore-taskbar.exe) after the bar's process ends, whatever
//! way it ended.

use std::cell::RefCell;
use std::ptr::null_mut;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXCLUDED_FROM_PEEK, DwmSetWindowAttribute};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, KillTimer, SetTimer};

use crate::util::wide;

/// What the pointer rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A window's preview: that window.
    Window(HWND),
    /// The Show desktop button.
    Desktop,
}

/// How long the pointer rests before the peek (the VM's films at 100%, about 23 ms a frame: the
/// other windows began to go 300 ms after it came onto a preview, 580 ms onto Show desktop).
const WINDOW_AFTER_MS: u32 = 300;
const DESKTOP_AFTER_MS: u32 = 580;

struct State {
    /// The target waiting for its timer, the one shown.
    pending: Option<Target>,
    shown: Option<Target>,
    timer: usize,
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State { pending: None, shown: None, timer: 0 }) };
}

type Activate = unsafe extern "system" fn(on: i32, shown: HWND, in_front: HWND, kind: u32, reserved: usize) -> i32;

/// DWM's call, found once (None: this Windows has no such entry).
fn activate() -> Option<Activate> {
    static CALL: OnceLock<Option<Activate>> = OnceLock::new();
    *CALL.get_or_init(|| {
        let name = wide("dwmapi.dll");
        // SAFETY: a system library, kept loaded; ordinal 113 has this signature since Windows 8.
        unsafe {
            let lib = LoadLibraryW(name.as_ptr());
            if lib.is_null() {
                return None;
            }
            GetProcAddress(lib, 113 as _).map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Activate>(f))
        }
    })
}

/// Keeps `hwnd` (one of ours) in sight through every peek.
pub fn keep(hwnd: HWND) {
    let yes: i32 = 1;
    // SAFETY: our own window and a sized value.
    unsafe { DwmSetWindowAttribute(hwnd, DWMWA_EXCLUDED_FROM_PEEK as u32, (&yes as *const i32).cast(), 4) };
}

/// The pointer rests on `t` from now: its peek after the wait, at once while another shows.
pub fn rest(t: Target) {
    let peeking = STATE.with_borrow_mut(|s| {
        if s.pending == Some(t) || s.shown == Some(t) {
            return None;
        }
        stop(s);
        Some(s.shown.is_some())
    });
    match peeking {
        Some(true) => show(t),
        Some(false) => {
            let ms = if t == Target::Desktop { DESKTOP_AFTER_MS } else { WINDOW_AFTER_MS };
            // SAFETY: a timer of this thread, which pumps messages; `fire` is its procedure.
            let timer = unsafe { SetTimer(null_mut(), 0, ms, Some(fire)) };
            STATE.with_borrow_mut(|s| {
                s.pending = Some(t);
                s.timer = timer;
            });
        }
        None => {}
    }
}

/// The pointer left the Show desktop button (`desktop`) or the previews: their peek ends, or is
/// no longer waited for.
pub fn leave(desktop: bool) {
    let ours = |t: Option<Target>| t.is_some_and(|t| (t == Target::Desktop) == desktop);
    if STATE.with_borrow(|s| ours(s.pending) || ours(s.shown)) {
        end();
    }
}

/// Every peek ends (a press, the previews gone, the bar's exit).
pub fn end() {
    let shown = STATE.with_borrow_mut(|s| {
        stop(s);
        s.shown.take()
    });
    if let (Some(t), Some(call)) = (shown, activate()) {
        // SAFETY: DWM's call, ending its peek.
        unsafe { call(0, null_mut(), null_mut(), kind(t), 0) };
    }
}

fn stop(s: &mut State) {
    s.pending = None;
    if s.timer != 0 {
        // SAFETY: a timer of this thread's.
        unsafe { KillTimer(null_mut(), s.timer) };
        s.timer = 0;
    }
}

unsafe extern "system" fn fire(_: HWND, _: u32, _: usize, _: u32) {
    let t = STATE.with_borrow_mut(|s| {
        let t = s.pending;
        stop(s);
        t
    });
    if let Some(t) = t {
        show(t);
    }
}

fn kind(t: Target) -> u32 {
    if t == Target::Desktop { 1 } else { 3 }
}

fn show(t: Target) {
    let Some(call) = activate() else { return };
    let bar = crate::bar::BAR_HWND.load(std::sync::atomic::Ordering::SeqCst) as HWND;
    let shown = match t {
        Target::Window(w) => w,
        Target::Desktop => {
            let progman = wide("Progman");
            // SAFETY: a valid class name.
            unsafe { FindWindowW(progman.as_ptr(), std::ptr::null()) }
        }
    };
    // SAFETY: DWM's call on windows it checks itself.
    if unsafe { call(1, shown, bar, kind(t), 0) } >= 0 {
        STATE.with_borrow_mut(|s| s.shown = Some(t));
    }
}
