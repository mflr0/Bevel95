//! Windows 7's Jump List on a slot of the bar (2026-12-09), which a right-click on a program's slot
//! opens under the 7 style (with Shift held, the window menu still opens, as in Windows 7): the
//! program's name starts it again, "Pin this program to taskbar" makes its shortcut in Quick
//! Launch's folder (the 7 style's pinned programs), "Unpin this program from taskbar" sends that
//! shortcut to the Recycle Bin, "Close window" / "Close all windows" closes its windows as their
//! own Close would. Laid out and painted by the core (`bevel_core::seven::jump`), in a layered
//! window that fades in as it rises and fades out as it sinks, as Windows 7's. Like the box of
//! hidden icons it takes the keyboard focus: Esc closes it, and so does a press anywhere else.
//! Under Aero it wears DWM's frame and shadow over the glass behind it, read when it opens.

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use std::time::Instant;

use bevel_core::fb::{Framebuffer, Icon, Rect};
use bevel_core::scale::Scale;
use bevel_core::seven::jump::{self, JumpLayout};
use bevel_core::seven::{flyout, overflow};
use bevel_core::window_menu::{GroupCommand, WindowCommand};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, IsWindow, KillTimer, SW_SHOWNOACTIVATE, SetForegroundWindow,
    SetTimer, ShowWindow, WA_INACTIVE, WM_ACTIVATE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_TIMER,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::bar::BAR_HWND;
use crate::log::log_win32;
use crate::util::{point, take_focus, wide};
use crate::window_list;

pub const JUMP_CLASS: &str = "Bevel95JumpList";

/// The program a list is about, as the bar knows it when the list opens.
pub struct Program {
    /// Its name: its pinned shortcut's, else its program file's description.
    pub name: String,
    /// Its picture (the bar's, shrunk to the list's size).
    pub icon: Option<Icon>,
    /// What its name starts: its pinned shortcut, else its program file.
    pub start: String,
    /// Its program file, when it is one (what "Pin this program to taskbar" makes a shortcut to).
    pub file: Option<String>,
    /// Its pinned shortcut, if it is pinned.
    pub pinned: Option<String>,
    /// Its windows on the bar.
    pub windows: Vec<u64>,
    /// Its slot, on the screen.
    pub slot: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Start,
    Pin,
    Unpin,
    Close,
}

struct Open {
    hwnd: HWND,
    program: Program,
    entries: Vec<Entry>,
    lines: Vec<(Option<Icon>, String)>,
    layout: JumpLayout,
    factor: Scale,
    /// The list's window at its place, on the screen (under Aero the shadow is round it).
    rect: Rect,
    /// Under Aero: the glass behind the window (without its reflection) and its screen.
    aero: Option<(Framebuffer, Rect)>,
    previous: HWND,
    hot: Option<usize>,
    pressed: Option<usize>,
    tracking: bool,
    /// Opening (true) or closing, since when; `None` at rest.
    motion: Option<(bool, Instant)>,
    /// How many rows below its place the window stands now.
    sunk: i32,
    /// The picture over black and its coverage (painted again when the light moves).
    picture: Option<(Framebuffer, Vec<u8>)>,
}

/// The list's motion timer and its tick.
const MOTION: usize = 1;
const MOTION_MS: u32 = 15;

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

fn with_open<R>(f: impl FnOnce(&mut Open) -> R) -> Option<R> {
    OPEN.with(|cell| cell.try_borrow_mut().ok().and_then(|mut open| open.as_mut().map(f)))
}

/// A list shows (or is closing); also true while the list's own code runs.
pub fn is_open() -> bool {
    OPEN.with(|cell| !cell.try_borrow().is_ok_and(|o| o.is_none()))
}

/// The entries Windows 7 gives `p`, and their words.
fn entries_of(p: &Program) -> Vec<(Entry, String)> {
    let mut out = vec![(Entry::Start, p.name.clone())];
    match (&p.pinned, &p.file) {
        (Some(_), _) => out.push((Entry::Unpin, jump::UNPIN.into())),
        (None, Some(_)) => out.push((Entry::Pin, jump::PIN.into())),
        (None, None) => {}
    }
    match p.windows.len() {
        0 => {}
        1 => out.push((Entry::Close, jump::CLOSE_ONE.into())),
        _ => out.push((Entry::Close, jump::CLOSE_ALL.into())),
    }
    out
}

