//! The card a new user sees, once, and anybody who asks for it ("Show the welcome"): the keys to know, what is easy to miss,
//! and a page to make Hull one's own (theme, the apps pinned to Windows' taskbar, newer versions). It stays until it is
//! answered, so the keys can be tried meanwhile; one that was gets a tick.

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::draw::{self, R, Surface, Text, icon, round, theme};
use super::focus::{self, Go};
use super::settings::UPDATES;
use super::looks::{self, LOOKS};
use super::{App, Options, commands, config, gdi, with_app};
use crate::util;

const W: f32 = 500.0;
const PAD: f32 = 24.0;
const M: f32 = 28.0;
/// The logo and the page's title.
const HEAD: f32 = 60.0;
/// A thing to know, and where its words begin.
const ROW: f32 = 50.0;
const KEYS: f32 = 146.0;
/// The themes: how many beside each other, how high one is, and the room between two.
const ACROSS: usize = 5;
const LOOK: f32 = 58.0;
const GAP: f32 = 8.0;
/// The card with the taskbar's apps, and how far what is on it is from its edge.
const OFFER: f32 = 54.0;
const IN: f32 = 10.0;
/// The card that asks about updates, its choices, and the room between two cards.
const ASK: f32 = 98.0;
const CHOICE: f32 = 32.0;
const BETWEEN: f32 = 8.0;

/// The pages: what each is called, and a line about it.
const PAGES: [(&str, &str); 3] = [
    ("Welcome to Hull", "Try these keys now. This card stays."),
    ("Good to know", "Handy things that are easy to miss."),
    ("Make it yours", "All of this, and much more, is in Hull settings."),
];
const LAST: usize = PAGES.len() - 1;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Pin,
    /// One of `config::UPDATES`.
    Updates(usize),
    /// One of `looks::LOOKS`.
    Look(usize),
    Settings,
    Back,
    Next,
    /// The last page's Done, and Skip on the first.
    Done,
}

pub struct Welcome {
    pub hwnd: HWND,
    pub open: bool,
    surf: Surface,
    /// The taskbar's pins the dock does not have, and whether they were pinned from here.
    pins: Vec<String>,
    pinned: bool,
    page: usize,
    /// The commands whose keys were tried since the card came.
    tried: Vec<&'static str>,
    hits: Vec<(R, Hit)>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    key: Option<Hit>,
}

impl Welcome {
    pub fn create() -> Welcome {
        let class = gdi::register_class("HullWelcome", Some(proc_));
        let hwnd = draw::layered_popup(class, WS_EX_TOPMOST | WS_EX_TOOLWINDOW);
        Welcome { hwnd, open: false, surf: Surface::new(hwnd), pins: Vec::new(), pinned: false, page: 0, tried: Vec::new(), hits: Vec::new(), hover: None, pressed: None, key: None }
    }
}

/// There once the card was answered.
fn seen_file() -> std::path::PathBuf {
    crate::aside::data_folder().join("welcomed")
}

/// Whether this is somebody's first time: Hull took the shell over (the keys it names work), nothing was ever set, and the
/// card was never answered. Pure.
fn is_new(takes_over: bool, has_settings: bool, seen: bool) -> bool {
    takes_over && !has_settings && !seen
}

/// Hull has started: shows the card to a new user.
pub fn start(opts: &Options) {
    let trying = !opts.use_config || opts.quit_after.is_some() || super::film::on() || std::env::args().any(|a| a == "--shots");
    if trying || !is_new(opts.win_keys && opts.hide_taskbar, config::path().exists(), seen_file().exists()) {
        return;
    }
    show();
}

/// Shows the card from its first page (open already: brings it to the front).
pub fn show() {
    if let Some(h) = with_app(|a| a.welcome.open.then_some(a.welcome.hwnd)).flatten() {
        draw::show(h, true, true);
        crate::sys::tasks::activate(h);
        return;
    }
    super::spawn("hull-welcome", || {
        let pins = crate::sys::taskpins::read(&crate::sys::apps::list_apps());
        super::ui_call(move || open(pins));
    });
}

/// `pins`: what Windows' taskbar has pinned.
pub fn open(pins: Vec<String>) {
    let have = config::get().dock_pinned.clone();
    let hwnd = with_app(|a| {
        let w = &mut a.welcome;
        w.pins = super::pins::not_yet(&have, pins);
        (w.open, w.pinned, w.key, w.page) = (true, false, None, 0);
        w.tried.clear();
        render(a);
        a.welcome.hwnd
    });
    if let Some(h) = hwnd {
        draw::show(h, true, true);
        crate::sys::tasks::activate(h);
    }
}

