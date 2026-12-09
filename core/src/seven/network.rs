//! Windows 7's network flyout ("View Available Networks", van.dll), which a click on the network
//! icon opens under the 7 style (the owner, 2026-12-09: "Ajoute le menu pour le réseau de Windows
//! 7"): "Currently connected to:" and the refresh button, each network this PC is connected to
//! (its kind's picture, its name in bold, its access), and "Open Network and Sharing Center" in
//! the link band.
//!
//! Measured on Windows 7 Ultimate SP1 in a virtual machine (2026-12-09) at 96, 120, 144, 168 and
//! 192 DPI with one network, the pointer on the refresh button, pressing it, and on the link; the
//! rows' pitch for more networks follows van.dll's own layout (its UIFILE: 8 rp above and below a
//! row's picture or two lines, whichever is taller).
//!
//! - **The face**: white, `FACE_W` wide; `LIST_TOP` rows above the first network, `PITCH` a
//!   network, then the link band (`BAND_H`, the box of hidden icons' colours); inside the flyouts'
//!   frame, centred on the icon, `overflow::aero_gap` above the bar, as the other flyouts.
//! - **The header**: Segoe UI 9 pt in black, its ink at `HEADER_INK`. **The refresh button**
//!   (24 rp square, `REFRESH_AT`; van.dll's icon 6 at the small icons' size, 4 rp in; under the
//!   pointer Button's hot box fading in four steps as the volume flyout's buttons, pressed its
//!   pressed box and the icon one rp right and down).
//! - **A network**: its kind's picture (pnidui.dll: a house for a home network, Windows 11's
//!   Private) 32 pixels at 96 DPI and 48 above, its name in Segoe UI Bold 9 pt and its access in
//!   Segoe UI 9 pt, both black, at the measured places from the row's top.
//! - **The link**: Segoe UI 9 pt in the link colour, its ink centred and `LINK_INK` rows down the
//!   band, underlined under the pointer.
//!
//! PROVISIONAL: the rows' pitch with two networks or more (from van.dll's layout, not seen), the
//! pictures of the kinds the VM did not show (work, public, domain).

use super::{Dpi, Press, flyout, overflow};
use crate::art::{Look, Pic};
use crate::fb::{Framebuffer, Rect};

/// The face's width, the rows above the first network, a network's rows, the band's rows.
const FACE_W: [i32; 5] = [264, 331, 397, 464, 530];
const LIST_TOP: [i32; 5] = [25, 32, 38, 44, 50];
const PITCH: [i32; 5] = [48, 68, 74, 88, 96];
const BAND_H: [i32; 5] = [41, 54, 65, 78, 86];
/// The header's ink (its left column and top row).
const HEADER_INK: [(i32, i32); 5] = [(12, 12), (15, 16), (18, 18), (21, 22), (24, 25)];
/// The refresh button's box (left column, top row; 24 rp square) and its icon's size.
const REFRESH_AT: [(i32, i32); 5] = [(237, 2), (297, 3), (356, 3), (417, 4), (476, 4)];
/// A network's picture (left column and top row from the row's top), and its name's and access's
/// ink (left column, top row from the row's top).
const PICTURE_AT: [(i32, i32); 5] = [(10, 8), (13, 10), (15, 13), (18, 20), (20, 24)];
const NAME_INK: [(i32, i32); 5] = [(50, 12), (71, 19), (76, 18), (81, 22), (85, 24)];
const ACCESS_INK: [(i32, i32); 5] = [(50, 27), (71, 39), (75, 44), (80, 53), (84, 57)];
/// The link's ink's top row and the underline's row, down the band.
const LINK_INK: [i32; 5] = [17, 23, 27, 33, 36];
const UNDERLINE: [i32; 5] = [27, 35, 43, 51, 56];
/// The words, as van.dll.mui has them (strings 2004 and 2100).
pub const HEADER: &str = "Currently connected to:";
pub const LINK: &str = "Open Network and Sharing Center";
const INK: u32 = 0xFF00_0000;