/// Opens the list of `program` over its slot (an open one goes at once).
pub fn open(owner: HWND, program: Program) {
    destroy();
    let Some((dpi, factor, aero, bar_top, monitor, color, clear)) = crate::bar::with_app(|app| {
        Some((app.seven_menu_dpi()?, app.seven_factor(), app.aero_glass(), app.bar_top_on_screen(), app.monitor, app.seven_color, app.seven_transparency))
    })
    .flatten() else {
        return;
    };
    let screen = Rect::new(monitor.left, monitor.top, monitor.right - monitor.left, monitor.bottom - monitor.top);
    let (entries, words): (Vec<Entry>, Vec<String>) = entries_of(&program).into_iter().unzip();
    let lines_of = |l: &JumpLayout| words.iter().enumerate().map(|(i, w)| (if i == 0 { program.icon.clone() } else { entry_icon(entries[i], l.icons[i].w) }, w.clone())).collect::<Vec<_>>();
    let texts: Vec<&str> = words.iter().map(String::as_str).collect();
    let centre = program.slot.x + program.slot.w / 2;
    let glass_at = |rect: Rect| crate::glass::bare_glass_at(BAR_HWND.load(Ordering::SeqCst) as HWND, rect, &monitor, color, clear);
    let aero_layout = aero.then(|| jump::layout(dpi, &texts, flyout::border(dpi)));
    let aero_place = aero_layout.as_ref().and_then(|l| {
        let (x, y) = overflow::place(centre, bar_top - overflow::aero_gap(dpi), l.width, l.height, screen);
        let rect = Rect::new(x, y, l.width, l.height);
        glass_at(rect).map(|g| (l.clone(), rect, g))
    });
    let (layout, rect, aero, factor) = match aero_place {
        Some((l, rect, glass)) => (l, rect, Some((glass, screen)), Scale::ONE),
        None => {
            let l = jump::layout(dpi, &texts, 1);
            let (w, h) = (factor.len(l.width), factor.len(l.height));
            let (x, y) = overflow::place(centre, bar_top, w, h, screen);
            (l, Rect::new(x, y, w, h), None, factor)
        }
    };
    let lines = lines_of(&layout);
    let at = window_rect(rect, aero.is_some());
    let class = wide(JUMP_CLASS);
    // SAFETY: a registered class; owned by the bar so it stays above it; the previous foreground
    // window is only remembered.
    let (hwnd, previous) = unsafe {
        let previous = GetForegroundWindow();
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            class.as_ptr(),
            null(),
            WS_POPUP,
            at.x,
            at.y,
            at.w,
            at.h,
            owner,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        (hwnd, previous)
    };
    if hwnd.is_null() {
        log_win32("CreateWindowExW(Jump List)");
        return;
    }
    crate::glass::leave_out(hwnd);
    let sunk = jump::sunk(dpi, 0.0);
    OPEN.with(|cell| {
        *cell.borrow_mut() = Some(Open {
            hwnd,
            program,
            entries,
            lines,
            layout,
            factor,
            rect,
            aero,
            previous,
            hot: None,
            pressed: None,
            tracking: false,
            motion: Some((true, Instant::now())),
            sunk,
            picture: None,
        })
    });
    present(0);
    // SAFETY: our own window and timer.
    unsafe {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        take_focus(hwnd);
        SetTimer(hwnd, MOTION, MOTION_MS, None);
    }
    crate::monitor_lines::raise();
}

/// The picture of an entry that is not the program's own: the pin, the unpin, the close.
fn entry_icon(entry: Entry, n: i32) -> Option<Icon> {
    let which = match entry {
        Entry::Unpin => 0,
        Entry::Pin => 1,
        Entry::Close => 2,
        Entry::Start => return None,
    };
    Some(bevel_core::style_pictures::seven_jump(which, n))
}

/// The layered window of a list at `rect`: under Aero DWM's shadow round it.
fn window_rect(rect: Rect, aero: bool) -> Rect {
    if !aero {
        return rect;
    }
    let [left, top, right, bottom] = flyout::SHADOW;
    Rect::new(rect.x - left, rect.y - top, rect.w + left + right, rect.h + top + bottom)
}

/// The list closes as Windows 7's: it fades out as it sinks (a press elsewhere, Esc, an entry
/// chosen). Nothing if none is open or it is closing already.
pub fn close() {
    let started = with_open(|o| {
        if o.motion.is_some_and(|(opening, _)| !opening) {
            return None;
        }
        // Closing from where the opening got to.
        let shown = o.motion.map_or(1.0, |(_, at)| jump::shown(true, at.elapsed().as_secs_f32() * 1000.0));
        let back = (1.0 - shown).clamp(0.0, 1.0).sqrt() * jump::MOTION_MS;
        o.motion = Some((false, Instant::now() - std::time::Duration::from_secs_f32(back / 1000.0)));
        Some(o.hwnd)
    })
    .flatten();
    if let Some(hwnd) = started {
        // SAFETY: our own window and timer (setting it again only restarts its count).
        unsafe { SetTimer(hwnd, MOTION, MOTION_MS, None) };
    }
}