fn close() {
    if super::shots::active() {
        return;
    }
    with_app(|a| {
        a.welcome.open = false;
        gdi::hide(a.welcome.hwnd);
        a.welcome.surf.rest();
    });
    let f = seen_file();
    let written = f.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&f, ""));
    if let Err(e) = written {
        crate::log!("welcome: could not note that it was seen: {e}");
    }
}

/// A shortcut ran this command: its row gets a tick.
pub fn tried(id: &'static str) {
    with_app(|a| {
        let w = &mut a.welcome;
        if w.open && !w.tried.contains(&id) {
            w.tried.push(id);
            gdi::invalidate(w.hwnd);
        }
    });
}

/// Hull's settings came (`on`) or went: they are a window like any other, which the card would lie over.
pub fn make_way(on: bool) {
    if let Some(h) = with_app(|a| a.welcome.open.then_some(a.welcome.hwnd)).flatten() {
        unsafe {
            let _ = SetWindowPos(h, Some(if on { HWND_NOTOPMOST } else { HWND_TOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Goes to a page. The keyboard, where it was used, is on what leads on from there.
fn turn(to: usize) {
    with_app(|a| {
        let w = &mut a.welcome;
        w.page = to.min(LAST);
        (w.hover, w.pressed, w.key) = (None, None, w.key.map(|_| onward(w.page)));
        gdi::invalidate(w.hwnd);
    });
}

/// The button that leads on from a page. Pure.
fn onward(page: usize) -> Hit {
    if page == LAST { Hit::Done } else { Hit::Next }
}

fn press(h: Hit) {
    let page = with_app(|a| a.welcome.page).unwrap_or(0);
    match h {
        Hit::Next => turn(page + 1),
        Hit::Back => turn(page.saturating_sub(1)),
        Hit::Look(i) => super::settings::apply(|c| looks::apply(c, &LOOKS[i])),
        Hit::Pin => {
            let pins = with_app(|a| if a.welcome.pinned { Vec::new() } else { a.welcome.pins.clone() }).unwrap_or_default();
            if pins.is_empty() {
                return;
            }
            config::update(|c| {
                for p in pins {
                    if !c.dock_pinned.iter().any(|h| h.eq_ignore_ascii_case(&p)) {
                        c.dock_pinned.push(p);
                    }
                }
            });
            super::apply_layout_change();
            with_app(|a| {
                a.welcome.pinned = true;
                gdi::invalidate(a.welcome.hwnd);
            });
        }
        Hit::Updates(i) => {
            config::update(|c| c.updates = config::UPDATES[i].into());
            super::settings::refresh();
            with_app(|a| gdi::invalidate(a.welcome.hwnd));
        }
        Hit::Settings => {
            close();
            super::settings::open();
        }
        Hit::Done => close(),
    }
}

/// What each choice about updates means. Pure.
fn meaning(i: usize) -> &'static str {
    ["Hull goes online only when you press Check in its settings.", "Asks GitHub once a day, and shows you a new version.", "Asks GitHub once a day, and updates when you are not here."][i.min(2)]
}

/// A thing to know: what to press or do, what that is, and what it is for.
struct Tip {
    /// The command that is run ("": none is).
    id: &'static str,
    keys: Vec<String>,
    title: &'static str,
    text: &'static str,
}

/// What a page tells, with the keys as they are set. What has none, or is off, is left out. Pure.
fn tips(c: &config::Config, page: usize) -> Vec<Tip> {
    let all = commands::bindings(c);
    let of = |id: &str| all.iter().find(|b| b.1 == id).map(|b| commands::chord_parts(b.0)).unwrap_or_default();
    let tip = |id, title, text| Tip { id, keys: of(id), title, text };
    let does = |keys: &[&str], title, text| Tip { id: "", keys: keys.iter().map(|k| k.to_string()).collect(), title, text };
    let mut v = match page {
        0 => vec![
            tip("search", "Search", "Apps, files, windows and sums"),
            tip("control", "Control centre", "Wi-Fi, sound, brightness and more"),
            tip("notifications", "Notifications", "What your apps told you"),
            tip("overview", "Task View", "All your windows and desktops"),
            tip("settings", "Hull settings", "Change how all of it looks and works"),
            tip("power-menu", "Power menu", "Quit Hull is here: Windows' taskbar comes back"),
        ],
        1 => {
            let mut v = vec![
                tip("clipboard", "Clipboard history", "The texts and pictures you copied"),
                tip("color-picker", "Colour picker", "Copies any colour on the screen"),
                Tip { id: "window-to-desktop-1", keys: digits(&of("window-to-desktop-1"), &of("window-to-desktop-9")), title: "Window to a desktop", text: "Takes the window in front there, and you with it" },
            ];
            // Search opens by a key of its own: the question mark is typed there.
            let mut help = of("search");
            if !help.is_empty() {
                help.push("?".into());
            }
            v.push(Tip { id: "", keys: help, title: "What search can do", text: "Type ? in it for sums, files, themes and more" });
            if c.dock_shelf != "off" {
                v.push(does(&["Drag a file"], "Shelf", "Drop files on the dock, and they wait there"));
            }
            v.push(does(&["Right-click"], "More choices", "On an app, the dock, or an item of the bar"));
            v
        }
        _ => vec![],
    };
    v.retain(|t| !t.keys.is_empty());
    v
}

/// The keys of nine commands in one: `one` with "1 \u{2013} 9" for its 1, when `nine` is the same with a 9 (else nothing). Pure.
fn digits(one: &[String], nine: &[String]) -> Vec<String> {
    match (one.split_last(), nine.split_last()) {
        (Some((a, held)), Some((b, held9))) if a == "1" && b == "9" && held == held9 => held.iter().cloned().chain(["1 \u{2013} 9".to_string()]).collect(),
        _ => vec![],
    }
}

/// How high the cards of the last page are together: the themes, the taskbar's apps and the updates. Pure.
fn cards(offer: bool, updates: bool) -> f32 {
    let looks = LOOKS.len().div_ceil(ACROSS) as f32 * (LOOK + GAP) + GAP;
    looks + if offer { BETWEEN + OFFER } else { 0.0 } + if updates { BETWEEN + ASK } else { 0.0 }
}

fn render(a: &mut App) {
    let w = &mut a.welcome;
    if !w.open {
        return;
    }
    let cfg = config::get();
    // Off until somebody chooses otherwise: nothing goes online unasked.
    let updates = super::update::can().then(|| config::UPDATES.iter().position(|u| *u == cfg.updates).unwrap_or(0));
    let offer = !w.pins.is_empty();
    let page = w.page;
    let rows = tips(&cfg, page);
    // As high as the highest page, so that the buttons stay under the pointer.
    let body = (0..LAST).map(|p| tips(&cfg, p).len() as f32 * ROW).fold(cards(offer, updates.is_some()), f32::max);
    let h = PAD + HEAD + body + 18.0 + 34.0 + PAD;
    let (hover, pressed, key, pinned, n, tried) = (w.hover, w.pressed, w.key, w.pinned, w.pins.len(), &w.tried);
    let mut hits = Vec::new();
    w.surf.draw(W + M * 2.0, h + M * 2.0, |c| {
        c.panel(M, M, W, h, draw::round::PANEL);
        let (x, r) = (M + PAD, M + W - PAD);
        c.keel(R::new(x, M + PAD, 40.0, 40.0), theme::icon());
        c.text(PAGES[page].0, x + 54.0, M + PAD, W - 120.0, 24.0, &Text::new(17.0, theme::text()).w(600));
        c.text(PAGES[page].1, x + 54.0, M + PAD + 22.0, W - 120.0, 18.0, &Text::new(12.5, theme::muted()));
        let mut y = M + PAD + HEAD;
        for t in &rows {
            paint_tip(c, R::new(x, y, r - x, ROW), t, tried.contains(&t.id));
            y += ROW;
        }
        let button = |c: &mut draw::Canvas, b: R, label: &str, hit: Hit, strong: bool| {
            let k = if pressed == Some(hit) { 0.97 } else { 1.0 };
            c.with_transform(k, b.cx(), b.cy(), 0.0, 0.0, |c| {
                let on = hover == Some(hit);
                if strong {
                    c.rrect(b.x, b.y, b.w, b.h, round::ROW, theme::accent().alpha(if on { 0.88 } else { 1.0 }));
                } else {
                    c.card(b, round::ROW, on, 0.0);
                }
                c.text(label, b.x, b.y, b.w, b.h, &Text::new(12.5, if strong { theme::on_accent() } else { theme::text() }).w(500).center());
            });
            if key == Some(hit) {
                super::quick_view::focus_ring(c, b);
            }
        };
        if page == LAST {
            y = paint_looks(c, R::new(x, y, r - x, 0.0), &cfg, (hover, pressed, key), &mut hits);
        }
        if page == LAST && offer {
            y += BETWEEN;
            c.card(R::new(x, y, r - x, OFFER), round::CARD, false, 0.0);
            let what = if n == 1 { "The app pinned to Windows' taskbar".to_string() } else { format!("The {n} apps pinned to Windows' taskbar") };
            c.text(&what, x + 14.0, y + IN, r - x - 24.0 - IN - 110.0, 34.0, &Text::new(13.0, theme::text()));
            let b = R::new(r - IN - 110.0, y + IN, 110.0, 34.0);
            if pinned {
                c.icon(icon::CHECK, b.x + 22.0, b.cy(), 14.0, theme::accent(), 2.0);
                c.text("On the dock", b.x + 34.0, b.y, b.w - 34.0, b.h, &Text::new(12.5, theme::muted()));
            } else {
                button(c, b, "Add to dock", Hit::Pin, false);
                hits.push((b, Hit::Pin));
            }
            y += OFFER;
        }
        if let Some(on) = updates.filter(|_| page == LAST) {
            paint_updates(c, R::new(x, y + BETWEEN, r - x, ASK), on, (hover, key), &mut hits);
        }
        let y = M + h - PAD - 34.0;
        // Which page of how many.
        for i in 0..PAGES.len() {
            c.circle(x + 4.0 + i as f32 * 14.0, y + 17.0, 3.0, if i == page { theme::accent() } else { theme::text().alpha(0.22) });
        }
        let mut right = r;
        let foot: &[(&str, f32, Hit, bool)] = match page {
            0 => &[("Next", 90.0, Hit::Next, true), ("Skip", 76.0, Hit::Done, false)],
            LAST => &[("Done", 90.0, Hit::Done, true), ("Hull settings", 112.0, Hit::Settings, false), ("Back", 76.0, Hit::Back, false)],
            _ => &[("Next", 90.0, Hit::Next, true), ("Back", 76.0, Hit::Back, false)],
        };
        for (label, wide, hit, strong) in foot {
            let b = R::new(right - wide, y, *wide, 34.0);
            button(c, b, label, *hit, *strong);
            hits.push((b, *hit));
            right = b.x - 8.0;
        }
    });
    w.hits = hits;
    let s = gdi::work_area();
    let (pw, ph) = (w.surf.px(W + M * 2.0), w.surf.px(h + M * 2.0));
    w.surf.present((s.left + s.right - pw) / 2, (s.top + s.bottom - ph) / 2, 1.0);
}

/// Its keys, what it is, and a tick once it was tried.
fn paint_tip(c: &mut draw::Canvas, r: R, t: &Tip, tried: bool) {
    let mut kx = r.x;
    let f = Text::new(11.0, theme::text()).mono();
    for k in &t.keys {
        let kw = draw::measure(k, &f).ceil() + 14.0;
        c.rrect(kx, r.cy() - 12.0, kw, 24.0, round::CHIP, theme::fill_hover());
        c.text(k, kx, r.cy() - 12.0, kw, 24.0, &f.center());
        kx += kw + 4.0;
    }
    // Keys of one's own can be longer than those Hull comes with.
    let tx = (r.x + KEYS).max(kx + 10.0);
    let tw = r.right() - 28.0 - tx;
    c.text(t.title, tx, r.cy() - 18.0, tw, 18.0, &Text::new(13.0, theme::text()).w(600));
    c.text(t.text, tx, r.cy(), tw, 18.0, &Text::new(12.0, theme::muted()));
    if tried {
        c.icon(icon::CHECK, r.right() - 10.0, r.cy(), 16.0, theme::accent(), 2.2);
    }
}

/// Every theme in its own colours, letters and corners, with a little dock. `r`: where the card begins and how wide it is;
/// `on`: what the pointer is on, what is pressed and where the keyboard is. Returns where the card ends.
fn paint_looks(c: &mut draw::Canvas, r: R, cfg: &config::Config, on: (Option<Hit>, Option<Hit>, Option<Hit>), hits: &mut Vec<(R, Hit)>) -> f32 {
    let now = looks::current(cfg).map(|l| l.id);
    let h = cards(false, false);
    c.card(R::new(r.x, r.y, r.w, h), round::CARD, false, 0.0);
    let wide = (r.w - GAP * (ACROSS + 1) as f32) / ACROSS as f32;
    for (i, l) in LOOKS.iter().enumerate() {
        let hit = Hit::Look(i);
        let b = R::new(r.x + GAP + (i % ACROSS) as f32 * (wide + GAP), r.y + GAP + (i / ACROSS) as f32 * (LOOK + GAP), wide, LOOK);
        let (bg, fg, ac) = looks::colours(l);
        let (bg, fg, ac) = (draw::hex(bg, 1.0), draw::hex(fg, 1.0), draw::hex(ac, 1.0));
        c.with_transform(if on.1 == Some(hit) { 0.98 } else { 1.0 }, b.cx(), b.cy(), 0.0, 0.0, |c| c.with_shape(draw::Shape::of(l.corners), |c| {
            c.rrect(b.x, b.y, b.w, b.h, round::ROW, bg);
            // Something of its accent behind what is see-through.
            if l.glass > 0 {
                c.rrect_hgrad(b.x, b.y, b.w, b.h, round::ROW, &[(0.0, bg), (1.0, bg.lerp(ac, l.glass as f32 / 100.0))]);
            }
            if now == Some(l.id) {
                c.rrect_line(b.x, b.y, b.w, b.h, round::ROW, theme::accent(), 2.0);
                c.icon(icon::CHECK, b.right() - 14.0, b.bottom() - 17.0, 12.0, fg, 2.2);
            } else if on.0 == Some(hit) {
                c.rrect(b.x, b.y, b.w, b.h, round::ROW, fg.alpha(0.07));
            }
            let font = if l.font.is_empty() { "Segoe UI Variable Text" } else { l.font };
            c.text_in(font, l.name, b.x + 9.0, b.y + 17.0, b.w - 12.0, 12.0, 600, fg);
            let d = R::new(b.x + 9.0, b.bottom() - 26.0, 48.0, 18.0);
            c.rrect(d.x, d.y, d.w, d.h, round::CHIP, fg.alpha(0.12));
            for (j, col) in [ac, fg.alpha(0.55), fg.alpha(0.3)].into_iter().enumerate() {
                c.rrect(d.x + 4.0 + j as f32 * 14.5, d.y + 3.5, 11.0, 11.0, 3.5, col);
            }
        }));
        if on.2 == Some(hit) {
            super::quick_view::focus_ring(c, b);
        }
        hits.push((b, hit));
    }
    r.y + h
}

/// What Hull should do about newer versions. `on`: the choice that is on; `at`: what the pointer and the keyboard are on.
fn paint_updates(c: &mut draw::Canvas, r: R, on: usize, at: (Option<Hit>, Option<Hit>), hits: &mut Vec<(R, Hit)>) {
    c.card(r, round::CARD, false, 0.0);
    c.text("Automatic updates", r.x + 14.0, r.y + 9.0, r.w - 28.0, 18.0, &Text::new(13.0, theme::text()).w(600));
    c.text(meaning(on), r.x + 14.0, r.y + 28.0, r.w - 28.0, 18.0, &Text::new(12.0, theme::muted()));
    let all = R::new(r.x + IN, r.bottom() - IN - CHOICE, r.w - IN * 2.0, CHOICE);
    c.card(all, round::ROW, false, 0.0);
    // Each as wide as its words, and an equal part of what is left.
    let words = |i: usize, lit: bool| Text::new(12.0, if lit { theme::text() } else { theme::muted() }).w(if on == i { 600 } else { 500 }).center();
    let wide: Vec<f32> = UPDATES.iter().map(|u| draw::measure(u, &Text::new(12.0, theme::text()).w(600))).collect();
    let rest = (all.w - 6.0 - wide.iter().sum::<f32>()) / UPDATES.len() as f32;
    let mut bx = all.x + 3.0;
    let mut ring = None;
    for (i, label) in UPDATES.iter().enumerate() {
        let (b, hit) = (R::new(bx, all.y + 3.0, wide[i] + rest, all.h - 6.0), Hit::Updates(i));
        let hot = at.0 == Some(hit);
        if on == i || hot {
            c.rrect(b.x, b.y, b.w, b.h, round::CHIP, if on == i { theme::fill_sel().alpha(1.5) } else { theme::fill() });
        }
        c.text(label, b.x, b.y, b.w, b.h, &words(i, on == i || hot));
        if at.1 == Some(hit) {
            ring = Some(b);
        }
        hits.push((b, hit));
        bx += b.w;
    }
    // Over the choices beside it.
    if let Some(b) = ring {
        super::quick_view::focus_ring(c, b);
    }
}

/// Screenshot mode: a page, which commands were tried, whether the apps were put on the dock, and what the keyboard is on
/// ("": nothing, "look": the second theme, "tell": "Tell me").
pub fn shot(page: usize, tried: &[&'static str], pinned: bool, key: &str) {
    let key = match key {
        "look" => Some(Hit::Look(1)),
        "tell" => Some(Hit::Updates(1)),
        _ => None,
    };
    with_app(|a| {
        let w = &mut a.welcome;
        (w.page, w.pinned, w.key, w.tried) = (page, pinned, key, tried.to_vec());
        gdi::invalidate(w.hwnd);
    });
}

fn hit_at(x: i32, y: i32) -> Option<Hit> {
    with_app(|a| {
        let (dx, dy) = a.welcome.surf.dip(x, y);
        a.welcome.hits.iter().find(|(r, _)| r.contains(dx, dy)).map(|h| h.1)
    })
    .flatten()
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let set = |f: &dyn Fn(&mut Welcome)| {
        with_app(|a| f(&mut a.welcome));
        gdi::invalidate(hwnd);
        LRESULT(0)
    };
    let (x, y) = util::lparam_point(lparam);
    match msg {
        super::WM_HULL_REDRAW => {
            gdi::redraw_taken(hwnd);
            with_app(render);
            LRESULT(0)
        }
        WM_NCHITTEST => draw::panel_hit(hwnd, lparam, M),
        WM_MOUSEMOVE => {
            let h = hit_at(x, y);
            super::tips::track_leave(hwnd);
            if with_app(|a| a.welcome.hover != h).unwrap_or(false) { set(&|w| w.hover = h) } else { LRESULT(0) }
        }
        // The pointer left.
        0x02A3 => set(&|w| (w.hover, w.pressed) = (None, None)),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let h = hit_at(x, y);
            set(&|w| (w.pressed, w.key) = (h, None))
        }
        WM_LBUTTONUP => {
            let was = with_app(|a| a.welcome.pressed.take()).flatten();
            gdi::invalidate(hwnd);
            if let Some(h) = was.filter(|h| hit_at(x, y) == Some(*h)) {
                press(h);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let key = with_app(|a| a.welcome.key).flatten();
            match wparam.0 as u32 {
                0x1B => close(),
                0x0D | 0x20 => press(key.unwrap_or_else(|| onward(with_app(|a| a.welcome.page).unwrap_or(0)))),
                k => {
                    if let Some(to) = Go::of(k, unsafe { GetKeyState(0x10) } < 0) {
                        return set(&|w| w.key = focus::step(&w.hits, w.key, to).or(w.key));
                    }
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            super::request_quit();
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_new_user_is_welcomed() {
        assert!(is_new(true, false, false));
        assert!(!is_new(true, true, false), "somebody who has set something knows Hull");
        assert!(!is_new(true, false, true), "once");
        assert!(!is_new(false, false, false), "its keys would be Windows'");
    }

    fn named(c: &config::Config, page: usize) -> Vec<String> {
        tips(c, page).iter().map(|t| t.keys.join("+")).collect()
    }

    #[test]
    fn it_names_the_keys_as_they_are_set() {
        let mut c = config::Config::default();
        assert_eq!(named(&c, 0), ["Win", "Win+A", "Win+N", "Win+Tab", "Win+Ctrl+I", "Win+X"]);
        c.keys = vec![("control".into(), vec!["Win+Q".into()]), ("power-menu".into(), vec![])];
        assert_eq!(named(&c, 0), ["Win", "Win+Q", "Win+N", "Win+Tab", "Win+Ctrl+I"]);
    }

    #[test]
    fn it_leaves_out_what_is_not_there() {
        let mut c = config::Config::default();
        assert_eq!(named(&c, 1), ["Win+V", "Win+Shift+C", "Win+Ctrl+1 \u{2013} 9", "Win+?", "Drag a file", "Right-click"]);
        (c.clipboard_history, c.dock_shelf) = (false, "off".into());
        // No longer the nine digits: not told in one line.
        c.keys = vec![("window-to-desktop-9".into(), vec!["Win+F9".into()]), ("search".into(), vec![])];
        assert_eq!(named(&c, 1), ["Win+Shift+C", "Right-click"]);
        assert!(tips(&c, LAST).is_empty());
    }

    #[test]
    fn what_can_be_tried_is_a_command() {
        let c = config::Config::default();
        for t in (0..PAGES.len()).flat_map(|p| tips(&c, p)).filter(|t| !t.id.is_empty()) {
            assert!(commands::find(t.id).is_some(), "{}", t.id);
        }
    }
}
