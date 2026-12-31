//! Draws Settings: the sidebar with the search, the page's rows with their controls, and the bar that offers a restart.
//! What can be clicked, and what Tab goes through, is noted as it is drawn.

use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

use super::board::{self, Board, Drop, On};
use super::model::{self, ADDS, GROUPS, HOSTS, Kind, P_CONTROL, P_LIMITS, P_LOOK, Row, Set, TRAY_OPTS, What};
use crate::sys::limits::{Link, Place, Tool};
use crate::util;
use super::picture::{self, Part, Picture, Strip};
use super::{Ctl, HEAD, M, PAGES, SIDE, Settings, State, colour, what_of};
use crate::ui::anim::{self, Curve, Tween};
use crate::ui::commands::{self, COMMANDS};
use crate::ui::config::{self, BAR_ITEMS, BarForm, CONTROLS, Config, Edge, GESTURES};
use crate::ui::draw::{self, Canvas, Color, R, Text, hex, icon, round, theme};
use crate::ui::looks::{self, BACKDROPS, LOOKS};
use crate::ui::quick::{self, Act};
use crate::ui::quick_view::{self, View};
use crate::ui::update::{self, Stage};
use crate::ui::{App, gdi, topbar};

const WARN: Color = hex(0xf5a524, 1.0);
const ROW: f32 = 38.0;
/// Rows that belong together lie on one card: around what is on it, at its sides, and above the first and under the last.
const PAD: f32 = 14.0;
const LIP: f32 = 5.0;
const SLIDER_W: f32 = 180.0;
/// The bar along the bottom that offers a restart.
const FOOT: f32 = 58.0;

/// How high an account's row is, how much higher a row whose control lies under its name, and one whose picker is open.
const ACCOUNT: f32 = 46.0;
const UNDER: f32 = 34.0;
const PICKER: f32 = 178.0;

pub fn render(a: &mut App) {
    let cfg = config::get();
    let pins: Vec<String> = cfg.dock_pinned.iter().map(|p| crate::ui::pins::name(p, &a.index)).collect();
    a.settings.s.copies = crate::ui::clipboard::counts(a);
    // The control centre as it is now, for the page that has it.
    let mut centre = (a.settings.s.pres.open && (a.settings.s.page == P_CONTROL || !a.settings.s.query.trim().is_empty())).then(|| quick::picture_view(a));
    if a.settings.s.page == P_LIMITS || !a.settings.s.query.trim().is_empty() {
        (a.settings.s.accounts, a.settings.s.places) = (a.extras.limits.clone(), a.extras.places.clone());
    }
    let Settings { hwnd, surf, s } = &mut a.settings;
    let hwnd = *hwnd;
    if s.pres.gone() {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        if surf.w > 0 {
            surf.rest();
            s.fonts.clear();
            crate::ui::idle::trim_soon();
        }
        return;
    }
    let finding = !s.query.trim().is_empty();
    if (s.page == P_LOOK || finding) && s.fonts.is_empty() {
        s.fonts = draw::installed_fonts();
    }
    let list = if finding { model::find(&s.query, &cfg, s, &pins) } else { model::rows(s.page, s.dock, &cfg, s, &pins) };
    let k = s.pres.t.value();
    let mut moving = s.pres.moving();
    for r in &list {
        if let Row::Set(Set { key, kind: Kind::Toggle, .. }) = r {
            let target = if model::toggle_value(&cfg, key, s.sign_in) { 1.0 } else { 0.0 };
            let t = s.knobs.entry(key).or_insert_with(|| Tween::new(target));
            if (t.target() - target).abs() > f32::EPSILON {
                t.to(target, 160, Curve::Out);
            }
            moving |= !t.done();
        }
    }
    let (w, h) = s.size;
    let restart = model::at_start(&cfg) != s.started;
    let view = R::new(M + SIDE + 1.0, M + HEAD, w - SIDE - 2.0, h - HEAD - 1.0 - if restart { FOOT } else { 0.0 });
    s.view = view;
    s.scroll = s.scroll.clamp(0.0, s.furthest());
    if s.glide.target() != s.scroll {
        if std::mem::take(&mut s.glides) { s.glide.to(s.scroll, 160, Curve::Out) } else { s.glide.set(s.scroll) }
    }
    moving |= !s.glide.done();
    let lit = match s.hover {
        Some(Ctl::Section(i)) if finding || i != s.page => Some(section(h, i)),
        _ => None,
    };
    s.glow.to(lit, false);
    moving |= s.glow.moving();
    // Whole pixels, so the text is as sharp as when it rests.
    let scroll = (s.glide.value() * surf.scale).round() / surf.scale;
    let furthest = s.furthest();
    let mut out = None;
    surf.draw(w + M * 2.0, h + M * 2.0, |c| {
        // A window this large says as much with half the way.
        c.with_transform(0.94 + 0.06 * k, M + w / 2.0, M + h / 2.0, 0.0, 0.0, |c| {
            c.panel(M, M, w, h, round::PANEL);
            // The sidebar, as round as the window on its left and straight on its right; the edge of the window stays seen around it.
            c.push_clip(R::new(M, M, SIDE, h));
            c.rrect(M + 1.0, M + 1.0, w - 2.0, h - 2.0, round::PANEL - 1.0, theme::stage().alpha(0.5));
            c.pop_clip();
            // The cards are 28 from the page's sides, what is on them and every heading in one line inside that.
            let cx = view.x + 28.0 + PAD;
            let mut p = Page { cfg: &cfg, s, cx, cw: (view.w - 56.0).min(900.0) - PAD * 2.0, hits: Vec::new(), stops: Vec::new(), pic: None, boards: Vec::new(), centre: centre.take(), jump: None, tip: None, list: None };
            p.side(c, h);
            p.header(c, w, finding);
            if restart {
                p.foot(c, R::new(view.x, view.bottom(), view.w, FOOT));
            }
            // The page, scrolled and clipped to the view; only what is inside the view can be clicked.
            let fixed = p.hits.len();
            let mut end = 0.0;
            // Its ends fade inside the window's round corners.
            let inner = R::new(view.x + 24.0, view.y, view.w - 48.0, view.h);
            c.scrolled(inner, scroll, furthest - scroll, |c| {
                let top = view.y + 4.0 - scroll;
                end = p.rows(c, &list, top) - top;
                p.ring(c, true);
            });
            let page = p.hits.split_off(fixed);
            p.hits.extend(page.into_iter().filter(|(r, _)| r.cy() > view.y && r.cy() < view.bottom()));
            p.ring(c, false);
            p.dragged(c);
            // A thin scroll indicator.
            if end > view.h {
                let total = end + 28.0;
                let th = (view.h * view.h / total).max(30.0);
                let ty = view.y + (view.h - th) * (scroll / (total - view.h).max(1.0)).clamp(0.0, 1.0);
                c.rrect(view.right() - 7.0, ty + 4.0, 3.0, th - 8.0, 1.5, theme::fill_hover().alpha(2.0));
            }
            // Over everything else.
            let window = R::new(M, M, w, h);
            p.fonts(c, window);
            p.tooltip(c, window);
            out = Some((p.hits, p.stops, p.pic, p.boards, p.jump.map(|y| y - view.y - 8.0 + scroll), end, p.list));
        });
    });
    if let Some((hits, stops, pic, boards, jump, end, at)) = out {
        if let (Some(l), Some(y)) = (&mut s.list, at) {
            (l.scroll, l.follow) = (y, false);
        }
        // Longer or shorter than it was, or a heading to go to: drawn again with the scroll held inside the page.
        let again = (s.content_h - end).abs() > 1.0 || jump.is_some();
        (s.hits, s.stops, s.pic, s.boards, s.content_h, s.jump) = (hits, stops, pic, boards, end, None);
        if let Some(y) = jump {
            s.scroll = y;
        }
        if again {
            gdi::invalidate(hwnd);
        }
    }
    surf.present(s.origin.0, s.origin.1, k);
    if moving {
        anim::frame(hwnd);
    }
}

/// What a page is drawn with, and what was noted while drawing it.
struct Page<'a> {
    cfg: &'a Config,
    s: &'a State,
    /// Where text begins, and how wide the rows are; the cards reach `PAD` further on both sides (see `wide`).
    cx: f32,
    cw: f32,
    hits: Vec<(R, Ctl)>,
    stops: Vec<(R, Ctl)>,
    pic: Option<Picture>,
    boards: Vec<Board>,
    centre: Option<View>,
    jump: Option<f32>,
    /// The explanation that shows, and its "i".
    tip: Option<(R, String)>,
    /// How far the list of fonts is scrolled.
    list: Option<f32>,
}

/// How far apart the pages' names are in a window `h` high, and how much further where a group begins: closer together in a
/// low window, so that all of them are there.
fn sections(h: f32) -> (f32, f32) {
    let step = ((h - 62.0 - 12.0) / PAGES.len() as f32).min(38.0);
    (step, ((h - 62.0 - 52.0 - step * PAGES.len() as f32) / GROUPS.len() as f32).clamp(0.0, 12.0))
}

/// Where the name of page `i` is.
fn section(h: f32, i: usize) -> f32 {
    let (step, gap) = sections(h);
    M + 62.0 + i as f32 * step + GROUPS.iter().filter(|g| **g <= i).count() as f32 * gap
}

fn chip_text() -> Text {
    Text::new(12.5, theme::text()).w(500)
}

