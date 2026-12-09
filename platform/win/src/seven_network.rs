//! Windows 7's network flyout (`bevel_core::seven::network`), which a click on Bevel95's network icon
//! opens under the 7 style: the networks this PC is connected to (their kind's picture, name and
//! access), the refresh button, and "Open Network and Sharing Center". It works as the volume
//! flyout does (seven_volume.rs, whose window machinery it follows): it takes the keyboard focus,
//! closes when anything else is pressed or on Esc, and wears DWM's frame over the glass under Aero.
//!
//! shortcut: Windows 7 also lists the Wi-Fi networks in range here (the VM it was measured on has no
//! Wi-Fi, so that list was never seen); meanwhile a double-click on the icon opens Windows 11's own
//! list. Upgrade when the list can be measured.

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use std::time::Instant;

use bevel_core::fb::{Framebuffer, Rect};
use bevel_core::paint::PointerPart;
use bevel_core::scale::Scale;
use bevel_core::seven::network::{self, Connected, NetworkLayout, Part, State};
use bevel_core::seven::{Dpi, flyout, overflow};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, IsWindow, KillTimer, SW_SHOW, SetForegroundWindow, SetTimer,
    ShowWindow, WA_INACTIVE, WM_ACTIVATE, WM_CAPTURECHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_PAINT, WM_RBUTTONDOWN, WM_TIMER, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::bar::{BAR_HWND, with_app};
use crate::log::log_win32;
use crate::util::{blit, point, take_focus, wide};
use crate::{status, window_list};

pub const SEVEN_NETWORK_CLASS: &str = "Bevel95SevenNetwork";

/// The refresh button's fade (as the volume flyout's buttons').
const GLOW: usize = 1;
const MOTION_MS: u32 = 15;
const REFRESH: PointerPart = PointerPart::TrayIcon(0);

struct Open {
    hwnd: HWND,
    networks: Vec<Connected>,
    layout: NetworkLayout,
    factor: Scale,
    rect: Rect,
    aero: Option<Aero>,
    previous: HWND,
    hover: Option<Part>,
    tracking: bool,
    pressed: Option<Part>,
    glow: Vec<(PointerPart, f32, i32)>,
    glow_at: Instant,
}

/// The Aero flyout's glass behind its window (without the reflection), and its screen.
struct Aero {
    glass: Framebuffer,
    monitor: Rect,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

fn with_open<R>(f: impl FnOnce(&mut Open) -> R) -> Option<R> {
    OPEN.with(|cell| cell.try_borrow_mut().ok().and_then(|mut open| open.as_mut().map(f)))
}

/// Opens the flyout over the network icon under the 7 style (returns false otherwise).
pub fn open(owner: HWND) -> bool {
    let Some((dpi, factor, centre, bar_top, screen)) = crate::bar::seven_flyout_anchor(false) else {
        return false;
    };
    close(false);
    let networks = status::connected_networks();
    let aero = with_app(|app| app.aero_glass()).unwrap_or(false);
    let (layout, rect, aero) = laid_out(dpi, networks.len(), factor, centre, bar_top, screen, aero);
    let at = if aero.is_some() { shadowed(rect) } else { rect };
    let class = wide(SEVEN_NETWORK_CLASS);
    // SAFETY: a registered class; owned by the bar so it stays above it; the previous foreground
    // window is only remembered.
    let (hwnd, previous) = unsafe {
        let previous = GetForegroundWindow();
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | if aero.is_some() { WS_EX_LAYERED } else { 0 },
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
        log_win32("CreateWindowExW(Windows 7 network)");
        return true;
    }
    if aero.is_some() {
        crate::glass::leave_out(hwnd);
    }
    OPEN.with(|cell| {
        *cell.borrow_mut() = Some(Open {
            hwnd,
            networks,
            layout,
            factor,
            rect,
            aero,
            previous,
            hover: None,
            tracking: false,
            pressed: None,
            glow: Vec::new(),
            glow_at: Instant::now(),
        })
    });
    repaint(hwnd);
    // SAFETY: our own window.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        take_focus(hwnd);
    }
    crate::monitor_lines::raise();
    true
}