/// The refresh icon, and the whole button hot (rows above) and pressed (below, its icon one rp
/// right and down; at 144 DPI DirectUI squeezes it to 23 pixels), per scale.
const REFRESH_ICON: [Pic; 5] = [
    crate::art::pic_exactly::<{ 16 * 16 * 4 }>("seven/net-refresh-16", Look::Win7),
    crate::art::pic_exactly::<{ 20 * 20 * 4 }>("seven/net-refresh-20", Look::Win7),
    crate::art::pic_exactly::<{ 24 * 24 * 4 }>("seven/net-refresh-24", Look::Win7),
    crate::art::pic_exactly::<{ 28 * 28 * 4 }>("seven/net-refresh-28", Look::Win7),
    crate::art::pic_exactly::<{ 32 * 32 * 4 }>("seven/net-refresh-32", Look::Win7),
];
const REFRESH_BOX: [Pic; 5] = [
    crate::art::pic_exactly::<{ 24 * 48 * 4 }>("seven/net-refresh-box-96", Look::Win7),
    crate::art::pic_exactly::<{ 30 * 60 * 4 }>("seven/net-refresh-box-120", Look::Win7),
    crate::art::pic_exactly::<{ 36 * 72 * 4 }>("seven/net-refresh-box-144", Look::Win7),
    crate::art::pic_exactly::<{ 42 * 84 * 4 }>("seven/net-refresh-box-168", Look::Win7),
    crate::art::pic_exactly::<{ 48 * 96 * 4 }>("seven/net-refresh-box-192", Look::Win7),
];
/// The kinds' pictures, 32 and 48 pixels.
const HOME: [Pic; 2] = [
    crate::art::pic_exactly::<{ 32 * 32 * 4 }>("seven/net-home-32", Look::Win7),
    crate::art::pic_exactly::<{ 48 * 48 * 4 }>("seven/net-home-48", Look::Win7),
];
const WORK: [Pic; 2] = [
    crate::art::pic_exactly::<{ 32 * 32 * 4 }>("seven/net-work-32", Look::Win7),
    crate::art::pic_exactly::<{ 48 * 48 * 4 }>("seven/net-work-48", Look::Win7),
];
const PUBLIC: [Pic; 2] = [
    crate::art::pic_exactly::<{ 32 * 32 * 4 }>("seven/net-public-32", Look::Win7),
    crate::art::pic_exactly::<{ 48 * 48 * 4 }>("seven/net-public-48", Look::Win7),
];

/// A network's kind, as Windows 7 named them (Windows 11's Private shows as Home).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Home,
    Work,
    Public,
    Domain,
}

/// What a network reaches, in van.dll.mui's words (strings 3011 to 3015).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Internet,
    NoInternet,
    InternetAndDomain,
    DomainOnly,
    None,
}

impl Access {
    pub fn words(self) -> &'static str {
        match self {
            Access::Internet => "Internet access",
            Access::NoInternet => "No Internet access",
            Access::InternetAndDomain => "Internet and domain access",
            Access::DomainOnly => "Domain access only",
            Access::None => "No network access",
        }
    }
}

/// A network this PC is connected to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connected {
    pub name: String,
    pub kind: Kind,
    pub access: Access,
}

/// The flyout's parts a pointer reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Refresh,
    Link,
}

/// Where everything of the flyout goes, from its window's top-left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetworkLayout {
    pub dpi: Dpi,
    pub width: i32,
    pub height: i32,
    /// The frame round the face: `flyout::border` under Aero, 1 under Basic.
    pub edge: i32,
    /// How many networks it lists.
    pub rows: usize,
    pub band: Rect,
    pub refresh: Rect,
    /// The link's words (where a click opens the Sharing Center), where its letters are drawn
    /// from, and its underline (under the ink, its last column left out).
    pub link: Rect,
    pub link_at: (i32, i32),
    pub underline: Rect,
}

/// The tables' column for `dpi`.
fn col(dpi: Dpi) -> usize {
    (dpi.quarters() - 4).clamp(0, 4) as usize
}

