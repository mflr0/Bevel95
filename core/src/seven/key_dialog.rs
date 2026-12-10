//! Windows 7's "Connect to a Network" (the owner, 2026-12-10: "se connecter avec un mdp et tout
//! comme sur windows 7"), which Connect in the network flyout opens for a secured network without a
//! profile: "Type the network security key", the Security key box, "Hide characters" (ticked:
//! the key shown as dots, no Cut nor Copy, as an ES_PASSWORD box), OK (grey while the box is
//! empty) and Cancel. OK turns it into "Connecting to <name> . . ." with Cancel alone; a failure
//! into "Windows was unable to connect to <name>" with Close; a success closes it.
//!
//! From Windows 7's own files (copied from the VM, 2026-12-10): the words from VAN.dll.mui (4030,
//! the title), wlandlg.dll.mui (260, its dialog 301: "&Security key:" at 10, 10, the box at 70, 10,
//! 119 x 14, "&Hide characters" at 70, 25 in a 226 x 55 page) and WLanConn.dll.mui (1001, 1006,
//! 1000, 1005), laid out in dialog units of Segoe UI 9 pt; the frame and the controls are Windows
//! 7's (`aero_controls`).
//!
//! PROVISIONAL: never seen whole (the VM has no Wi-Fi adapter, so Windows 7 never showed it): the
//! page's place under the instruction, the margins (7 dialog units), the command area (Windows 7's
//! dialogs' F0F0F0 band, OK and Cancel 50 x 14 units, 4 apart), the main instruction (Segoe UI
//! 12 pt in 003399 as Windows 7's task dialogs; the 15-pixel letters stand in for 16), the box's
//! border colours, the dialog's own "Hide characters" ticked at first. Left out: the progress bar
//! under "Connecting to" and the "Troubleshoot problems" link after a failure (Windows 11 has no
//! Windows 7 troubleshooter); the USB flash drive line (wlandlg 270).

use crate::aero_controls::{self, Glass};
use crate::edit::Edit;
use crate::fb::{Framebuffer, Rect};
use crate::kit::{self, Effect, Form, Key, Mods, Press};
use crate::text::{Font, Fonts};
use crate::theme::Theme;

pub const TITLE: &str = "Connect to a Network";
const INSTRUCTION: &str = "Type the network security key";
const KEY_LABEL: &str = "&Security key:";
const HIDE: &str = "&Hide characters";
/// The main instruction's colour (Windows 7's task dialogs' MainInstruction).
const INSTRUCTION_INK: u32 = 0xFF00_3399;
/// The command area under the page and its top line.
const COMMANDS: u32 = 0xFFF0_F0F0;
const COMMANDS_LINE: u32 = 0xFFDF_DFDF;
/// The box's border: top, sides, bottom; at rest and with the keyboard or the pointer.
const BOX_REST: [u32; 3] = [0xFFAB_ADB3, 0xFFE2_E3EA, 0xFFE3_E9EF];
const BOX_LIT: [u32; 3] = [0xFF3D_7BAD, 0xFFA4_C9E3, 0xFFB7_D9ED];
/// A WPA key's limit (63 characters, 64 in hex), as Windows' box let in.
const KEY_LIMIT: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Field,
    Hide,
    Ok,
    Cancel,
    Close,
}

/// Where the dialog stands in its connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Key,
    Connecting,
    Failed,
}

/// The dialog: the network's name, the key typed, the box's state.
pub struct KeyDialog {
    pub ssid: String,
    pub edit: Edit,
    pub hide: bool,
    pub stage: Stage,
    pub glass: Glass,
    focus: Part,
    pressed: Option<Part>,
    keys: bool,
    l: Laid,
}

/// The places, in the window's pixels at 1x.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Laid {
    pub size: (i32, i32),
    pub instruction: (i32, i32),
    pub label: (i32, i32),
    pub field: Rect,
    pub hide: Rect,
    pub commands: i32,
    pub ok: Rect,
    pub cancel: Rect,
}

/// Dialog units of `font` (GdiGetCharDimensions' average width and the font's height): x, y.
fn units(font: &Font) -> (i32, i32) {
    let avg = (font.measure("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ") / 26 + 1) / 2;
    (avg, font.height)
}