/// The flyout's layout for `n` networks and its window (screen pixels): with `aero`, DWM's frame
/// and the glass behind it; else, or when the screen cannot be read, the Basic flyout.
fn laid_out(dpi: Dpi, n: usize, factor: Scale, centre: i32, bar_top: i32, screen: Rect, aero: bool) -> (NetworkLayout, Rect, Option<Aero>) {
    let placed = |l: &NetworkLayout, bottom: i32| {
        let (w, h) = (factor.len(l.width), factor.len(l.height));
        let (x, y) = overflow::place(centre, bottom, w, h, screen);
        Rect::new(x, y, w, h)
    };
    if aero {
        let layout = network::layout(dpi, flyout::border(dpi), n);
        let rect = placed(&layout, bar_top - overflow::aero_gap(dpi));
        let glass = with_app(|app| (app.monitor, app.seven_color, app.seven_transparency)).and_then(|(monitor, color, clear)| {
            crate::glass::bare_glass_at(BAR_HWND.load(Ordering::SeqCst) as HWND, rect, &monitor, color, clear)
        });
        if let Some(glass) = glass {
            return (layout, rect, Some(Aero { glass, monitor: screen }));
        }
    }
    let layout = network::layout(dpi, 1, n);
    let rect = placed(&layout, bar_top);
    (layout, rect, None)
}

/// The Aero flyout's layered window: its window `r` and DWM's shadow round it.
fn shadowed(r: Rect) -> Rect {
    let [left, top, right, bottom] = flyout::SHADOW;
    Rect::new(r.x - left, r.y - top, r.w + left + right, r.h + top + bottom)
}

/// A point of the window (pixels from its corner, the shadow's under Aero) in the layout's pixels.
fn in_layout(o: &Open, x: i32, y: i32) -> (i32, i32) {
    let (x, y) = if o.aero.is_some() { (x - flyout::SHADOW[0], y - flyout::SHADOW[1]) } else { (x, y) };
    (o.factor.old_in(x, o.layout.width), o.factor.old_in(y, o.layout.height))
}

/// Closes the flyout (if open; returns whether it was). With `give_back_focus`, the window that had
/// the focus before gets it back (after Esc; not after a press elsewhere).
pub fn close(give_back_focus: bool) -> bool {
    let Some(open) = OPEN.with(|cell| cell.try_borrow_mut().ok().and_then(|mut o| o.take())) else {
        return false;
    };
    // SAFETY: our own window; `previous` is checked to still exist.
    unsafe {
        if give_back_focus && !open.previous.is_null() && IsWindow(open.previous) != 0 {
            SetForegroundWindow(open.previous);
        }
        crate::glass::let_in(open.hwnd);
        DestroyWindow(open.hwnd);
    }
    true
}

/// The part under a point of the window.
fn part_at(x: i32, y: i32) -> Option<Part> {
    with_open(|o| {
        let (x, y) = in_layout(o, x, y);
        network::part_at(&o.layout, x, y)
    })
    .flatten()
}

/// The networks read again (the refresh button), the flyout laid out for them where it stands.
fn refresh_list(hwnd: HWND) {
    let networks = status::connected_networks();
    let same = with_open(|o| o.networks == networks).unwrap_or(true);
    if same {
        repaint(hwnd);
        return;
    }
    // Another count of networks changes the flyout's height: open it again in its new size.
    let n = networks.len();
    if with_open(|o| o.layout.rows) == Some(n) {
        with_open(|o| o.networks = networks);
        repaint(hwnd);
    } else {
        let owner = BAR_HWND.load(Ordering::SeqCst) as HWND;
        close(false);
        open(owner);
    }
}

fn mouse_down(hwnd: HWND, x: i32, y: i32) {
    let in_shadow = with_open(|o| {
        let (x, y) = in_layout(o, x, y);
        !Rect::new(0, 0, o.layout.width, o.layout.height).contains(x, y)
    });
    if in_shadow == Some(true) {
        close(false);
        return;
    }
    let Some(part) = part_at(x, y) else {
        return;
    };
    with_open(|o| o.pressed = Some(part));
    // SAFETY: our own window: the pointer is followed until the button comes up.
    unsafe { SetCapture(hwnd) };
    repaint(hwnd);
}

fn mouse_move(hwnd: HWND, x: i32, y: i32) {
    let arm = with_open(|o| !std::mem::replace(&mut o.tracking, true)).unwrap_or(false);
    if arm {
        let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
        // SAFETY: a correctly sized struct for our own window.
        unsafe { TrackMouseEvent(&mut track) };
    }
    let part = part_at(x, y);
    if with_open(|o| std::mem::replace(&mut o.hover, part) != part).unwrap_or(false) {
        glow_step(hwnd, true);
    }
}

fn mouse_up(hwnd: HWND, x: i32, y: i32) {
    let Some(pressed) = with_open(|o| o.pressed.take()) else {
        return;
    };
    // SAFETY: our own window.
    unsafe { ReleaseCapture() };
    let over = part_at(x, y);
    match pressed {
        Some(Part::Refresh) if over == Some(Part::Refresh) => refresh_list(hwnd),
        Some(Part::Link) if over == Some(Part::Link) => {
            close(false);
            window_list::launch(status::SHARING_CENTER);
        }
        _ => repaint(hwnd),
    }
}