/// The list goes at once, without its fade.
fn destroy() {
    let Some(open) = OPEN.with(|cell| cell.try_borrow_mut().ok().and_then(|mut o| o.take())) else {
        return;
    };
    crate::glass::let_in(open.hwnd);
    // SAFETY: our own window.
    unsafe { DestroyWindow(open.hwnd) };
}

/// One step of the motion: the list shows as much of itself as the time says, that far below its
/// place; at the end of the opening it rests, at the end of the closing it goes.
fn step(hwnd: HWND) {
    let Some((opening, shown)) = with_open(|o| o.motion.map(|(opening, at)| (opening, jump::shown(opening, at.elapsed().as_secs_f32() * 1000.0)))).flatten() else {
        // SAFETY: our own window and timer.
        unsafe { KillTimer(hwnd, MOTION) };
        return;
    };
    let done = if opening { shown >= 1.0 } else { shown <= 0.0 };
    if done && !opening {
        destroy();
        return;
    }
    with_open(|o| {
        o.sunk = o.factor.len(jump::sunk(o.layout.dpi, shown));
        if done {
            o.motion = None;
        }
    });
    present((shown * 255.0).round() as u8);
    if done {
        // SAFETY: our own window and timer.
        unsafe { KillTimer(hwnd, MOTION) };
    }
}

/// Gives the list its picture at `alpha`, where it stands now (`Open::sunk` below its place).
fn present(alpha: u8) {
    with_open(|o| {
        let at = window_rect(o.rect, o.aero.is_some());
        if o.picture.is_none() {
            o.picture = Some(picture(o, at));
        }
        let Some((over_black, coverage)) = &o.picture else { return };
        crate::layered::present_faded(o.hwnd, Rect::new(at.x, at.y + o.sunk, at.w, at.h), over_black, coverage, alpha);
    });
}

/// The list's picture over black and its coverage: under Aero DWM's frame and shadow round the face
/// (`layered::coverage_of`), under Basic the face enlarged by the factor, wholly the window's.
fn picture(o: &Open, at: Rect) -> (Framebuffer, Vec<u8>) {
    match &o.aero {
        Some((glass, screen)) => {
            let draw = |fb: &mut Framebuffer| {
                let on_screen = (o.rect.x - screen.x, o.rect.y - screen.y);
                jump::paint_aero(fb, &o.layout, &o.lines, o.hot, glass, on_screen, (screen.w, screen.h));
            };
            let coverage = crate::layered::coverage_of(at.w, at.h, draw);
            let mut over_black = Framebuffer::new(at.w, at.h, 0xFF00_0000);
            draw(&mut over_black);
            (over_black, coverage)
        }
        None => {
            let mut fb = Framebuffer::new(o.layout.width, o.layout.height, 0xFF00_0000);
            jump::paint(&mut fb, &o.layout, &o.lines, o.hot);
            let big = o.factor.enlarge(&fb);
            let coverage = vec![255; (big.width * big.height) as usize];
            (big, coverage)
        }
    }
}

/// A point of the list's window (pixels from its corner as it stands now) in its layout's pixels;
/// `None` in the shadow.
fn in_layout(o: &Open, x: i32, y: i32) -> Option<(i32, i32)> {
    let (x, y) = if o.aero.is_some() { (x - flyout::SHADOW[0], y - flyout::SHADOW[1]) } else { (x, y) };
    let (x, y) = (o.factor.old_in(x, o.layout.width), o.factor.old_in(y - o.sunk, o.layout.height));
    Rect::new(0, 0, o.layout.width, o.layout.height).contains(x, y).then_some((x, y))
}

/// The entry under a point of the window (`None`: none, or the list is closing).
fn entry_at(o: &Open, x: i32, y: i32) -> Option<usize> {
    if o.motion.is_some_and(|(opening, _)| !opening) {
        return None;
    }
    in_layout(o, x, y).and_then(|(x, y)| jump::entry_at(&o.layout, x, y))
}

/// The pointer moved over the list: the entry under it lights.
fn mouse_move(hwnd: HWND, x: i32, y: i32) {
    let arm = with_open(|o| !std::mem::replace(&mut o.tracking, true)).unwrap_or(false);
    if arm {
        let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
        // SAFETY: a correctly sized struct for our own window.
        unsafe { TrackMouseEvent(&mut track) };
    }
    let hot = with_open(|o| entry_at(o, x, y)).flatten();
    light(hot);
}