/// The dialog laid out in dialog units of `font` (Segoe UI 9 pt) round the 226 x 55 page.
pub fn layout(font: &Font, big: &Font) -> Laid {
    let (bx, by) = units(font);
    let x = |n: i32| (n * bx + 2) / 4;
    let y = |n: i32| (n * by + 4) / 8;
    let c = aero_controls::client(0, 0);
    let (left, top) = (c.x + x(7), c.y + y(7));
    let page = (left, top + big.height + y(7));
    let at = |px: i32, py: i32| (page.0 + x(px), page.1 + y(py));
    let field = at(70, 10);
    let hide = at(70, 25);
    let commands = page.1 + y(55);
    let w = left + x(226) + x(7) + aero_controls::BORDER;
    let button = |k: i32| Rect::new(w - aero_controls::BORDER - x(7) - x(50) - k * (x(50) + x(4)), commands + y(7), x(50), y(14));
    let label = at(10, 10);
    Laid {
        size: (w, commands + y(7) + y(14) + y(7) + aero_controls::BORDER),
        instruction: (left, top),
        label: (label.0, label.1 + (y(14) - font.height) / 2),
        field: Rect::new(field.0, field.1, x(119), y(14)),
        hide: Rect::new(hide.0, hide.1, 16 + font.measure_label(HIDE), y(10)),
        commands,
        ok: button(1),
        cancel: button(0),
    }
}

impl KeyDialog {
    pub fn new(ssid: &str, glass: Glass) -> KeyDialog {
        KeyDialog {
            ssid: ssid.to_string(),
            edit: Edit::new("").with_rule(Some(KEY_LIMIT), crate::edit::Allow::default()),
            hide: true,
            stage: Stage::Key,
            glass,
            focus: Part::Field,
            pressed: None,
            keys: false,
            l: Laid::default(),
        }
    }

    fn instruction(&self) -> String {
        match self.stage {
            Stage::Key => INSTRUCTION.to_string(),
            Stage::Connecting => format!("Connecting to {} . . .", self.ssid),
            Stage::Failed => format!("Windows was unable to connect to {}", self.ssid),
        }
    }

    /// The buttons this stage shows, right to left: (part, label).
    fn buttons(&self) -> Vec<(Part, Rect, &'static str)> {
        match self.stage {
            Stage::Key => vec![(Part::Cancel, self.l.cancel, "Cancel"), (Part::Ok, self.l.ok, "OK")],
            Stage::Connecting => vec![(Part::Cancel, self.l.cancel, "Cancel")],
            Stage::Failed => vec![(Part::Close, self.l.cancel, "C&lose")],
        }
    }

    /// The box's text as shown: dots while hidden (one a character, so the caret's places hold).
    fn shown(&self) -> Edit {
        let mut e = self.edit.clone();
        if self.hide {
            e.text = "\u{25CF}".repeat(self.edit.len());
        }
        e
    }

    fn font() -> &'static Font {
        crate::text::segoe(12, false)
    }
}

impl Form for KeyDialog {
    type Part = Part;