/// The refresh button's part under the pointer.
fn box_part(o: &Open) -> Option<PointerPart> {
    (o.hover == Some(Part::Refresh)).then_some(REFRESH)
}
/// Moves the boxes' fades on (`started`: the pointer just came or went) and repaints.
fn glow_step(hwnd: HWND, started: bool) {
    let moving = with_open(|o| {
        let ms = if started { 0.0 } else { o.glow_at.elapsed().as_secs_f32() * 1000.0 };
        o.glow_at = Instant::now();
        let pointer = box_part(o).map(|p| (p, 0));
        bevel_core::seven_bar::step_glow(&mut o.glow, pointer, ms)
    })
    .unwrap_or(false);
    // SAFETY: our own window and timer (setting it again only restarts its count).
    unsafe {
        if moving {
            SetTimer(hwnd, GLOW, MOTION_MS, None);
        } else {
            KillTimer(hwnd, GLOW);
        }
    }
    repaint(hwnd);
}

/// What the face shows now: the refresh button's box (pressed while held with the pointer on
/// it), the link underlined under the pointer.
fn state(o: &Open) -> State {
    let down = o.pressed == Some(Part::Refresh) && o.hover == Some(Part::Refresh);
    let boxes = bevel_core::seven_bar::tray_boxes(1, box_part(o), down, &o.glow);
    State { refresh: boxes[0], link_hot: o.hover == Some(Part::Link) }
}
/// The flyout shows its change: the Basic one is painted again (WM_PAINT); the Aero one, layered,
/// gets no WM_PAINT and is given its picture now.
fn repaint(hwnd: HWND) {
    if with_open(|o| o.aero.is_some()).unwrap_or(false) {
        present();
    } else {
        // SAFETY: our own window.
        unsafe { InvalidateRect(hwnd, null(), 0) };
    }
}

/// Gives the Aero flyout its picture: DWM's frame and shadow round the face, over black and over
/// white for what shows through (`layered::coverage_of`), at its place.
fn present() {
    let picture = with_open(|o| {
        let a = o.aero.as_ref()?;
        let at = shadowed(o.rect);
        let s = state(o);
        let draw = |fb: &mut Framebuffer| {
            let on_screen = (o.rect.x - a.monitor.x, o.rect.y - a.monitor.y);
            network::paint_aero(fb, &o.layout, &a.glass, on_screen, (a.monitor.w, a.monitor.h), &o.networks, &s);
        };
        let coverage = crate::layered::coverage_of(at.w, at.h, draw);
        let mut over_black = Framebuffer::new(at.w, at.h, 0xFF00_0000);
        draw(&mut over_black);
        Some((o.hwnd, at, over_black, coverage))
    })
    .flatten();
    if let Some((hwnd, at, over_black, coverage)) = picture {
        crate::layered::present(hwnd, at, &over_black, &coverage);
    }
}

fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: paired BeginPaint/EndPaint on our own window.
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    with_open(|o| {
        if o.aero.is_some() {
            return;
        }
        let mut fb = Framebuffer::new(o.layout.width, o.layout.height, 0);
        network::paint(&mut fb, &o.layout, &o.networks, &state(o));
        let big = o.factor.enlarge(&fb);
        blit(hdc, &big, big.width);
    });
    // SAFETY: see above.
    unsafe { EndPaint(hwnd, &ps) };
}

pub unsafe extern "system" fn seven_network_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            paint(hwnd);
            return 0;
        }
        WM_MOUSEMOVE => {
            let (x, y) = point(lparam);
            mouse_move(hwnd, x, y);
            return 0;
        }
        WM_MOUSELEAVE => {
            let left = with_open(|o| {
                o.tracking = false;
                o.hover.take().is_some()
            });
            if left == Some(true) {
                glow_step(hwnd, true);
            }
            return 0;
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point(lparam);
            mouse_down(hwnd, x, y);
            return 0;
        }
        WM_RBUTTONDOWN => {
            let (x, y) = point(lparam);
            if with_open(|o| {
                let (x, y) = in_layout(o, x, y);
                !Rect::new(0, 0, o.layout.width, o.layout.height).contains(x, y)
            }) == Some(true)
            {
                close(false);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            let (x, y) = point(lparam);
            mouse_up(hwnd, x, y);
            return 0;
        }
        WM_CAPTURECHANGED => {
            with_open(|o| o.pressed = None);
            return 0;
        }
        WM_TIMER if wparam == GLOW => {
            glow_step(hwnd, false);
            return 0;
        }
        WM_KEYDOWN if wparam as u16 == VK_ESCAPE => {
            close(true);
            return 0;
        }
        WM_ACTIVATE if (wparam & 0xFFFF) as u32 == WA_INACTIVE => {
            close(false);
            return 0;
        }
        _ => {}
    }
    // SAFETY: default handling for everything else.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