/// The flyout at `dpi` for `rows` networks (at least one row's room, as Windows 7 keeps), inside a
/// frame of `edge` pixels each side.
pub fn layout(dpi: Dpi, edge: i32, rows: usize) -> NetworkLayout {
    let i = col(dpi);
    let q = dpi.quarters();
    let list = PITCH[i] * rows.max(1) as i32;
    let face_h = LIST_TOP[i] + list + BAND_H[i];
    let band = Rect::new(edge, edge + LIST_TOP[i] + list, FACE_W[i], BAND_H[i]);
    let font = dpi.letters(false);
    let (dx, dy) = overflow::ink_offset(font, LINK);
    let ink_w = ink_width(font, LINK);
    let link_at = (edge + (FACE_W[i] - ink_w + 1) / 2 - dx, band.y + LINK_INK[i] - dy);
    NetworkLayout {
        dpi,
        width: FACE_W[i] + 2 * edge,
        height: face_h + 2 * edge,
        edge,
        rows,
        band,
        refresh: Rect::new(edge + REFRESH_AT[i].0, edge + REFRESH_AT[i].1, 6 * q, 6 * q),
        link: Rect::new(link_at.0, link_at.1, font.measure(LINK), font.height),
        link_at,
        underline: Rect::new(link_at.0 + dx, band.y + UNDERLINE[i], ink_w - 1, 1),
    }
}

/// The columns `text`'s ink covers.
fn ink_width(font: &crate::text::Font, text: &str) -> i32 {
    let mut fb = Framebuffer::new(font.measure(text) + 4, font.height + 4, 0);
    font.draw(&mut fb, 0, 0, text, INK);
    let ink: Vec<i32> = (0..fb.width).filter(|&x| (0..fb.height).any(|y| fb.get(x, y) != 0)).collect();
    ink.last().map_or(0, |last| last - ink[0] + 1)
}

/// The part under the point (x, y) of the window.
pub fn part_at(l: &NetworkLayout, x: i32, y: i32) -> Option<Part> {
    if l.refresh.contains(x, y) {
        Some(Part::Refresh)
    } else if l.link.contains(x, y) {
        Some(Part::Link)
    } else {
        None
    }
}

/// What the flyout shows besides its networks: the refresh button's box (as
/// `seven_bar::tray_boxes`), the link underlined.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct State {
    pub refresh: (Press, u8),
    pub link_hot: bool,
}

/// A pixel of a straight-alpha picture `w` wide.
fn straight(pic: &[u8], w: i32, x: i32, y: i32) -> u32 {
    let i = ((y * w + x) * 4) as usize;
    u32::from_be_bytes([pic[i + 3], pic[i], pic[i + 1], pic[i + 2]])
}

/// Draws `text` so that its ink starts at (x, y) as `measured`'s did in Windows 7's captures (the
/// letters' cell placed as that string's: another string's first letter keeps its own bearing).
fn draw_from_ink(fb: &mut Framebuffer, font: &crate::text::Font, (x, y): (i32, i32), measured: &str, text: &str) {
    let (dx, dy) = overflow::ink_offset(font, measured);
    font.draw(fb, x - dx, y - dy, text, INK);
}

