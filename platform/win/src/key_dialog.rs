//! Windows 7's "Connect to a Network" (`bevel_core::seven::key_dialog`, a window of the control
//! kit), which the network flyout's Connect opens for a secured network without a profile: OK
//! makes the profile with the key typed and connects (`wifi::connect_new`, on a thread of its own),
//! the dialog showing "Connecting to"; it closes once connected, or says Windows was unable to.
//! The key goes only to `wifi::connect_new`: never logged.

use std::sync::Mutex;

use bevel_core::aero_controls::Glass;
use bevel_core::fb::Framebuffer;
use bevel_core::seven::key_dialog::{KeyDialog, Part, Stage};

use crate::bar::with_app;
use crate::kit::{self, Hosted};
use crate::util::take_focus;
use crate::wifi::Available;

/// The connection's answer, from its thread (true: connected).
static ANSWER: Mutex<Option<bool>> = Mutex::new(None);
/// The timer that looks for it.
const ANSWERED: usize = 2;

pub struct KeyHost {
    form: KeyDialog,
    network: Available,
    auto: bool,
}

impl Hosted for KeyHost {
    type F = KeyDialog;
    fn form(&self) -> &KeyDialog {
        &self.form
    }
    fn form_mut(&mut self) -> &mut KeyDialog {
        &mut self.form
    }
    fn activate(part: Part) {
        match part {
            Part::Ok => {
                let started = kit::with::<KeyHost, _>(|h| {
                    if h.form.edit.is_empty() || h.form.stage != Stage::Key {
                        return None;
                    }
                    h.form.stage = Stage::Connecting;
                    Some((h.network.clone(), h.form.edit.text.clone(), h.auto))
                })
                .flatten();
                if let Some((n, key, auto)) = started {
                    *ANSWER.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    std::thread::spawn(move || {
                        let ok = crate::wifi::connect_new(&n, &key, auto);
                        *ANSWER.lock().unwrap_or_else(|e| e.into_inner()) = Some(ok);
                    });
                    kit::update::<KeyHost>(|_| {});
                }
            }
            Part::Hide | Part::Field => {}
            // shortcut: Cancel while connecting leaves the attempt running (its profile is removed
            // if it fails); upgrade with WlanDisconnect when Windows 7's cancel is measured.
            Part::Cancel | Part::Close => crate::window_anim::close::<KeyHost>(true),
        }
    }
    /// Opens and closes as Windows 7's windows did (`window_anim`).
    fn created(hwnd: windows_sys::Win32::Foundation::HWND) {
        crate::window_anim::opened::<KeyHost>(hwnd, true);
    }
    fn request_close() {
        crate::window_anim::close::<KeyHost>(true);
    }
    fn timers() -> &'static [(usize, u32)] {
        &[(ANSWERED, 250)]
    }
    fn timer_needed(&self, id: usize) -> bool {
        id == ANSWERED && self.form.stage == Stage::Connecting
    }
    fn timer(&mut self, id: usize) -> bool {
        if id != ANSWERED {
            return false;
        }
        match ANSWER.lock().unwrap_or_else(|e| e.into_inner()).take() {
            Some(true) => {
                // Closed after this message, not inside the host's own handling of it.
                if let Some(hwnd) = kit::hwnd::<KeyHost>() {
                    // SAFETY: a plain post to our own window.
                    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd, windows_sys::Win32::UI::WindowsAndMessaging::WM_CLOSE, 0, 0) };
                }
                false
            }
            Some(false) => {
                self.form.stage = Stage::Failed;
                true
            }
            None => false,
        }
    }
}

/// Opens the dialog for network `n`, "Connect automatically" given by the flyout (if it is open
/// already, it comes forward).
pub fn open(n: Available, auto: bool) {
    if let Some(hwnd) = kit::hwnd::<KeyHost>() {
        take_focus(hwnd);
        return;
    }
    let Some((m, color, aero)) = with_app(|app| (app.monitor, app.seven_color, app.seven_aero)) else {
        return;
    };
    // shortcut: the frame's glass is one colour (as a sheet's before it reads the screen); upgrade
    // with `glass::bare_glass_at` as `properties_window::refresh_glass`.
    let glass = Glass { glass: Framebuffer::new(1, 1, color.opaque()), at: (0, 0), screen: (1, 1), basic: !aero, active: true };
    let form = KeyDialog::new(&n.ssid, glass);
    let place = |w: i32, h: i32| (m.left + (m.right - m.left - w) / 2, m.top + (m.bottom - m.top - h) / 2);
    if kit::open(KeyHost { form, network: n, auto }, place).is_some() {
        crate::log::log("opened Connect to a Network");
    }
}