    fn title(&self) -> &str {
        TITLE
    }
    fn size(&self) -> (i32, i32) {
        self.l.size
    }
    fn layout(&mut self, _: &Fonts) {
        self.l = layout(Self::font(), crate::text::segoe(16, false));
        // `aero_controls::frame` reads the glass under every pixel of the window: a one-colour glass
        // (the host's, 1 x 1) is spread to the window's size.
        let (w, h) = self.l.size;
        if (self.glass.glass.width, self.glass.glass.height) != (w, h) {
            self.glass.glass = Framebuffer::new(w, h, self.glass.glass.get(0, 0));
        }
    }
    fn paint(&self, fb: &mut Framebuffer, theme: &Theme, _: &Fonts) {
        let (font, l) = (Self::font(), &self.l);
        let (w, h) = l.size;
        let client = aero_controls::client(w, h);
        fb.fill(client, aero_controls::BODY);
        fb.fill(Rect::new(client.x, l.commands, client.w, client.bottom() - l.commands), COMMANDS);
        fb.fill(Rect::new(client.x, l.commands, client.w, 1), COMMANDS_LINE);
        crate::text::segoe(16, false).draw(fb, l.instruction.0, l.instruction.1, &self.instruction(), INSTRUCTION_INK);
        if self.stage == Stage::Key {
            font.draw_label(fb, l.label, KEY_LABEL, i32::MAX, aero_controls::TEXT, self.keys);
            let f = l.field;
            let lit = self.focus == Part::Field || crate::luna_controls::is_hot(f);
            let [top, side, bottom] = if lit { BOX_LIT } else { BOX_REST };
            fb.fill(f, side);
            fb.fill(Rect::new(f.x + 1, f.y, f.w - 2, 1), top);
            fb.fill(Rect::new(f.x + 1, f.bottom() - 1, f.w - 2, 1), bottom);
            fb.fill(f.inset(1, 1, 1, 1), aero_controls::BODY);
            let focused = self.focus == Part::Field;
            crate::edit::paint_line(fb, font, &self.shown(), f.x + 3, f.y + (f.h - font.height) / 2, f.w - 6, focused, true, &theme.colors);
            let r = l.hide;
            let at = (r.x, r.y + (r.h - 13) / 2);
            aero_controls::lit_by(Some(r), at, || aero_controls::check_box(fb, at.0, at.1, self.hide, self.pressed == Some(Part::Hide), true));
            font.draw_label(fb, (r.x + 16, r.y + (r.h - font.height) / 2), HIDE, i32::MAX, aero_controls::TEXT, self.keys);
            if self.focus == Part::Hide && self.keys {
                let label = Rect::new(r.x + 15, r.y + (r.h - font.height) / 2, font.measure_label(HIDE) + 2, font.height);
                crate::dialog::focus_dots(fb, label, (label.x, label.y), aero_controls::TEXT);
            }
        }
        for (part, r, label) in self.buttons() {
            let default = part == Part::Ok || self.stage != Stage::Key;
            let focused = self.focus == part && self.keys;
            aero_controls::push_button(fb, font, r, label, default, self.pressed == Some(part), focused, self.enabled(part), self.keys);
        }
        let close = aero_controls::close_button(w, self.glass.basic);
        aero_controls::frame(fb, &self.glass, TITLE, (close, self.pressed == Some(Part::Close)));
    }
    fn title_rows(&self) -> std::ops::Range<i32> {
        0..aero_controls::TOP
    }
    fn rect(&self, part: Part) -> Option<Rect> {
        let key = self.stage == Stage::Key;
        match part {
            Part::Field if key => Some(self.l.field),
            Part::Hide if key => Some(self.l.hide),
            Part::Close => Some(aero_controls::close_button(self.l.size.0, self.glass.basic)),
            _ => self.buttons().into_iter().find(|b| b.0 == part).map(|b| b.1),
        }
    }
    fn hit(&self, x: i32, y: i32) -> Option<Part> {
        [Part::Field, Part::Hide, Part::Ok, Part::Cancel, Part::Close].into_iter().find(|&p| self.rect(p).is_some_and(|r| r.contains(x, y)))
    }
    fn enabled(&self, part: Part) -> bool {
        part != Part::Ok || !self.edit.is_empty()
    }
    fn focus(&self) -> Part {
        self.focus
    }
    fn set_focus(&mut self, part: Part) {
        if part != Part::Close {
            self.focus = part;
        }
    }
    fn tab_stops(&self) -> Vec<Part> {
        match self.stage {
            Stage::Key => [Part::Field, Part::Hide, Part::Ok, Part::Cancel].into_iter().filter(|&p| self.enabled(p)).collect(),
            Stage::Connecting => vec![Part::Cancel],
            Stage::Failed => vec![Part::Close],
        }
    }
    fn set_pressed(&mut self, part: Option<Part>) {
        self.pressed = part;
    }
    fn show_keys(&mut self) {
        self.keys = true;
    }
    fn enter(&self) -> Part {
        match self.stage {
            Stage::Key if matches!(self.focus, Part::Ok | Part::Cancel) => self.focus,
            Stage::Key => Part::Ok,
            Stage::Connecting => Part::Cancel,
            Stage::Failed => Part::Close,
        }
    }
    fn escape(&self) -> Part {
        Part::Close
    }
    fn key(&mut self, key: Key, mods: Mods) -> Option<Vec<Effect<Part>>> {
        if self.focus != Part::Field || self.stage != Stage::Key {
            return None;
        }
        // A hidden key is neither cut nor copied, as Windows' password box.
        let op = crate::edit::op_for_key(key.vk(), mods.shift, mods.ctrl).map(|(op, _)| op);
        if self.hide && matches!(op, Some(crate::edit::Op::Cut | crate::edit::Op::Copy)) {
            return Some(Vec::new());
        }
        Some(kit::field_key(&mut self.edit, key, mods, &mut None)?.effects.into_iter().filter(|e| *e != Effect::Copy).collect())
    }
    fn typed(&mut self, ch: char) -> Vec<Effect<Part>> {
        if self.focus == Part::Field && self.stage == Stage::Key {
            self.edit.type_char(ch);
        }
        Vec::new()
    }
    fn paste(&mut self, text: &str) {
        if self.stage == Stage::Key {
            self.edit.paste(text);
        }
    }
    fn access(&mut self, ch: char) -> Vec<Effect<Part>> {
        match (ch.to_ascii_lowercase(), self.stage) {
            ('s', Stage::Key) => self.focus = Part::Field,
            ('h', Stage::Key) => {
                self.hide = !self.hide;
                self.focus = Part::Hide;
            }
            ('l', Stage::Failed) => return vec![Effect::Activate(Part::Close)],
            _ => {}
        }
        Vec::new()
    }
    fn space(&mut self) -> Vec<Effect<Part>> {
        match self.focus {
            Part::Field => Vec::new(),
            Part::Hide => {
                self.hide = !self.hide;
                Vec::new()
            }
            p => vec![Effect::Activate(p)],
        }
    }
    fn press(&mut self, part: Option<Part>, x: i32, _: i32) -> Press<Part> {
        match part {
            Some(Part::Field) => {
                self.focus = Part::Field;
                let font = Self::font();
                let shown = self.shown();
                let at = shown.index_at(&|_, c| font.glyph(c).advance, x - self.l.field.x - 3);
                self.edit.press(at, false);
                Press::Done
            }
            Some(p) if self.enabled(p) => {
                self.set_focus(p);
                Press::Hold(p)
            }
            _ => Press::Nothing,
        }
    }
    fn release(&mut self, part: Part) -> Vec<Effect<Part>> {
        if part == Part::Hide {
            self.hide = !self.hide;
            return Vec::new();
        }
        vec![Effect::Activate(part)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page's controls stand at their dialog units of Segoe UI 9 pt: the box 119 x 14 at 70,
    /// 10, "Hide characters" 15 units under it, the two buttons 50 x 14 at the right, 4 apart, and
    /// everything inside the window.
    #[test]
    fn the_dialog_follows_windows_7s_template() {
        let font = crate::text::segoe(12, false);
        let (bx, by) = units(font);
        let l = layout(font, crate::text::segoe(16, false));
        assert_eq!((l.field.w, l.field.h), ((119 * bx + 2) / 4, (14 * by + 4) / 8));
        assert_eq!(l.hide.y - l.field.y, (25 * by + 4) / 8 - (10 * by + 4) / 8);
        assert_eq!((l.ok.w, l.ok.h), ((50 * bx + 2) / 4, (14 * by + 4) / 8));
        assert_eq!(l.cancel.x - l.ok.right(), (4 * bx + 2) / 4);
        let client = aero_controls::client(l.size.0, l.size.1);
        for r in [l.field, l.hide, l.ok, l.cancel] {
            assert!(client.contains(r.x, r.y) && client.contains(r.right() - 1, r.bottom() - 1), "{r:?} in {client:?}");
        }
        assert!(l.field.y > l.instruction.1 && l.commands > l.hide.bottom());
    }

    /// The whole window paints with the one-colour glass the host gives it (1 x 1), as the owner's
    /// 1920 x 1080 screen at scale 1 opened it, Aero and Basic.
    #[test]
    fn the_dialog_paints_with_a_one_colour_glass() {
        for basic in [false, true] {
            let glass = Glass { glass: Framebuffer::new(1, 1, 0xFF40_6080), at: (0, 0), screen: (1920, 1080), basic, active: true };
            let mut d = KeyDialog::new("Home", glass);
            let fonts = Fonts { regular: crate::text::segoe(12, false), bold: crate::text::segoe_bold(12) };
            d.layout(&fonts);
            let (w, h) = d.size();
            let mut fb = Framebuffer::new(w, h, 0);
            d.paint(&mut fb, &crate::theme::WIN7_DIALOGS, &fonts);
        }
    }

    /// Hidden, the key shows as dots and is neither copied nor cut; OK waits for a key.
    #[test]
    fn a_hidden_key_is_not_copied() {
        let glass = Glass { glass: Framebuffer::new(1, 1, 0xFF00_0000), at: (0, 0), screen: (1, 1), basic: false, active: true };
        let mut d = KeyDialog::new("Home", glass);
        assert!(!d.enabled(Part::Ok));
        for ch in "s3cret".chars() {
            d.typed(ch);
        }
        assert!(d.enabled(Part::Ok));
        assert_eq!(d.shown().text, "\u{25CF}".repeat(6));
        let ctrl = Mods { ctrl: true, ..Mods::default() };
        d.key(Key::Other(u16::from(b'A')), ctrl);
        assert_eq!(d.key(Key::Other(u16::from(b'C')), ctrl), Some(Vec::new()));
        assert_eq!(d.key(Key::Other(u16::from(b'X')), ctrl), Some(Vec::new()));
        assert_eq!(d.edit.text, "s3cret");
        d.hide = false;
        assert_eq!(d.shown().text, "s3cret");
    }
}