/// Paints the face and what is on it into `fb` at the layout's place (the Basic frame round it when
/// the edge is 1).
pub fn paint(fb: &mut Framebuffer, l: &NetworkLayout, networks: &[Connected], s: &State) {
    let i = col(l.dpi);
    let e = l.edge;
    let q = l.dpi.quarters();
    fb.fill(Rect::new(e, e, l.width - 2 * e, l.height - 2 * e), overflow::FACE);
    overflow::paint_band(fb, l.band);
    let font = l.dpi.letters(false);
    let bold = crate::text::segoe_bold(l.dpi.segoe_px());
    draw_from_ink(fb, font, (e + HEADER_INK[i].0, e + HEADER_INK[i].1), HEADER, HEADER);
    // The refresh button: its icon on the face, the whole hot or pressed button over it, `lit` of
    // 255 of it.
    let r = l.refresh;
    let icon = crate::luna::icon_of(REFRESH_ICON[i].bytes(), 4 * q);
    fb.draw_icon(&icon, r.x + q, r.y + q);
    let (press, lit) = s.refresh;
    if press != Press::Normal {
        let row0 = if press == Press::Pressed { r.h } else { 0 };
        let pic = REFRESH_BOX[i].bytes();
        for y in 0..r.h {
            for x in 0..r.w {
                let under = fb.get(r.x + x, r.y + y);
                fb.set(r.x + x, r.y + y, super::mix(under, straight(pic, r.w, x, row0 + y), lit));
            }
        }
    }
    // The networks.
    let size = if i == 0 { 0 } else { 1 };
    for (k, n) in networks.iter().enumerate() {
        let top = e + LIST_TOP[i] + PITCH[i] * k as i32;
        let pic = match n.kind {
            Kind::Home => HOME[size],
            // PROVISIONAL: a domain network as a work one (pnidui.dll has no other building).
            Kind::Work | Kind::Domain => WORK[size],
            Kind::Public => PUBLIC[size],
        };
        let px = if size == 0 { 32 } else { 48 };
        fb.draw_icon(&crate::luna::icon_of(pic.bytes(), px), e + PICTURE_AT[i].0, top + PICTURE_AT[i].1);
        let (nx, ny) = NAME_INK[i];
        draw_from_ink(fb, bold, (e + nx, top + ny), "Network", &n.name);
        let (ax, ay) = ACCESS_INK[i];
        draw_from_ink(fb, font, (e + ax, top + ay), "Internet access", n.access.words());
    }
    // The link, underlined under the pointer.
    font.draw(fb, l.link_at.0, l.link_at.1, LINK, overflow::LINK);
    if s.link_hot {
        fb.fill(l.underline, overflow::LINK);
    }
    if e == 1 {
        fb.frame(Rect::new(0, 0, l.width, l.height), overflow::FRAME, overflow::FRAME);
    }
}

/// Paints the Aero flyout into `fb`, the window's picture with DWM's shadow round it (as
/// `volume::paint_aero`).
#[allow(clippy::too_many_arguments)]
pub fn paint_aero(fb: &mut Framebuffer, l: &NetworkLayout, glass: &Framebuffer, at: (i32, i32), screen: (i32, i32), networks: &[Connected], s: &State) {
    let [left, top, ..] = flyout::SHADOW;
    flyout::paint(fb, l.dpi, left, top, l.width, l.height, glass, at, screen);
    let mut window = Framebuffer::new(l.width, l.height, 0);
    paint(&mut window, l, networks, s);
    let e = l.edge;
    fb.blit_part(&window, Rect::new(e, e, l.width - 2 * e, l.height - 2 * e), left + e, top + e);
}

#[cfg(test)]
mod tests {
    use super::*;

    const DPIS: [Dpi; 5] = [Dpi::P100, Dpi::P125, Dpi::P150, Dpi::P175, Dpi::P200];

    /// The faces Windows 7 drew with one network (inside DWM's frame): their size and band.
    #[test]
    fn the_flyout_is_laid_out_as_windows_7s() {
        let faces = [(264, 114, 73), (331, 154, 100), (397, 177, 112), (464, 210, 132), (530, 232, 146)];
        for (dpi, (w, h, band)) in DPIS.into_iter().zip(faces) {
            let e = flyout::border(dpi);
            let l = layout(dpi, e, 1);
            assert_eq!((l.width - 2 * e, l.height - 2 * e, l.band.y - e), (w, h, band), "{dpi:?}");
            assert_eq!(layout(dpi, e, 0).height, l.height, "no network: one row's room");
        }
        let l = layout(Dpi::P100, 0, 2);
        assert_eq!(l.band.y, 73 + 48);
        assert_eq!(l.refresh, Rect::new(237, 2, 24, 24));
        assert_eq!(part_at(&l, 240, 10), Some(Part::Refresh));
        assert_eq!(part_at(&l, l.link.x + 3, l.link.y + 3), Some(Part::Link));
        assert_eq!(part_at(&l, 2, 2), None);
    }
}