/// `hot` lights (none: none); the list is painted again if that changed.
fn light(hot: Option<usize>) {
    let changed = with_open(|o| {
        if o.hot == hot {
            return None;
        }
        o.hot = hot;
        o.picture = None;
        Some(o.motion.is_none())
    })
    .flatten();
    // While it moves the next step shows it.
    if changed == Some(true) {
        present(255);
    }
}

/// The left button came up on entry `i` it went down on: the list closes and the entry is done.
fn choose(i: usize) {
    let Some((entry, program)) = with_open(|o| {
        let p = &o.program;
        Some((*o.entries.get(i)?, Program { name: p.name.clone(), icon: None, start: p.start.clone(), file: p.file.clone(), pinned: p.pinned.clone(), windows: p.windows.clone(), slot: p.slot }))
    })
    .flatten() else {
        return;
    };
    close();
    match entry {
        Entry::Start => window_list::launch(&program.start),
        Entry::Pin => {
            if let (Some(dir), Some(file)) = (crate::quick_launch::folder(), program.file) {
                crate::file_ops::create_named_shortcut(dir, program.name, file, |_| crate::quick_launch::read_again());
            }
        }
        Entry::Unpin => {
            if let Some(link) = program.pinned {
                let target = crate::file_ops::Target { id: link, name: program.name, kind: bevel_core::desktop::ItemKind::File };
                crate::file_ops::delete(vec![target]);
            }
        }
        Entry::Close => match program.windows.as_slice() {
            [one] => window_list::window_command(*one as HWND, WindowCommand::Close),
            many => window_list::group_command(&many.iter().map(|&w| w as HWND).collect::<Vec<_>>(), GroupCommand::Close),
        },
    }
}

pub unsafe extern "system" fn jump_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let (x, y) = point(lparam);
            mouse_move(hwnd, x, y);
            return 0;
        }
        WM_MOUSELEAVE => {
            with_open(|o| o.tracking = false);
            light(None);
            return 0;
        }
        WM_TIMER if wparam == MOTION => {
            step(hwnd);
            return 0;
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            let (x, y) = point(lparam);
            // A press in the shadow is a press elsewhere.
            if with_open(|o| in_layout(o, x, y).is_none()).unwrap_or(false) {
                close();
                return 0;
            }
            if msg == WM_LBUTTONDOWN {
                with_open(|o| o.pressed = entry_at(o, x, y));
            }
            return 0;
        }
        WM_LBUTTONUP => {
            let (x, y) = point(lparam);
            let chosen = with_open(|o| o.pressed.take().filter(|&p| entry_at(o, x, y) == Some(p))).flatten();
            if let Some(i) = chosen {
                choose(i);
            }
            return 0;
        }
        WM_KEYDOWN if wparam as u16 == VK_ESCAPE => {
            let previous = with_open(|o| o.previous).unwrap_or(null_mut());
            close();
            // SAFETY: `previous` is checked to still exist.
            unsafe {
                if !previous.is_null() && IsWindow(previous) != 0 {
                    SetForegroundWindow(previous);
                }
            }
            return 0;
        }
        // Another window got the focus (a press elsewhere): the list closes.
        WM_ACTIVATE if (wparam & 0xFFFF) as u32 == WA_INACTIVE => {
            close();
            return 0;
        }
        _ => {}
    }
    // SAFETY: default handling for everything else.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(pinned: bool, file: bool, windows: usize) -> Program {
        Program {
            name: "Windows PowerShell".into(),
            icon: None,
            start: "C:\\x.exe".into(),
            file: file.then(|| "C:\\x.exe".into()),
            pinned: pinned.then(|| "C:\\q\\Windows PowerShell.lnk".into()),
            windows: (0..windows as u64).collect(),
            slot: Rect::new(244, 1040, 62, 40),
        }
    }

    /// The entries Windows 7 gives a program: its name, Pin or Unpin, Close window or Close all
    /// windows while it has windows; a window with no program file cannot be pinned.
    #[test]
    fn a_program_gets_windows_7s_entries() {
        let words = |p: &Program| entries_of(p).into_iter().map(|(_, w)| w).collect::<Vec<_>>();
        assert_eq!(words(&program(false, true, 1)), ["Windows PowerShell", jump::PIN, jump::CLOSE_ONE]);
        assert_eq!(words(&program(true, true, 0)), ["Windows PowerShell", jump::UNPIN]);
        assert_eq!(words(&program(true, true, 3)), ["Windows PowerShell", jump::UNPIN, jump::CLOSE_ALL]);
        assert_eq!(words(&program(false, false, 2)), ["Windows PowerShell", jump::CLOSE_ALL]);
    }
}