fn seg_text() -> Text {
    Text::new(12.0, theme::text()).w(600)
}

fn seg_width(opts: &[&str]) -> f32 {
    opts.iter().map(|o| draw::measure(o, &seg_text()) + 20.0).sum::<f32>() + 6.0
}

fn button_width(label: &str) -> f32 {
    draw::measure(label, &chip_text()) + 28.0
}

fn name_text() -> Text {
    Text::new(13.5, theme::text()).w(500)
}

/// What a group of rows is called, above its card.
fn head_text() -> Text {
    Text::new(12.5, theme::muted()).w(600)
}

/// A setting or something like it, which lies on a card with the ones beside it.
fn row_on_card(r: &Row) -> bool {
    matches!(r, Row::Set(_) | Row::Key(_) | Row::Account(_) | Row::Found(_) | Row::Gone(_))
}

/// Whether the dock or the bar goes up to the screen's edge.
fn touches(s: &Strip) -> bool {
    matches!(s.form, BarForm::Hanging | BarForm::Bar)
}

/// How high `text` is, wrapped in `w`.
fn height(text: &str, t: &Text, w: f32) -> f32 {
    draw::block(text, t, w, &[]).map_or(18.0, |b| b.h.ceil())
}

impl Page<'_> {
    fn hot(&self, c: Ctl) -> bool {
        self.s.hover == Some(c)
    }

    fn down(&self, c: Ctl) -> bool {
        self.s.pressed == Some(c)
    }

    /// Something to click that Tab stops at too.
    fn add(&mut self, r: R, c: Ctl) {
        self.hits.push((r, c));
        self.stops.push((r, c));
    }

    /// The page's whole width, cards and all, from `y` on.
    fn wide(&self, y: f32, h: f32) -> R {
        R::new(self.cx - PAD, y, self.cw + PAD * 2.0, h)
    }

    // ----------------------------------------------------------------------------------------------- around the page

    fn side(&mut self, c: &mut Canvas, h: f32) {
        let r = R::new(M + 12.0, M + 14.0, SIDE - 24.0, 34.0);
        let typing = self.s.editing.as_ref().is_some_and(|e| e.0 == "search");
        let value = if typing { self.s.editing.as_ref().map(|e| e.1.clone()).unwrap_or_default() } else { self.s.query.clone() };
        if !value.is_empty() {
            let x = R::new(r.right() - 30.0, r.y, 30.0, r.h);
            c.icon(icon::CLOSE, x.cx(), x.cy(), 10.0, if self.hot(Ctl::SearchClear) { theme::text() } else { theme::muted() }, 1.8);
            self.hits.push((x, Ctl::SearchClear));
        }
        c.field(r, self.hot(Ctl::Search), typing);
        c.icon(icon::SEARCH, r.x + 17.0, r.cy(), 14.0, theme::muted(), 1.7);
        self.field_text(c, R::new(r.x + 32.0, r.y, r.w - 60.0, r.h), &value, "Search settings", typing, false);
        self.add(r, Ctl::Search);
        let finding = !self.s.query.trim().is_empty();
        let mut y = 0.0;
        let step = sections(h).0;
        let (gy, lit) = self.s.glow.seen();
        c.rrect(M + 10.0, gy, SIDE - 20.0, step - 3.0, round::ROW, theme::fill_hover().alpha(lit));
        for (i, (_, name, ic)) in PAGES.iter().enumerate() {
            y = section(h, i);
            let r = R::new(M + 10.0, y, SIDE - 20.0, step - 3.0);
            let on = i == self.s.page && !finding;
            if on {
                c.rrect(r.x, r.y, r.w, r.h, round::ROW, theme::fill_sel());
            }
            c.icon(ic, r.x + 20.0, r.cy(), 15.0, if on { theme::accent().lerp(theme::text(), 0.25) } else { theme::muted() }, 1.7);
            c.text(name, r.x + 38.0, r.y, r.w - 44.0, r.h, &Text::new(13.0, theme::text()).w(if on { 600 } else { 400 }));
            self.add(r, Ctl::Section(i));
        }
        if M + h - 44.0 <= y + step {
            return;
        }
        if let Some((new, stage)) = update::offer() {
            self.newer(c, R::new(M + 10.0, M + h - 50.0, SIDE - 20.0, 40.0), &crate::sys::update::name(new), &stage);
        } else {
            let y = M + h - 40.0;
            c.app_mark(R::new(M + 20.0, y, 20.0, 20.0));
            c.text(&format!("Hull {}", env!("CARGO_PKG_VERSION")), M + 48.0, y, 120.0, 20.0, &Text::new(12.0, theme::muted()));
        }
    }

    /// A newer Hull is out, in the place of this one's version: a click puts it in.
    fn newer(&mut self, c: &mut Canvas, r: R, new: &str, stage: &Stage) {
        let (title, sub) = match stage {
            Stage::Out => (format!("Update to {new}"), concat!("This is ", env!("CARGO_PKG_VERSION"))),
            Stage::Installing => (format!("Updating to {new}…"), "Hull starts again"),
            Stage::Failed(_) => (format!("Try {new} again"), "Could not update"),
        };
        let live = *stage != Stage::Installing;
        c.with_transform(if live && self.down(Ctl::Update) { 0.97 } else { 1.0 }, r.cx(), r.cy(), 0.0, 0.0, |c| {
            c.card(r, round::ROW, live && self.hot(Ctl::Update), 0.0);
            c.app_mark(R::new(r.x + 10.0, r.cy() - 11.0, 22.0, 22.0));
            let x = r.x + 42.0;
            c.text(&title, x, r.y + 4.0, r.right() - x - 6.0, 17.0, &Text::new(12.5, theme::text()).w(600));
            c.text(sub, x, r.y + 20.0, r.right() - x - 6.0, 15.0, &Text::new(11.0, theme::muted()));
        });
        if live {
            self.add(r, Ctl::Update);
        }
    }

    fn header(&mut self, c: &mut Canvas, w: f32, finding: bool) {
        let cr = R::new(M + w - 44.0, M + 14.0, 30.0, 30.0);
        if self.hot(Ctl::Close) {
            c.rrect(cr.x, cr.y, cr.w, cr.h, round::ROW, theme::fill_hover());
        }
        c.icon(icon::CLOSE, cr.cx(), cr.cy(), 13.0, if self.hot(Ctl::Close) { theme::text() } else { theme::muted() }, 1.8);
        let mut right = cr.x - 8.0;
        // What can be done now, and nothing else: undo after a change, reset on a page that has changes.
        let mut quiet = |p: &mut Self, label: &str, ic: &'static str, ctl: Ctl| {
            let hot = p.hot(ctl);
            let t = Text::new(12.5, if hot { theme::text() } else { theme::muted() }).w(500);
            let bw = draw::measure(label, &t) + 40.0;
            let r = R::new(right - bw, cr.y, bw, 30.0);
            if hot {
                c.rrect(r.x, r.y, r.w, r.h, round::ROW, theme::fill_hover().alpha(if p.down(ctl) { 1.6 } else { 1.0 }));
            }
            c.icon(ic, r.x + 16.0, r.cy(), 13.0, t.color, 1.7);
            c.text(label, r.x + 28.0, r.y, r.w - 30.0, r.h, &t);
            p.add(r, ctl);
            right = r.x - 2.0;
        };
        if super::can_undo() {
            quiet(self, "Undo", icon::UNDO, Ctl::Undo);
        }
        if !finding && model::page_changed(self.cfg, self.s.page) {
            quiet(self, "Reset page", icon::RESET, Ctl::ResetPage);
        }
        self.add(cr, Ctl::Close);
        let title = if finding { "Search" } else { PAGES[self.s.page].1 };
        c.text(title, self.cx, M + 14.0, (right - self.cx - 8.0).max(40.0), 30.0, &Text::new(20.0, theme::text()).w(600));
    }

    /// A card of its own under the page, as wide as the page's.
    fn foot(&mut self, c: &mut Canvas, r: R) {
        let r = self.wide(r.y + 2.0, r.h - 16.0);
        c.card(r, round::CARD, false, 1.0);
        let bw = button_width("Restart now");
        c.text("Restart Hull to apply your changes.", self.cx, r.y, r.w - bw - PAD * 3.0, r.h, &Text::new(13.0, theme::text()));
        self.button(c, R::new(r.right() - 6.0 - bw, r.cy() - 15.0, bw, 30.0), "Restart now", Ctl::Restart, true);
    }

    /// The ring around the control that has the keyboard.
    fn ring(&self, c: &mut Canvas, page: bool) {
        let Some(f) = self.s.focus else { return };
        let Some((r, _)) = self.stops.iter().find(|s| s.1 == f) else { return };
        // The page's are drawn inside its clip, the rest over everything.
        if (r.x > self.s.view.x && r.y > self.s.view.y - 4.0) == page {
            let o = r.inset(-3.0);
            c.rrect_line(o.x, o.y, o.w, o.h, round::ROW + 3.0, theme::text().alpha(0.9), 1.5);
        }
    }

    // ------------------------------------------------------------------------------------------------------- controls

    fn button(&mut self, c: &mut Canvas, r: R, label: &str, ctl: Ctl, strong: bool) {
        let (hot, down) = (self.hot(ctl), self.down(ctl));
        let t = chip_text().center().color(if strong { theme::on_accent() } else { theme::text() });
        c.with_transform(if down { 0.97 } else { 1.0 }, r.cx(), r.cy(), 0.0, 0.0, |c| {
            if strong {
                c.rrect(r.x, r.y, r.w, r.h, round::ROW, if hot { theme::accent().lerp(theme::text(), 0.12) } else { theme::accent() });
            } else {
                c.card(r, round::ROW, hot, 0.0);
            }
            c.text(label, r.x, r.y, r.w, r.h, &t);
        });
        self.add(r, ctl);
    }

    /// A segmented control from `x`; `sel` is the choice that is on, and the only one Tab stops at.
    fn segmented(&mut self, c: &mut Canvas, x: f32, cy: f32, opts: &[&str], sel: usize, ctl: impl Fn(usize) -> Ctl) {
        let r = R::new(x, cy - 15.0, seg_width(opts), 30.0);
        c.card(r, round::ROW, false, 0.0);
        let mut x = r.x + 3.0;
        for (j, o) in opts.iter().enumerate() {
            let on = sel == j;
            let ow = draw::measure(o, &seg_text()) + 20.0;
            let sr = R::new(x, r.y + 3.0, ow, r.h - 6.0);
            if on {
                c.rrect(sr.x, sr.y, sr.w, sr.h, round::CHIP, theme::fill_sel().alpha(1.5));
            } else if self.hot(ctl(j)) {
                c.rrect(sr.x, sr.y, sr.w, sr.h, round::CHIP, theme::fill());
            }
            c.text(o, sr.x, sr.y, sr.w, sr.h, &Text::new(12.0, if on || self.hot(ctl(j)) { theme::text() } else { theme::muted() }).w(if on { 600 } else { 500 }).center());
            self.hits.push((sr, ctl(j)));
            if on {
                self.stops.push((sr, ctl(j)));
            }
            x += ow;
        }
    }

    /// What a field holds, or `empty`; while typing, its end stays in sight, with the caret after it.
    fn field_text(&self, c: &mut Canvas, r: R, value: &str, empty: &str, typing: bool, mono: bool) {
        let t = |col: Color| if mono { Text::new(12.5, col).mono() } else { Text::new(13.0, col) };
        c.push_clip(r);
        let w = if value.is_empty() { 0.0 } else { draw::measure(value, &t(theme::text())) };
        let x = if typing { r.x - (w + 4.0 - r.w).max(0.0) } else { r.x };
        if value.is_empty() {
            // Clear of the caret.
            c.text(empty, r.x + if typing { 5.0 } else { 0.0 }, r.y, r.w, r.h, &t(theme::muted()));
        } else {
            if typing && self.s.whole {
                c.rect(x - 1.0, r.cy() - 9.0, w + 2.0, 18.0, theme::accent().alpha(0.45));
            }
            c.text(value, x, r.y, if typing { w + 40.0 } else { r.w }, r.h, &t(theme::text()));
        }
        if typing {
            c.rect(x + w + 1.0, r.cy() - 8.0, 1.5, 16.0, theme::text());
        }
        c.pop_clip();
    }

    /// Chips that wrap, from `y` and from where the cards begin: what they say, an icon and what they do. Returns the bottom.
    /// At most `most` lines, the last chip then showing the rest.
    fn chips(&mut self, c: &mut Canvas, items: &[(String, &'static str, Ctl)], y: f32, most: Option<usize>, after: bool) -> f32 {
        const H: f32 = 30.0;
        let all = self.wide(y, 0.0);
        let wide = |label: &str| draw::measure(label, &chip_text()) + 38.0;
        let more = |n: usize| wide(&format!("{n} more")) - 14.0;
        let mut at: Vec<R> = Vec::new();
        let (mut x, mut line) = (all.x, 0usize);
        for (i, (label, ..)) in items.iter().enumerate() {
            let w = wide(label);
            if x + w > all.right() && x > all.x {
                (x, line) = (all.x, line + 1);
            }
            if most.is_some_and(|m| line >= m) {
                // Room for "n more" at the end of the last line.
                while at.last().is_some_and(|l| l.right() + 6.0 + more(items.len() - at.len()) > all.right()) {
                    at.pop();
                }
                let _ = i;
                break;
            }
            at.push(R::new(x, y + line as f32 * (H + 6.0), w, H));
            x += w + 6.0;
        }
        for (r, (label, ic, ctl)) in at.iter().zip(items) {
            let hot = self.hot(*ctl);
            c.card(*r, round::ROW, hot, 0.0);
            let col = if hot { theme::text() } else { theme::muted() };
            if after {
                c.text(label, r.x + 12.0, r.y, r.w - 34.0, r.h, &chip_text());
                c.icon(ic, r.right() - 15.0, r.cy(), 10.0, col, 1.8);
            } else {
                c.icon(ic, r.x + 16.0, r.cy(), 14.0, col, 1.7);
                c.text(label, r.x + 29.0, r.y, r.w - 34.0, r.h, &chip_text());
            }
            self.add(*r, *ctl);
        }
        let rest = items.len() - at.len();
        let last = at.last().copied().unwrap_or(R::new(all.x - 6.0, y, 0.0, H));
        let mut bottom = last.bottom();
        if rest > 0 || (most.is_none() && self.s.more && !after) {
            let label = if rest > 0 { format!("{rest} more") } else { "Show fewer".into() };
            let w = wide(&label) - 14.0;
            let mut r = R::new(last.right() + 6.0, last.y, w, H);
            if r.right() > all.right() {
                r = R::new(all.x, last.bottom() + 6.0, w, H);
                bottom = r.bottom();
            }
            let col = if self.hot(Ctl::More) { theme::text() } else { theme::muted() };
            c.text(&label, r.x, r.y, r.w, r.h, &chip_text().center().color(col));
            self.add(r, Ctl::More);
        }
        bottom
    }

    // ----------------------------------------------------------------------------------------------------------- rows

    /// Draws the rows from `y` and returns where they end.
    fn rows(&mut self, c: &mut Canvas, list: &[Row], top: f32) -> f32 {
        let mut y = top;
        if list.is_empty() {
            let t = Text::new(13.5, theme::text()).wrap();
            c.text("No setting matches. Try another word, such as “hide”, “corners” or “trackpad”.", self.cx, y + 6.0, self.cw, 44.0, &t);
            return y + 50.0;
        }
        // What follows a heading is close to it, anything else a little apart.
        let mut headed = true;
        let mut on_card = false;
        for (i, row) in list.iter().enumerate() {
            let is_row = row_on_card(row);
            if is_row && !on_card {
                // The rows from here to the next heading lie on one card.
                y += if headed { 0.0 } else { 10.0 };
                let h: f32 = list[i..].iter().take_while(|r| row_on_card(r)).map(|r| self.row_height(r)).sum();
                c.card(self.wide(y, h + LIP * 2.0), round::CARD, false, 0.0);
                y += LIP;
            } else if !is_row && on_card {
                y += LIP;
            }
            on_card = is_row;
            headed = matches!(row, Row::Head(_) | Row::From(..));
            y = match row {
                Row::Head(t) => {
                    y += if y > top { 18.0 } else { 0.0 };
                    if self.s.jump == Some(*t) {
                        self.jump = Some(y);
                    }
                    c.text(t, self.cx, y, self.cw, 24.0, &head_text());
                    y + 28.0
                }
                Row::From(t, page, dock) => {
                    y += if y > top { 18.0 } else { 0.0 };
                    let ctl = Ctl::Go(*page, *dock);
                    let col = if self.hot(ctl) { theme::text() } else { theme::muted() };
                    let tw = draw::measure(t, &head_text());
                    c.text(t, self.cx, y, self.cw, 24.0, &head_text().color(col));
                    c.icon(icon::CHEVRON_RIGHT, self.cx + tw + 11.0, y + 12.5, 10.0, col, 1.8);
                    self.add(R::new(self.cx - 4.0, y, tw + 26.0, 24.0), ctl);
                    y + 28.0
                }
                Row::Warn(t, label, key) => self.warn(c, t, label, key, y),
                Row::Note(t) => {
                    let f = Text::new(12.5, theme::muted()).wrap();
                    let h = height(t, &f, self.cw);
                    c.text(t, self.cx, y, self.cw, h + 2.0, &f);
                    y + h + 8.0
                }
                Row::Looks => self.looks(c, y),
                Row::Screen => self.screen(c, y),
                Row::Adder => self.adder(c, y),
                Row::Tabs => {
                    y += 22.0;
                    let dock = self.s.dock;
                    self.segmented(c, self.cx - PAD, y + 15.0, &["Dock", "Top bar"], usize::from(!dock), |j| Ctl::Part(j == 0));
                    y + 30.0
                }
                Row::Controls => self.controls(c, y),
                Row::Set(s) => self.set(c, s, y),
                Row::Key(i) => self.key(c, *i, y),
                Row::Account(i) => match self.s.accounts.get(*i) {
                    Some(a) => {
                        let sub = if a.plan.is_empty() { a.said() } else { format!("{}: {}", a.plan, a.said()) };
                        self.account(c, y, &a.name, &a.title(self.cfg.limit_emails), &sub, &[("Remove", Ctl::Forget(*i))])
                    }
                    None => y,
                },
                Row::Found(i) => match self.s.places.get(*i) {
                    Some(p) => self.found(c, y, p, *i),
                    None => y,
                },
                Row::Gone(i) => self.account(c, y, "", util::file_name(&self.cfg.limits_off[*i]).trim_end_matches(".json"), "Taken away", &[("Show again", Ctl::Back(*i))]),
            };
        }
        if on_card { y + LIP } else { y }
    }

    /// How high a row on a card is.
    fn row_height(&self, row: &Row) -> f32 {
        match row {
            Row::Set(s) => {
                let picker = if matches!(s.kind, Kind::Colour) && self.s.picking == Some(s.key) { PICKER } else { 0.0 };
                ROW + picker + if self.fit(s).1 { UNDER } else { 0.0 }
            }
            Row::Key(_) => ROW,
            Row::Account(i) if *i >= self.s.accounts.len() => 0.0,
            Row::Found(i) if *i >= self.s.places.len() => 0.0,
            Row::Account(_) | Row::Found(_) | Row::Gone(_) => ACCOUNT,
            _ => 0.0,
        }
    }

    /// An account or a program that could have one: its logo, whose it is, a line about it, and its buttons.
    fn account(&mut self, c: &mut Canvas, y: f32, company: &str, title: &str, sub: &str, buttons: &[(&str, Ctl)]) -> f32 {
        let cy = y + ACCOUNT / 2.0;
        let tile = R::new(self.cx, cy - 16.0, 32.0, 32.0);
        if matches!(company, "Claude" | "Codex") {
            c.card(tile, round::ROW, false, 0.0);
            c.company(company, tile.cx(), tile.cy(), 17.0);
        } else {
            c.letter_tile(if company.is_empty() { title } else { company }, tile, round::ROW);
        }
        let mut x = self.cx + self.cw;
        for (i, (label, ctl)) in buttons.iter().enumerate().rev() {
            let w = button_width(label);
            x -= w;
            self.button(c, R::new(x, cy - 16.0, w, 32.0), label, *ctl, false);
            x -= if i > 0 { 6.0 } else { 12.0 };
        }
        let w = x - tile.right() - 12.0;
        c.text(title, tile.right() + 12.0, cy - 19.0, w, 20.0, &Text::new(13.5, theme::text()).w(500));
        c.text(sub, tile.right() + 12.0, cy + 1.0, w, 18.0, &Text::new(12.0, theme::muted()).num());
        y + ACCOUNT
    }

    fn found(&mut self, c: &mut Canvas, y: f32, p: &Place, i: usize) -> f32 {
        let title = p.title(self.cfg.limit_emails);
        let (sub, buttons): (&str, &[(&str, Ctl)]) = match (p.tool, p.link) {
            (Tool::Claude, Link::Can) => ("Claude Code can tell Hull its limits, with a paid plan", &[("Connect", Ctl::Found(i, true))]),
            (Tool::Claude, Link::Ours) => ("Connected. Ask it something in a terminal to see its limits", &[("Disconnect", Ctl::Found(i, true))]),
            (Tool::Claude, _) => ("Claude Code has another status line; put Hull's in its place", &[("Copy", Ctl::Found(i, true)), ("Open file", Ctl::Found(i, false))]),
            (Tool::Codex, Link::Ours) => ("Nothing yet. Its limits show once you have used it", &[("Remove", Ctl::Found(i, true))]),
            (Tool::Codex, _) => ("Its limits are on this PC already", &[("Add", Ctl::Found(i, true))]),
        };
        self.account(c, y, p.name(), &title, sub, buttons)
    }

    fn warn(&mut self, c: &mut Canvas, t: &str, label: &str, key: &'static str, y: f32) -> f32 {
        let f = Text::new(12.5, theme::text()).wrap();
        let bw = button_width(label);
        let tw = self.cw + PAD * 2.0 - 62.0 - bw;
        let h = (height(t, &f, tw) + 18.0).max(42.0);
        let r = self.wide(y + 2.0, h);
        c.rrect(r.x, r.y, r.w, r.h, round::CARD, WARN.alpha(0.16));
        c.icon(icon::WARN, r.x + 20.0, r.cy(), 16.0, WARN, 1.8);
        let th = height(t, &f, tw);
        c.text(t, r.x + 38.0, r.cy() - th / 2.0, tw, th + 2.0, &f);
        self.button(c, R::new(r.right() - 6.0 - bw, r.cy() - 15.0, bw, 30.0), label, Ctl::Button(key), false);
        r.bottom() + 10.0
    }

    /// Each theme in its own colours, letters and corners: a little screen with its bar and its dock. They lie on a card, where
    /// one that has Hull's own background is seen without a line around it.
    fn looks(&mut self, c: &mut Canvas, y: f32) -> f32 {
        let on = looks::current(self.cfg).map(|l| l.id);
        let n = if self.cw > 560.0 { 5 } else { 4 };
        const GAP: f32 = 8.0;
        const EDGE: f32 = 8.0;
        let about = looks::current(self.cfg).map(|l| l.about).unwrap_or("This one is your own mix. A theme sets the colours, fonts and corners together.");
        let t = Text::new(12.5, theme::muted()).wrap();
        let ah = height(about, &t, self.cw);
        let (lines, all) = (LOOKS.len().div_ceil(n) as f32, self.wide(y, 0.0));
        let (gw, gh) = ((all.w - EDGE * 2.0 - GAP * (n - 1) as f32) / n as f32, 80.0);
        let under = y + EDGE + lines * (gh + GAP);
        c.card(self.wide(y, under - y + ah + 14.0), round::CARD, false, 0.0);
        for (i, l) in LOOKS.iter().enumerate() {
            let r = R::new(all.x + EDGE + (i % n) as f32 * (gw + GAP), y + EDGE + (i / n) as f32 * (gh + GAP), gw, gh);
            let (bg, fg, ac) = looks::colours(l);
            let (bg, fg, ac) = (hex(bg, 1.0), hex(fg, 1.0), hex(ac, 1.0));
            let (chosen, hot) = (on == Some(l.id), self.hot(Ctl::Look(i)));
            c.with_transform(if self.down(Ctl::Look(i)) { 0.98 } else { 1.0 }, r.cx(), r.cy(), 0.0, 0.0, |c| c.with_shape(draw::Shape::of(l.corners), |c| {
                c.rrect(r.x, r.y, r.w, r.h, round::ROW, bg);
                // Something of its accent behind what is see-through.
                if l.glass > 0 {
                    let g = l.glass as f32 / 100.0;
                    c.rrect_hgrad(r.x, r.y, r.w, r.h, round::ROW, &[(0.0, bg), (1.0, bg.lerp(ac, g))]);
                }
                if chosen {
                    c.rrect_line(r.x, r.y, r.w, r.h, round::ROW, theme::accent(), 2.0);
                } else if hot {
                    c.rrect(r.x, r.y, r.w, r.h, round::ROW, fg.alpha(0.07));
                }
                let font = if l.font.is_empty() { "Segoe UI Variable Text" } else { l.font };
                c.text_in(font, l.name, r.x + 12.0, r.y + 20.0, r.w - if chosen { 34.0 } else { 18.0 }, 13.0, 600, fg);
                // Its dock: a tile that is on, others, and the dot of one that runs.
                let d = R::new(r.x + 12.0, r.bottom() - 34.0, 68.0, 22.0);
                c.rrect(d.x, d.y, d.w, d.h, round::CHIP, fg.alpha(0.12));
                for (j, col) in [ac, fg.alpha(0.55), fg.alpha(0.3)].into_iter().enumerate() {
                    c.rrect(d.x + 5.0 + j as f32 * 20.0, d.y + 4.0, 14.0, 14.0, 4.5, col);
                }
                if chosen {
                    c.icon(icon::CHECK, r.right() - 17.0, r.y + 20.0, 13.0, fg, 2.2);
                }
            }));
            self.add(r, Ctl::Look(i));
        }
        c.text(about, self.cx, under + 2.0, self.cw, ah + 2.0, &t);
        under + ah + 14.0
    }

    /// How wide a setting's control is, and whether it has to go under its name.
    fn fit(&self, s: &Set) -> (f32, bool) {
        let control = match &s.kind {
            Kind::Toggle => 42.0,
            Kind::Seg => seg_width(model::seg_options(s.key)),
            Kind::Slider => SLIDER_W + 50.0,
            Kind::Colour => 156.0,
            Kind::Font => 220.0,
            Kind::Pick => 168.0,
            Kind::Button(label) => button_width(label),
            Kind::Place => {
                let spots = model::spots_for(self.cfg.zone_of(s.key)).0;
                seg_width(&model::HOSTS) + if spots.is_empty() { 0.0 } else { seg_width(spots) + 8.0 }
            }
            Kind::Tray(_) => seg_width(&TRAY_OPTS),
            Kind::Pin(_) => button_width("Unpin"),
            Kind::Size => seg_width(&model::size_names(self.cfg, s.key)),
            Kind::Text(_) => 230.0,
            Kind::Calendar(_) => button_width("Remove"),
        };
        // Not beside its name in a narrow window: under it.
        (control, draw::measure(&s.title, &name_text()) + 58.0 + control > self.cw)
    }

    /// One setting: its name, its mark and explanation, and its control.
    fn set(&mut self, c: &mut Canvas, s: &Set, y: f32) -> f32 {
        let (control, under) = self.fit(s);
        let tt = name_text();
        let tw = draw::measure(&s.title, &tt);
        let cy = y + ROW / 2.0;
        c.text(&s.title, self.cx, y, (self.cw - if under { 60.0 } else { control + 60.0 }).max(tw.min(self.cw - 60.0)) + 2.0, ROW, &tt);
        let mut x = self.cx + tw + 8.0;
        let mut bottom = y + ROW;
        if let Some(what) = s.what() {
            if !s.info.is_empty() {
                let r = R::new(x, cy - 11.0, 22.0, 22.0);
                let lit = self.hot(Ctl::Info(what)) || (self.s.help && self.s.focus.and_then(what_of) == Some(what));
                let col = if lit { theme::text() } else { theme::muted() };
                c.knob(r.cx(), r.cy(), 7.5, if lit { theme::fill_sel().alpha(1.5) } else { theme::fill() }, None);
                c.text("i", r.x, r.y, r.w, r.h, &Text::new(10.5, col).w(600).center());
                if lit {
                    self.tip = Some((r, s.info.clone()));
                }
                self.hits.push((r, Ctl::Info(what)));
                x += 24.0;
            }
            if !matches!(s.kind, Kind::Button(_)) && model::changed(self.cfg, what) {
                self.mark(c, x, cy, what);
            }
        }
        let (x, cy) = if under {
            bottom += UNDER;
            (self.cx, y + ROW + 12.0)
        } else {
            (self.cx + self.cw - control, cy)
        };
        self.control(c, s, R::new(x, cy - 16.0, control, 32.0));
        match &s.kind {
            Kind::Colour if self.s.picking == Some(s.key) => self.picker(c, s.key, bottom),
            _ => bottom,
        }
    }

    /// The mark of something changed; under the pointer it offers to put it back.
    fn mark(&mut self, c: &mut Canvas, x: f32, cy: f32, what: What) {
        let ctl = Ctl::Reset(what);
        let r = R::new(x, cy - 11.0, 22.0, 22.0);
        if self.hot(ctl) {
            let t = Text::new(12.0, theme::text()).w(500);
            c.icon(icon::RESET, r.cx(), r.cy(), 12.0, theme::text(), 1.8);
            c.text("Reset", r.right(), r.y, 60.0, r.h, &t);
        } else {
            c.knob(r.cx(), r.cy(), 3.0, theme::accent().lerp(theme::text(), 0.2), None);
        }
        self.hits.push((r, ctl));
    }

    fn control(&mut self, c: &mut Canvas, s: &Set, r: R) {
        let (key, cfg) = (s.key, self.cfg);
        let cy = r.cy();
        match &s.kind {
            Kind::Toggle => {
                let ctl = Ctl::Toggle(key);
                let v = self.s.knobs.get(key).map(|t| t.value()).unwrap_or(0.0);
                let r = R::new(r.right() - 42.0, cy - 12.0, 42.0, 24.0);
                c.with_transform(if self.down(ctl) { 0.95 } else { 1.0 }, r.cx(), r.cy(), 0.0, 0.0, |c| {
                    c.rrect(r.x, r.y, r.w, r.h, 12.0, theme::fill_sel().alpha(1.8).lerp(theme::accent(), v));
                    c.knob(r.x + 12.0 + v * 18.0, r.cy(), 9.0, hex(0xffffff, 0.95), None);
                });
                self.add(r, ctl);
            }
            Kind::Seg => self.segmented(c, r.x, cy, model::seg_options(key), model::seg_value(cfg, key), |j| Ctl::Seg(key, j)),
            Kind::Slider => {
                let ctl = Ctl::Slider(key);
                let v = model::slider_value(cfg, key);
                let t = R::new(r.right() - SLIDER_W, cy - 12.0, SLIDER_W, 24.0);
                let k = v as f32 / 100.0;
                c.rrect(t.x, cy - 2.0, t.w, 4.0, 2.0, theme::fill_sel().alpha(1.6));
                if v > 0 {
                    c.rrect(t.x, cy - 2.0, t.w * k, 4.0, 2.0, theme::accent());
                }
                let size = if self.hot(ctl) || self.down(ctl) { 9.0 } else { 8.0 };
                c.handle(t.x + t.w * k, cy, size, theme::text(), None);
                let label = if v == 0 { "Off".to_string() } else { format!("{v}%") };
                c.text(&label, r.x, t.y, 38.0, t.h, &Text::new(12.0, theme::muted()).num().right());
                self.add(t, ctl);
            }
            Kind::Colour => {
                let ctl = Ctl::Colour(key);
                let open = self.s.picking == Some(key);
                c.card(r, round::ROW, self.hot(ctl) || open, 0.0);
                c.rrect(r.x + 8.0, cy - 9.0, 18.0, 18.0, 5.0, hex(model::colour_value(cfg, key), 1.0));
                if key == "icon_color" && cfg.icon_color.is_none() {
                    c.text("The accent", r.x + 36.0, r.y, r.w - 60.0, r.h, &Text::new(12.5, theme::text()));
                } else {
                    c.text(&model::field_value(cfg, key), r.x + 36.0, r.y, r.w - 60.0, r.h, &Text::new(12.5, theme::text()).mono());
                }
                self.chevron(c, r, open);
                self.add(r, ctl);
            }
            Kind::Font => {
                let ctl = Ctl::Fonts(key);
                let open = self.s.list.as_ref().is_some_and(|l| l.key == key);
                c.card(r, round::ROW, self.hot(ctl) || open, 0.0);
                let name = model::field_value(cfg, key);
                let name = if name.is_empty() { draw::own_font(key != "font").to_string() } else { name };
                c.text_in(&name, &name, r.x + 13.0, r.cy(), r.w - 44.0, 13.5, 400, theme::text());
                self.chevron(c, r, open);
                self.add(r, ctl);
            }
            Kind::Pick => {
                let ctl = Ctl::Pick(key);
                c.card(r, round::ROW, self.hot(ctl), 0.0);
                let id = model::pick_value(cfg, key);
                c.text(GESTURES.iter().find(|g| g.0 == id).map(|g| g.1).unwrap_or("Nothing"), r.x + 14.0, r.y, r.w - 40.0, r.h, &chip_text());
                self.chevron(c, r, false);
                self.add(r, ctl);
            }
            Kind::Button(label) => self.button(c, r, label, Ctl::Button(key), false),
            Kind::Place => {
                let z = cfg.zone_of(key);
                let hosts = &model::HOSTS;
                self.segmented(c, r.x, cy, hosts, model::host_of(z).min(HOSTS.len() - 1), |j| Ctl::Host(key, j));
                let (spots, zones) = model::spots_for(z);
                if !spots.is_empty() {
                    let sel = zones.iter().position(|x| Some(*x) == z).unwrap_or(0);
                    self.segmented(c, r.x + seg_width(hosts) + 8.0, cy, spots, sel, |j| Ctl::Spot(key, j));
                }
            }
            Kind::Tray(i) => {
                let i = *i;
                let p = &self.s.tray_programs[i];
                let sel = if cfg.tray_show.contains(p) { 1 } else if cfg.tray_hide.contains(p) { 2 } else { 0 };
                self.segmented(c, r.x, cy, &TRAY_OPTS, sel, |j| Ctl::Tray(i, j));
            }
            Kind::Pin(i) => self.button(c, r, "Unpin", Ctl::Unpin(*i), false),
            Kind::Size => {
                let sel = crate::ui::config::sizes_offered(key).iter().position(|x| *x == cfg.item_size(key)).unwrap_or(0);
                self.segmented(c, r.x, cy, &model::size_names(self.cfg, key), sel, |j| Ctl::ItemSize(key, j));
            }
            Kind::Text(empty) => {
                let typed = self.s.editing.as_ref().filter(|e| e.0 == key).map(|e| e.1.clone());
                let typing = typed.is_some();
                c.field(r, self.hot(Ctl::Field(key)), typing);
                self.field_text(c, R::new(r.x + 12.0, r.y, r.w - 20.0, r.h), &typed.unwrap_or_else(|| model::field_value(cfg, key)), empty, typing, false);
                self.add(r, Ctl::Field(key));
            }
            Kind::Calendar(i) => self.button(c, r, "Remove", Ctl::Uncalendar(*i), false),
        }
    }

    /// The arrow of something that opens, at the right of `r`.
    fn chevron(&self, c: &mut Canvas, r: R, open: bool) {
        let (x, y) = (r.right() - 17.0, r.cy());
        c.with_rotation(if open { 0.0 } else { 180.0 }, x, y, |c| c.icon(icon::CHEVRON_UP, x, y, 12.0, theme::muted(), 1.8));
    }

    /// A colour's picker, under its row.
    fn picker(&mut self, c: &mut Canvas, key: &'static str, y: f32) -> f32 {
        let (h, s, v) = self.s.hsv;
        let sv = R::new(self.cx, y, 232.0, 132.0);
        let pure = hex(colour::from_hsv((h, 1.0, 1.0)), 1.0);
        c.rrect_hgrad(sv.x, sv.y, sv.w, sv.h, 2.0, &[(0.0, hex(0xffffff, 1.0)), (1.0, pure)]);
        c.rrect_vgrad(sv.x, sv.y, sv.w, sv.h, 2.0, &[(0.0, hex(0, 0.0)), (1.0, hex(0, 1.0))]);
        let hue = R::new(self.cx, sv.bottom() + 12.0, sv.w, 14.0);
        let stops: Vec<(f32, Color)> = (0..=6).map(|i| (i as f32 / 6.0, hex(colour::from_hsv((i as f32 * 60.0, 1.0, 1.0)), 1.0))).collect();
        c.rrect_hgrad(hue.x, hue.y, hue.w, hue.h, 2.0, &stops);
        // Where it is: a light ring with a dark one around it, to show on any colour.
        let mut at = |x: f32, y: f32, r: f32| {
            c.knob(x, y, r + 1.0, hex(0, 0.6), Some(1.0));
            c.knob(x, y, r, hex(0xffffff, 1.0), Some(2.0));
        };
        at(sv.x + s * sv.w, sv.y + (1.0 - v) * sv.h, 6.0);
        at(hue.x + h / 360.0 * hue.w, hue.cy(), 8.0);
        // Around them too: easier to hit at their ends.
        self.hits.push((sv, Ctl::Sv(key)));
        self.hits.push((hue, Ctl::Hue(key)));

        let x = sv.right() + 18.0;
        let w = self.cx + self.cw - x;
        let typed = self.s.editing.as_ref().filter(|e| e.0 == key).map(|e| e.1.clone());
        let typing = typed.is_some();
        let f = R::new(x, y, 120.0, 32.0);
        c.field(f, self.hot(Ctl::Field(key)), typing);
        self.field_text(c, R::new(f.x + 12.0, f.y, f.w - 20.0, f.h), &typed.unwrap_or_else(|| model::field_value(self.cfg, key)), "#", typing, true);
        self.add(f, Ctl::Field(key));
        if matches!(key, "background" | "foreground") {
            // The two together, which read well on each other.
            let mut px = x;
            let mut py = y + 46.0;
            for (j, (name, bg, fg)) in BACKDROPS.iter().enumerate() {
                let t = Text::new(12.5, hex(*fg, 1.0)).w(500).center();
                let pw = draw::measure(name, &t) + 24.0;
                if px + pw > x + w && px > x {
                    (px, py) = (x, py + 36.0);
                }
                let r = R::new(px, py, pw, 30.0);
                let on = self.cfg.background == *bg && self.cfg.foreground == *fg;
                c.rrect(r.x, r.y, r.w, r.h, round::ROW, hex(*bg, 1.0));
                if on {
                    c.rrect_line(r.x, r.y, r.w, r.h, round::ROW, theme::text(), 2.0);
                } else if self.hot(Ctl::Backdrop(j)) {
                    c.rrect(r.x, r.y, r.w, r.h, round::ROW, hex(*fg, 0.14));
                }
                c.text(name, r.x, r.y, r.w, r.h, &t);
                self.add(r, Ctl::Backdrop(j));
                px += pw + 6.0;
            }
            let hard = colour::contrast(self.cfg.background, self.cfg.foreground) < 4.5;
            let (say, col) = if hard { ("Text is hard to read on this background.", WARN) } else { ("Each sets the background and the text together.", theme::muted()) };
            c.text(say, x, py + 36.0, w, 36.0, &Text::new(12.0, col).wrap());
        } else {
            let mut px = x;
            let mut py = y + 46.0;
            for (j, p) in super::presets(key).into_iter().enumerate() {
                let ctl = Ctl::Preset(key, j);
                let col = hex(p.unwrap_or(self.cfg.accent), 1.0);
                let pw = if p.is_none() { draw::measure("The accent", &chip_text()) + 24.0 } else { 28.0 };
                if px + pw > x + w && px > x {
                    (px, py) = (x, py + 34.0);
                }
                let r = R::new(px, py, pw, 28.0);
                let on = if key == "icon_color" { self.cfg.icon_color == p } else { p == Some(model::colour_value(self.cfg, key)) };
                c.rrect(r.x, r.y, r.w, r.h, 8.0, col);
                if on {
                    let o = r.inset(-2.0);
                    c.rrect_line(o.x, o.y, o.w, o.h, 9.0, theme::text(), 1.5);
                } else if self.hot(ctl) {
                    c.rrect(r.x, r.y, r.w, r.h, 8.0, theme::text().alpha(0.2));
                }
                if p.is_none() {
                    c.text("The accent", r.x, r.y, r.w, r.h, &chip_text().center().color(theme::on_accent()));
                }
                self.add(r, ctl);
                px += pw + 5.0;
            }
        }
        y + PICKER
    }

    /// The list of fonts, under (or over) what opened it: a search, and every font in its own letters. It scrolls.
    fn fonts(&mut self, c: &mut Canvas, window: R) {
        const LINE: f32 = 34.0;
        const FIND: f32 = 44.0;
        let Some(l) = &self.s.list else { return };
        let Some(from) = self.hits.iter().find(|h| h.1 == Ctl::Fonts(l.key)).map(|h| h.0) else { return };
        let typed = self.s.editing.as_ref().map(|e| e.1.clone()).unwrap_or_default();
        let found = super::fonts_for(&self.s.fonts, &typed);
        let w = 300.0f32.min(window.w - 24.0);
        let (below, above) = (window.bottom() - 10.0 - from.bottom() - 4.0, from.y - 4.0 - window.y - 10.0);
        // As tall as the whole list would be, whatever is typed, so it does not jump; on the side with more room.
        let full = FIND + (self.s.fonts.len() + 1) as f32 * LINE + 14.0;
        let h = full.min(370.0).min(below.max(above));
        let y = if below >= h || below >= above { from.bottom() + 4.0 } else { from.y - 4.0 - h };
        let r = R::new((from.right() - w).max(window.x + 12.0), y, w, h);
        // A panel of its own, never glass: the page is right behind it.
        c.shadow(r.x, r.y, r.w, r.h, round::SMALL, 1.0);
        c.rrect(r.x, r.y, r.w, r.h, round::SMALL, theme::solid());
        c.rim(r.x, r.y, r.w, r.h, round::SMALL);
        c.card(R::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, 32.0), round::ROW, false, 0.0);
        c.icon(icon::SEARCH, r.x + 25.0, r.y + 24.0, 14.0, theme::muted(), 1.7);
        self.field_text(c, R::new(r.x + 40.0, r.y + 8.0, r.w - 58.0, 32.0), &typed, "Search fonts", true, false);

        // Its ends fade, clear of the round corners.
        let view = R::new(r.x + 8.0, r.y + FIND, r.w - 16.0, r.h - FIND - 6.0);
        let total = found.len() as f32 * LINE + 8.0;
        let mut y = l.scroll;
        if l.follow {
            // The line the keys are on, with one more in sight beyond it.
            let top = l.sel as f32 * LINE;
            y = y.max(top + LINE * 2.0 + 8.0 - view.h).min(top - LINE);
        }
        let y = y.clamp(0.0, (total - view.h).max(0.0));
        self.list = Some(y);
        let mut over: Vec<(R, Ctl)> = Vec::new();
        if found.is_empty() {
            c.text("No installed font has that in its name.", view.x + 10.0, view.y + 8.0, view.w - 20.0, 40.0, &Text::new(12.5, theme::muted()).wrap());
        }
        let now = model::field_value(self.cfg, l.key);
        let first = (y / LINE) as usize;
        c.scrolled(view, y, total - view.h - y, |c| {
            for (n, f) in found.iter().enumerate().skip(first).take((view.h / LINE) as usize + 2) {
                let o = R::new(view.x, view.y + 4.0 + n as f32 * LINE - y, view.w - 6.0, LINE);
                if n == l.sel {
                    c.rrect(o.x, o.y, o.w, o.h, round::ROW, theme::fill_hover());
                }
                let name = f.map(|i| self.s.fonts[i].as_str()).unwrap_or(draw::own_font(l.key != "font"));
                let on = if f.is_some() { now.eq_ignore_ascii_case(name) } else { now.is_empty() };
                c.text_in(name, name, o.x + 10.0, o.cy(), o.w - 44.0, 14.5, 400, theme::text());
                if on {
                    c.icon(icon::CHECK, o.right() - 16.0, o.cy(), 14.0, theme::text(), 2.0);
                } else if f.is_none() {
                    c.text("Hull's own", o.x, o.y, o.w - 10.0, o.h, &Text::new(11.5, theme::muted()).right());
                }
                if o.cy() > view.y && o.cy() < view.bottom() {
                    over.push((o, Ctl::FontPick(n)));
                }
            }
        });
        if total > view.h {
            let th = (view.h * view.h / total).max(28.0);
            let ty = view.y + 2.0 + (view.h - 4.0 - th) * (y / (total - view.h)).clamp(0.0, 1.0);
            c.rrect(r.right() - 8.0, ty, 3.0, th, 1.5, theme::fill_hover().alpha(2.0));
        }
        over.push((r, Ctl::FontList));
        self.hits.splice(0..0, over);
    }

    /// What the "i" under the pointer says, beside it.
    fn tooltip(&self, c: &mut Canvas, window: R) {
        let Some((i, say)) = self.tip.as_ref().filter(|_| self.s.list.is_none()) else { return };
        let t = Text::new(12.5, theme::text()).wrap();
        // As wide as its longest line and as high as its lines.
        let Some(mut b) = draw::block(say, &t, 300.0, &[]) else { return };
        // Narrower as long as it takes no more lines: no word is left alone on the last one.
        while let Some(n) = draw::block(say, &t, b.w - 6.0, &[]).filter(|n| n.h <= b.h + 0.5 && n.w < b.w) {
            b = n;
        }
        let (bw, bh) = (b.w.ceil() + 24.0, b.h.ceil() + 16.0);
        let x = (i.cx() - 24.0).min(window.right() - 12.0 - bw).max(window.x + 12.0);
        let y = if i.bottom() + 4.0 + bh <= window.bottom() - 8.0 { i.bottom() + 4.0 } else { i.y - 4.0 - bh };
        c.shadow(x, y, bw, bh, round::ROW, 0.8);
        c.rrect(x, y, bw, bh, round::ROW, theme::solid_sel());
        c.block(&b, x + 12.0, y + 8.0, t.color);
    }

    /// A command and its shortcut.
    fn key(&mut self, c: &mut Canvas, i: usize, y: f32) -> f32 {
        let cmd = &COMMANDS[i];
        let cy = y + ROW / 2.0;
        let tt = name_text();
        c.text(cmd.label, self.cx, y, self.cw - 220.0, ROW, &tt);
        if model::changed(self.cfg, What::Key(i)) {
            self.mark(c, self.cx + draw::measure(cmd.label, &tt) + 6.0, cy, What::Key(i));
        }
        // Its keys end where the other rows' controls do, the light on them a little further.
        let r = R::new(self.cx + self.cw - 202.0, cy - 15.0, 210.0, 30.0);
        let ctl = Ctl::Key(i);
        let listening = self.s.recording == Some(cmd.id);
        let hot = self.hot(ctl);
        let note = self.s.key_note.as_ref().filter(|n| n.0 == cmd.id).map(|n| n.1.as_str());
        if listening {
            c.rrect(r.x, r.y, r.w, r.h, round::ROW, theme::tint());
            c.rrect_line(r.x, r.y, r.w, r.h, round::ROW, theme::accent(), 1.5);
            c.text(note.unwrap_or("Press the keys…"), r.x + 10.0, r.y, r.w - 20.0, r.h, &Text::new(12.0, theme::text()).w(500).right());
        } else {
            if hot {
                c.rrect(r.x, r.y, r.w, r.h, round::ROW, theme::fill());
            }
            let keys = commands::keys_of(self.cfg, cmd);
            if keys.is_empty() {
                let (say, col) = if hot { ("Add a shortcut", theme::text()) } else { ("None", theme::faint()) };
                c.text(note.unwrap_or(say), r.x, r.y, r.w - 8.0, r.h, &Text::new(12.0, col).right());
            }
            let mut x = r.right() - 8.0;
            for (n, k) in keys.iter().rev().enumerate() {
                if n > 0 {
                    x -= 10.0;
                }
                for part in commands::chord_parts(*k).iter().rev() {
                    x -= (draw::measure(part, &Text::new(11.0, theme::muted()).mono()) + 10.0).max(20.0);
                    c.kbd(part, x, cy);
                    x -= 3.0;
                }
            }
        }
        self.add(r, ctl);
        y + ROW
    }

    /// The control centre's pages as they look, to click and to drag about, then the controls that are hidden.
    fn controls(&mut self, c: &mut Canvas, y: f32) -> f32 {
        const GAP: f32 = 8.0;
        let Some(mut v) = self.centre.take() else { return y };
        let drag = self.s.drag.as_ref().filter(|d| d.on && d.control).map(|d| (d.item, d.at));
        v.dragging = drag.map(|d| d.0.to_string());
        let n = quick_view::pages(&v.controls);
        // Two pages beside each other when they are still easy to read then, as wide as the rest of the page if that is close.
        let all = self.wide(y, 0.0);
        let small = ((all.w - GAP) / 2.0 - board::PAD * 2.0) / quick_view::INNER;
        let (across, k) = if n > 1 && small > 0.78 { (2, small.min(1.12)) } else { (1, 1.0) };
        let w = quick_view::INNER * k + board::PAD * 2.0;
        let mut y = y + 4.0;
        let mut boards = Vec::new();
        for first in (0..n).step_by(across) {
            let pages: Vec<_> = (first..(first + across).min(n)).map(|p| (p, quick_view::layout(&v.controls, p, 0.0, 0.0, quick_view::INNER, |id| quick_view::lines(&v, id).or(Some(quick_view::MOST))))).collect();
            if n > 1 {
                for (i, (p, _)) in pages.iter().enumerate() {
                    c.text(&format!("Page {}", p + 1), self.cx + i as f32 * (w + GAP), y, w - PAD, 24.0, &head_text());
                }
                y += 28.0;
            }
            let h = pages.iter().map(|p| p.1.1).fold(56.0, f32::max) * k + board::PAD * 2.0;
            for (i, (p, (placed, _))) in pages.into_iter().enumerate() {
                let end = quick_view::page_range(&v.controls, p).1;
                boards.push(Board { frame: R::new(all.x + i as f32 * (w + GAP), y, w, h), on: On::Page { placed, k, end } });
            }
            y += h + if n > 1 && first + across < n { 14.0 } else { GAP };
        }
        boards.push(Board { frame: R::new(all.x, y, w * across as f32 + GAP * (across - 1) as f32, 38.0), on: On::New });
        y += 38.0 + 18.0;
        // The hidden ones are listed below, and any of that is where one is dropped to hide it.
        let title = y;
        c.text("Hidden", self.cx, y, self.cw, 24.0, &head_text());
        let off: Vec<_> = CONTROLS.iter().enumerate().filter(|(_, k)| !v.controls.iter().any(|e| config::entry_id(e) == k.id)).map(|(i, k)| (k.label.to_string(), icon::PLUS, Ctl::Control(i))).collect();
        y = if off.is_empty() {
            c.text("Nothing. A control dragged here is hidden.", self.cx, y + 26.0, self.cw, 22.0, &Text::new(12.5, theme::muted()));
            y + 50.0
        } else {
            c.text("Click one to show it, or drag it to its place", self.cx + 54.0, y, self.cw - 54.0, 24.0, &Text::new(12.0, theme::muted()));
            self.chips(c, &off, y + 28.0, None, true)
        };
        boards.push(Board { frame: R::new(all.x - 4.0, title - 4.0, all.w + 8.0, y - title + 8.0), on: On::Hidden });

        let to = drag.and_then(|d| board::drop_at(&boards, d.1.0, d.1.1));
        for b in &boards {
            let f = b.frame;
            match &b.on {
                On::Page { placed, k, .. } => {
                    c.card(f, round::PANEL, false, 0.0);
                    let which = |at: usize| placed.iter().find(|p| p.at == at).and_then(|p| CONTROLS.iter().position(|x| x.id == p.id));
                    v.hover = placed.iter().map(|p| p.at).find(|at| which(*at).is_some_and(|i| self.hot(Ctl::Control(i)))).map(Act::Remove);
                    let (ox, oy) = (f.x + board::PAD, f.y + board::PAD);
                    let mut own = Vec::new();
                    c.with_transform(*k, 0.0, 0.0, ox, oy, |c| {
                        if let Some(p) = placed.iter().find(|p| which(p.at).is_some_and(|i| self.hot(Ctl::Slot(i)))) {
                            c.rrect(p.r.x - 4.0, p.r.y - 4.0, p.r.w + 8.0, p.r.h + 8.0, round::CARD + 4.0, theme::fill_hover());
                        }
                        quick_view::controls(c, &v, placed, &mut own);
                        if let Some(Drop::At(i)) = to.filter(|_| drag.is_some_and(|d| f.contains(d.1.0, d.1.1))) {
                            quick_view::landing(c, placed, i, 0.0, 0.0);
                        }
                    });
                    for (r, act) in own {
                        let r = R::new(ox + r.x * k, oy + r.y * k, r.w * k, r.h * k);
                        match act {
                            Act::Remove(at) => self.hits.extend(which(at).map(|i| (r, Ctl::Control(i)))),
                            Act::Slot(at) => {
                                if let Some(i) = which(at) {
                                    self.add(r, Ctl::Slot(i));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                On::New => {
                    let on = to == Some(Drop::New);
                    c.card(f, round::CARD, false, if on { 1.0 } else { 0.0 });
                    if on {
                        c.rrect_line(f.x, f.y, f.w, f.h, round::CARD, theme::accent(), 1.0);
                    }
                    c.text(if on { "Let go for a new page" } else { "Drag a control here for a new page" }, f.x, f.y, f.w, f.h, &Text::new(12.0, if on { theme::text() } else { theme::muted() }).center());
                }
                On::Hidden => {
                    let shown = drag.is_some_and(|d| v.controls.iter().any(|e| config::entry_id(e) == d.0));
                    if to == Some(Drop::Hide) && shown {
                        c.rrect(f.x, f.y, f.w, f.h, round::CARD, theme::accent().alpha(0.1));
                        c.rrect_line(f.x, f.y, f.w, f.h, round::CARD, theme::accent(), 1.0);
                    }
                }
            }
        }
        self.boards = boards;
        y + 8.0
    }

    // ------------------------------------------------------------------------------------------ the picture of the screen

    /// What can be added to the one that is chosen.
    fn adder(&mut self, c: &mut Canvas, y: f32) -> f32 {
        let to = if self.s.dock { "Add to the dock" } else { "Add to the top bar" };
        let of = |ids: &[&'static str]| -> Vec<_> { ids.iter().copied().filter(|id| self.cfg.zone_of(id).is_none()).map(|id| (model::item_label(id).to_string(), topbar::icon_of(id), Ctl::Add(id))).collect() };
        let groups: Vec<_> = ADDS.iter().map(|(name, ids)| (*name, of(ids))).filter(|g| !g.1.is_empty()).collect();
        let mut y = y + 12.0;
        if groups.is_empty() {
            c.text("Everything is on the dock or the top bar.", self.cx, y, self.cw, 24.0, &Text::new(12.5, theme::muted()));
            return y + 26.0;
        }
        c.text(to, self.cx, y, self.cw, 24.0, &head_text());
        y += 28.0;
        if !self.s.more {
            // A few of each, the rest behind "more".
            let off: Vec<_> = groups.into_iter().flat_map(|g| g.1).collect();
            return self.chips(c, &off, y, Some(2), false);
        }
        let last = groups.len() - 1;
        for (i, (name, off)) in groups.iter().enumerate() {
            c.text(name, self.cx, y, self.cw, 20.0, &Text::new(12.0, theme::muted()));
            y = self.chips(c, off, y + 23.0, (i < last).then_some(usize::MAX), false) + 10.0;
        }
        y
    }

    fn screen(&mut self, c: &mut Canvas, y: f32) -> f32 {
        let side = self.cfg.dock_edge.vertical() || self.cfg.bar_edge.vertical();
        // Taller when one of them stands at a side.
        let h = if side { 300.0 } else { (self.cw * 0.34).clamp(184.0, 250.0) };
        let frame = self.wide(y, h);
        let p = picture::picture(self.cfg, frame);
        c.card(frame, round::CARD, false, 0.0);
        for (s, dock) in [(&p.bar, false), (&p.dock, true)] {
            if touches(s) {
                // It ends with the screen's corners.
                c.with_clip(frame.x, frame.y, frame.w, frame.h, round::CARD, 1.0, |c| self.strip(c, s, dock));
            } else {
                self.strip(c, s, dock);
            }
        }
        // In the middle: what is under the pointer, or what to do.
        let drag = self.s.drag.as_ref().filter(|d| d.on);
        let say = match (drag, self.s.hover) {
            (Some(d), _) => match p.drop_at(d.at.0, d.at.1) {
                Some(_) => model::item_label(d.item).to_string(),
                None if d.added => "Let go on the dock or the top bar".into(),
                None if frame.contains(d.at.0, d.at.1) => format!("Let go to take {} away", model::item_label(d.item)),
                None => "Let go to leave it where it was".into(),
            },
            (_, Some(Ctl::Item(id))) => model::item_label(id).into(),
            (_, Some(Ctl::Start)) => "Start button".into(),
            (_, Some(Ctl::Apps)) => "Your apps".into(),
            (_, Some(Ctl::Strip(true))) => "Dock".into(),
            (_, Some(Ctl::Strip(false))) => "Top bar".into(),
            _ => "Click an item to change it, or drag it somewhere else".into(),
        };
        c.text(&say, frame.x + 60.0, frame.cy() - 20.0, frame.w - 120.0, 40.0, &Text::new(13.0, theme::muted()).center());
        // Where it would land.
        if let Some(g) = drag.and_then(|d| p.drop_at(d.at.0, d.at.1)) {
            let upright = !(if g.zone > 2 { &p.dock } else { &p.bar }).edge.vertical();
            let r = if upright { R::new(g.x - 1.5, g.y - 15.0, 3.0, 30.0) } else { R::new(g.x - 15.0, g.y - 1.5, 30.0, 3.0) };
            c.rrect(r.x, r.y, r.w, r.h, 1.5, theme::accent().lerp(theme::text(), 0.2));
        }
        self.pic = Some(p);
        frame.bottom() + 4.0
    }

    fn strip(&mut self, c: &mut Canvas, s: &Strip, dock: bool) {
        let chosen = self.s.dock == dock;
        let hot = self.hot(Ctl::Strip(dock));
        let o = s.r.inset(-3.0);
        if s.tiles.is_empty() {
            c.rrect(s.r.x, s.r.y, s.r.w, s.r.h, 10.0, theme::fill());
            if !s.edge.vertical() {
                let t = if dock { "The dock is empty, so it is hidden" } else { "The top bar is empty, so it is hidden" };
                c.text(t, s.r.x, s.r.y, s.r.w, s.r.h, &Text::new(12.0, theme::muted()).center());
            }
        }
        let touches = touches(s);
        // A line around the one that is chosen; what touches the screen's edge has it along its own.
        let lit = chosen && touches && !s.pills.is_empty();
        if chosen && !lit {
            c.rrect_line(o.x, o.y, o.w, o.h, 13.0, theme::accent(), 1.5);
        }
        // One from edge to edge has the corners of the screen it is on.
        let k = if s.form == BarForm::Bar { round::CARD } else { 10.0 };
        for p in &s.pills {
            // Flat where it meets the screen's edge; a whole bar has the screen's own corners there.
            let mut b = *p;
            if touches {
                c.push_clip(*p);
                let far = 20.0;
                match s.edge {
                    Edge::Top => (b.y, b.h) = (if s.form == BarForm::Bar { b.y } else { b.y - far }, b.h + far),
                    Edge::Bottom => (b.y, b.h) = (if s.form == BarForm::Bar { b.y - far } else { b.y }, b.h + far),
                    Edge::Left => (b.x, b.w) = (if s.form == BarForm::Bar { b.x } else { b.x - far }, b.w + far),
                    Edge::Right => (b.x, b.w) = (if s.form == BarForm::Bar { b.x - far } else { b.x }, b.w + far),
                }
            }
            c.rrect(b.x, b.y, b.w, b.h, k, if hot { theme::solid_sel() } else { theme::solid() });
            if lit {
                c.rrect_line(b.x, b.y, b.w, b.h, k, theme::accent(), 1.5);
            }
            if lit && s.form == BarForm::Bar {
                // Its inner side, straight across.
                let (col, t) = (theme::accent(), 1.5);
                let l = match s.edge {
                    Edge::Top => R::new(p.x, p.bottom() - t, p.w, t),
                    Edge::Bottom => R::new(p.x, p.y, p.w, t),
                    Edge::Left => R::new(p.right() - t, p.y, t, p.h),
                    Edge::Right => R::new(p.x, p.y, t, p.h),
                };
                c.rrect(l.x, l.y, l.w, l.h, 0.0, col);
            }
            if touches {
                c.pop_clip();
            }
        }
        for t in &s.tiles {
            let r = t.r;
            match t.part {
                Part::Item(z, i) => {
                    let Some(id) = BAR_ITEMS.iter().find(|b| b.0 == self.cfg.zone(z)[i]).map(|b| b.0) else { continue };
                    let on = self.s.selected == Some(id);
                    let away = self.s.drag.as_ref().is_some_and(|d| d.on && d.item == id);
                    let back = if on { theme::accent() } else if self.hot(Ctl::Item(id)) { theme::fill_hover().alpha(1.6) } else { theme::fill() };
                    let col = if on { theme::on_accent() } else { theme::text() };
                    let fade = if away { 0.3 } else { 1.0 };
                    c.rrect(r.x, r.y, r.w, r.h, round::CHIP, back.alpha(fade));
                    c.icon(topbar::icon_of(id), r.cx(), r.cy(), r.w * 0.56, col.alpha(fade), 1.6);
                    self.add(r, Ctl::Item(id));
                }
                Part::Start => {
                    if self.hot(Ctl::Start) {
                        c.rrect(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0, 8.0, theme::fill_hover().alpha(1.8));
                    }
                    match self.cfg.start_button.as_str() {
                        "hull" => c.app_mark(r),
                        "search" => c.icon(icon::SEARCH, r.cx(), r.cy(), r.w * 0.6, theme::text(), 1.8),
                        "image" => c.icon(icon::PERSON, r.cx(), r.cy(), r.w * 0.6, theme::text(), 1.8),
                        _ => c.icon(icon::WINDOWS, r.cx(), r.cy(), r.w * 0.6, theme::text(), 1.8),
                    }
                    self.add(r, Ctl::Start);
                }
                Part::Apps => {
                    if self.hot(Ctl::Apps) {
                        c.rrect(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0, 8.0, theme::fill_hover().alpha(1.8));
                    }
                    // Some apps: plain tiles, along the dock.
                    let k = s.tile;
                    for n in 0..3 {
                        let d = n as f32 * k + k * 0.5;
                        let (x, y) = if s.edge.vertical() { (r.cx(), r.y + d) } else { (r.x + d, r.cy()) };
                        let h = k * 0.36;
                        c.rrect(x - h, y - h, h * 2.0, h * 2.0, 5.0, theme::text().alpha(0.5));
                    }
                    self.add(r, Ctl::Apps);
                }
            }
        }
        self.hits.push((s.r, Ctl::Strip(dock)));
    }

    /// The item under the pointer while it is dragged.
    fn dragged(&self, c: &mut Canvas) {
        let Some(d) = self.s.drag.as_ref().filter(|d| d.on) else { return };
        let r = R::new(d.at.0 - 17.0, d.at.1 - 17.0, 34.0, 34.0);
        c.shadow(r.x, r.y, r.w, r.h, round::ROW, 0.6);
        c.rrect(r.x, r.y, r.w, r.h, round::ROW, theme::accent());
        c.icon(topbar::icon_of(d.item), r.cx(), r.cy(), 18.0, theme::on_accent(), 1.7);
    }
}
