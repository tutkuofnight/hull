//! The quick-link menu (Win+X, or a right click on the dock's start button): the system tools Windows lists there, with
//! Windows' own letters, shown at the right: Win+X, then U, then R restarts. Below them, Hull's own settings and the way out
//! of it, which gives Windows' taskbar back. Signing out, sleeping and turning off are in a
//! panel of their own beside it (U, the right arrow, or the pointer on it). Arrows and Enter work; Esc goes back, then closes.
//! It comes out of the start button and goes back as the menus of the other items do, and the panel beside it out of its row.

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::sys::power::Leave;
use super::anim::{self, Cascade, Curve, Glow, Tween};
use super::draw::{self, R, Surface, Text, round, theme};
use super::{App, gdi, with_app};
use crate::sys::apps;
use crate::util;

const W: f32 = 232.0;
const ROW: f32 = 25.0;
/// The space between two groups.
const SEP: f32 = 9.0;
const PAD: f32 = 6.0;
const M: f32 = 28.0;
/// The second panel's width, and the space between the two.
const SW: f32 = 146.0;
const SGAP: f32 = 6.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Apps,
    Power,
    Events,
    System,
    Devices,
    Network,
    Disks,
    Computer,
    Terminal,
    TerminalAdmin,
    TaskManager,
    Settings,
    Mobility,
    /// Opens the second panel.
    Session,
    Hibernate,
    Files,
    Search,
    Run,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
    Desktop,
    HullSettings,
    QuitHull,
    Sep,
}

/// What it lists: the item, its name, and the letter Windows gives it. In few groups: it is long enough.
pub const ITEMS: [(Item, &str, char); 22] = [
    (Item::Apps, "Installed apps", 'P'),
    (Item::Mobility, "Mobility Center", 'B'),
    (Item::Power, "Power options", 'O'),
    (Item::Events, "Event Viewer", 'V'),
    (Item::System, "System", 'Y'),
    (Item::Devices, "Device Manager", 'M'),
    (Item::Network, "Network connections", 'W'),
    (Item::Disks, "Disk Management", 'K'),
    (Item::Computer, "Computer Management", 'G'),
    (Item::Sep, "", ' '),
    (Item::Terminal, "Terminal", 'I'),
    (Item::TerminalAdmin, "Terminal (Admin)", 'A'),
    (Item::TaskManager, "Task Manager", 'T'),
    (Item::Settings, "Settings", 'N'),
    (Item::Files, "File Explorer", 'E'),
    (Item::Search, "Search", 'S'),
    (Item::Run, "Run", 'R'),
    (Item::Desktop, "Desktop", 'D'),
    (Item::Sep, "", ' '),
    (Item::Session, "Shut down or sign out", 'U'),
    (Item::HullSettings, "Hull settings", 'H'),
    (Item::QuitHull, "Quit Hull", 'Q'),
];

/// The second panel.
pub const SESSION: [(Item, &str, char); 5] =
    [(Item::SignOut, "Sign out", 'I'), (Item::Sleep, "Sleep", 'S'), (Item::Hibernate, "Hibernate", 'H'), (Item::ShutDown, "Shut down", 'U'), (Item::Restart, "Restart", 'R')];

/// The second panel's rows (no Hibernate where it is off).
fn session() -> Vec<(Item, &'static str, char)> {
    let hibernate = crate::sys::power::can_hibernate();
    SESSION.into_iter().filter(|i| i.0 != Item::Hibernate || hibernate).collect()
}

/// The row a letter stands for. Pure.
pub fn by_letter(rows: &[(Item, &str, char)], c: char) -> Option<usize> {
    rows.iter().position(|r| r.0 != Item::Sep && r.2 == c.to_ascii_uppercase())
}

/// A row: in the second panel or not, and which.
type Row = (bool, usize);

pub struct PowerMenu {
    pub hwnd: HWND,
    pub open: bool,
    sel: Option<Row>,
    /// Where the pointer was (`gdi::pointer`).
    pointer: (i32, i32),
    /// The second panel shows.
    sub: bool,
    rows: Vec<(R, Row)>,
    surf: Surface,
    origin: (i32, i32),
    /// How high its rows are on this screen.
    row: f32,
    /// How far it is open (0 to 1), where in it it grows from, and the step it slides from (as `menu`).
    t: Tween,
    from: (f32, f32),
    slide: (f32, f32),
    /// Its rows, one after the other.
    arrive: Cascade,
    /// How far the second panel is out, and its rows.
    out: Tween,
    follow: Cascade,
    /// The light on what is chosen, in the list and in the second panel; whether a key chose it; and what is pressed.
    glow: [Glow; 2],
    keyed: bool,
    pressed: Option<Row>,
    /// The window that was in front, which has the keyboard again when it closes.
    before: HWND,
}

impl PowerMenu {
    pub fn create() -> PowerMenu {
        let class = gdi::register_class("HullPowerMenu", Some(proc_));
        let hwnd = draw::layered_popup(class, WS_EX_TOPMOST | WS_EX_TOOLWINDOW);
        PowerMenu { hwnd, open: false, sel: None, pointer: (0, 0), sub: false, rows: Vec::new(), surf: Surface::new(hwnd), origin: (0, 0), row: ROW, t: Tween::new(0.0), from: (M, M), slide: (0.0, 0.0), arrive: Cascade::over(), out: Tween::new(0.0), follow: Cascade::over(), glow: [Glow::new(); 2], keyed: false, pressed: None, before: HWND::default() }
    }
}

impl PowerMenu {
    /// The second panel comes out of its row, or goes back.
    fn beside(&mut self, on: bool) {
        if on == self.sub {
            return;
        }
        self.sub = on;
        if on {
            self.follow = Cascade::begin(30);
            self.out.to(1.0, if anim::reduced() { 120 } else { 320 }, Curve::Settle);
        } else {
            self.out.to(0.0, 110, Curve::Out);
        }
    }
}

/// The height of a row, less where the screen is too low for the whole list (`room`: DIPs there are). Pure.
fn row_height(room: f32) -> f32 {
    let seps = ITEMS.iter().filter(|i| i.0 == Item::Sep).count();
    ((room - PAD * 2.0 - seps as f32 * SEP) / (ITEMS.len() - seps) as f32).floor().clamp(20.0, ROW)
}

fn height(row: f32) -> f32 {
    PAD * 2.0 + ITEMS.iter().map(|i| if i.0 == Item::Sep { SEP } else { row }).sum::<f32>()
}

/// Win+X: at the dock's start button, first row selected for the keyboard.
pub fn toggle_at_start() {
    toggle(Some(0));
}

/// At what was just clicked, else at the dock's start button (the dock's or the bar's end when there is none).
pub fn toggle(sel: Option<usize>) {
    if with_app(|a| a.power.open).unwrap_or(false) {
        close();
        return;
    }
    super::autohide::wake();
    let Some(hwnd) = with_app(|a| a.power.hwnd) else { return };
    super::close_popups_except(hwnd);
    let before = super::start::before();
    let at = super::screens::panel_anchor(&["start"]);
    with_app(|a| {
        let p = &mut a.power;
        p.before = before;
        p.row = row_height(at.room(p.surf.px(super::screens::GAP)) as f32 / p.surf.scale);
        let (x, y) = at.place(p.surf.px(W), p.surf.px(height(p.row)), p.surf.px(super::screens::GAP));
        p.origin = (x - p.surf.px(M), y - p.surf.px(M));
        p.sel = sel.map(|i| (false, i));
        p.pointer = gdi::pointer();
        p.sub = false;
        p.out.set(0.0);
        p.glow = [Glow::new(); 2];
        (p.keyed, p.pressed) = (true, None);
        p.open = true;
        p.from = at.origin(W, height(p.row), M);
        p.slide = at.toward(anim::SLIDE);
        p.arrive = Cascade::begin(30);
        p.t.set(0.0);
        p.t.to(1.0, if anim::reduced() { 120 } else { 320 }, Curve::Settle);
        render(a);
    });
    draw::show(hwnd, true, true);
    crate::sys::tasks::activate(hwnd);
}

/// Draws it once, unseen (see `warm`).
pub fn warm(a: &mut App) {
    if a.power.open || !a.power.t.done() {
        return;
    }
    a.power.open = true;
    a.power.t.set(1.0);
    render(a);
    a.power.open = false;
    a.power.t.set(0.0);
    render(a);
}

/// Closes it: it goes back into the button, and nothing in it can be chosen any more.
pub fn close() {
    let Some(Some((hwnd, before))) = with_app(|a| {
        let p = &mut a.power;
        if !p.open {
            return None;
        }
        p.open = false;
        p.t.to(0.0, 110, Curve::Out);
        gdi::invalidate(p.hwnd);
        Some((p.hwnd, p.before))
    }) else {
        return;
    };
    // The next key, and what is chosen here, are for the window that was there before, not for a menu on its way out.
    let front = || unsafe { GetForegroundWindow() } == hwnd;
    if front() {
        if before != hwnd && unsafe { IsWindowVisible(before).as_bool() && !IsIconic(before).as_bool() } {
            crate::sys::tasks::activate(before);
        }
        if front() {
            // Nobody takes it: Windows finds one when this window goes.
            with_app(|a| {
                a.power.t.set(0.0);
                gdi::hide(hwnd);
                a.power.surf.rest();
            });
        }
    }
}

fn render(a: &mut App) {
    let p = &mut a.power;
    let t = p.t.value();
    if !p.open && p.t.done() {
        gdi::hide(p.hwnd);
        if p.surf.w > 0 {
            p.surf.rest();
        }
        return;
    }
    let (sel, sub, rh, arrive, follow, pressed) = (p.sel, p.sub, p.row, p.arrive, p.follow, p.pressed);
    let session = session();
    let mut rows = Vec::new();
    let h = height(rh);
    let sh = PAD * 2.0 + session.len() as f32 * ROW;
    // The second panel: to the right, or the left where the screen ends.
    let screen = gdi::monitor_at(p.origin.0 + p.surf.px(M + W / 2.0), p.origin.1 + p.surf.px(M));
    let left = p.origin.0 + p.surf.px(M + W + SGAP + SW) > screen.right;
    let out = p.out.value();
    // It is still there while it goes.
    let beside = sub || !p.out.done();
    let more = if beside { SW + SGAP } else { 0.0 };
    let x0 = if beside && left { M + more } else { M };
    let reduced = anim::reduced();
    let (fx, fy) = (p.from.0 + x0 - M, p.from.1);
    // Where each row begins, and with it the second panel, whose own row stays lit.
    let tops: Vec<f32> = ITEMS.iter().scan(M + PAD, |y, i| Some(std::mem::replace(y, *y + if i.0 == Item::Sep { SEP } else { rh }))).collect();
    let own = ITEMS.iter().position(|i| i.0 == Item::Session).unwrap_or(0);
    let sy = (tops[own] - PAD).min(M + h - sh);
    let lit = if sub { Some(own) } else { sel.filter(|s| !s.0).map(|s| s.1) };
    p.glow[0].to(lit.map(|i| tops[i]), p.keyed);
    p.glow[1].to(sel.filter(|s| s.0).map(|s| sy + PAD + s.1 as f32 * ROW), p.keyed);
    let glow = p.glow.map(|g| g.seen());
    p.surf.draw(W + more + M * 2.0, h + M * 2.0, |c| {
        let light = |c: &mut draw::Canvas, r: R, k: f32, down: bool| {
            c.with_transform(if down { 0.98 } else { 1.0 }, r.cx(), r.cy(), 0.0, 0.0, |c| c.rrect(r.x, r.y, r.w, r.h, round::ROW, theme::fill_sel().alpha(k)));
        };
        let row = |c: &mut draw::Canvas, r: R, item: Item, label: &str, key: char, on: bool| {
            c.text(label, r.x + 10.0, r.y, r.w - 36.0, r.h, &Text::new(12.5, theme::text()).w(if on { 500 } else { 400 }));
            let mut x = r.right() - 10.0;
            if item == Item::Session {
                c.icon(draw::icon::CHEVRON, x - 4.0, r.cy(), 10.0, theme::muted(), 1.8);
                x -= 13.0;
            }
            c.text(&key.to_string(), x - 20.0, r.y + 1.5, 20.0, r.h, &Text::new(10.5, if on { theme::text() } else { theme::muted() }).mono().right());
        };
        // Grows out of the button, from the edge nearest it.
        let s = if reduced { 1.0 } else { anim::grow(t) };
        c.with_transform(s, fx, fy, 0.0, 0.0, |c| {
            c.panel(x0, M, W, h, round::SMALL);
            light(c, R::new(x0 + PAD, glow[0].0, W - PAD * 2.0, rh), glow[0].1, pressed.is_some_and(|p| Some(p.1) == lit && !p.0));
            for (i, (item, label, key)) in ITEMS.iter().enumerate().filter(|i| i.1.0 != Item::Sep) {
                let r = R::new(x0 + PAD, tops[i], W - PAD * 2.0, rh);
                let come = arrive.of_many(rows.len(), ITEMS.len());
                let ps = if pressed == Some((false, i)) { 0.98 } else { 1.0 };
                c.with_transform(ps, r.cx(), r.cy(), 0.0, (1.0 - come) * 8.0, |c| c.veiled(come, |c| row(c, r, *item, label, *key, lit == Some(i))));
                rows.push((r, (false, i)));
            }
            if beside {
                // Out of its row, from the side that is next to it. It fades as one picture, or its shadow would be seen through it.
                let sx = if left { M } else { x0 + W + SGAP };
                let s = if reduced { 1.0 } else { anim::grow(out) };
                c.with_transform(s, if left { sx + SW } else { sx }, tops[own] + rh / 2.0, 0.0, 0.0, |c| c.with_clip(sx - M, sy - M, SW + M * 2.0, sh + M * 2.0, 0.0, out.clamp(0.0, 1.0), |c| {
                    c.panel(sx, sy, SW, sh, round::SMALL);
                    light(c, R::new(sx + PAD, glow[1].0, SW - PAD * 2.0, ROW), glow[1].1, pressed.is_some() && pressed == sel);
                    for (i, (item, label, key)) in session.iter().enumerate() {
                        let r = R::new(sx + PAD, sy + PAD + i as f32 * ROW, SW - PAD * 2.0, ROW);
                        let come = follow.of(i);
                        let ps = if pressed == Some((true, i)) { 0.98 } else { 1.0 };
                        c.with_transform(ps, r.cx(), r.cy(), 0.0, (1.0 - come) * 8.0, |c| c.veiled(come, |c| row(c, r, *item, label, *key, sel == Some((true, i)))));
                        // On its way out nothing in it can be chosen.
                        if sub {
                            rows.push((r, (true, i)));
                        }
                    }
                }));
            }
        });
    });
    p.rows = rows;
    let shift = if beside && left { p.surf.px(more) } else { 0 };
    let (dx, dy) = if reduced { (0, 0) } else { (p.surf.px(p.slide.0 * (1.0 - t)), p.surf.px(p.slide.1 * (1.0 - t))) };
    p.surf.present(p.origin.0 - shift + dx, p.origin.1 + dy, t);
    if !p.t.done() || p.arrive.moving() || !p.out.done() || p.follow.moving() || p.glow.iter().any(Glow::moving) {
        anim::frame(p.hwnd);
    }
}

fn row_at(x: i32, y: i32) -> Option<Row> {
    with_app(|a| {
        // While it goes away nothing is under the pointer.
        if !a.power.open {
            return None;
        }
        let (dx, dy) = a.power.surf.dip(x, y);
        a.power.rows.iter().find(|(r, _)| r.contains(dx, dy)).map(|(_, i)| *i)
    })
    .flatten()
}

/// Shows the second panel (with a row of it selected) or puts it away.
fn show_session(on: bool, sel: Option<usize>) {
    with_app(|a| {
        a.power.beside(on);
        a.power.keyed = true;
        a.power.sel = match (on, sel) {
            (true, Some(i)) => Some((true, i)),
            _ => ITEMS.iter().position(|i| i.0 == Item::Session).map(|i| (false, i)),
        };
        render(a);
    });
}

fn run(row: Row) {
    let item = if row.0 { session().get(row.1).map(|i| i.0) } else { ITEMS.get(row.1).map(|i| i.0) };
    let Some(item) = item else { return };
    if item == Item::Session {
        show_session(true, Some(0));
        return;
    }
    close();
    // A program or page that opens; its other name when the first is not there.
    let page = |uri: &'static str| {
        super::opening::uri(uri);
        Ok(())
    };
    let tool = |file: &'static str, other: Option<&'static str>, verb: Option<&'static str>| {
        super::opening::start(ITEMS.iter().find(|i| i.0 == item).map_or(file, |i| i.1), Default::default(), move || apps::shell_execute(file, verb).or_else(|e| other.map_or(Err(e), |o| apps::shell_execute(o, verb))));
        Ok(())
    };
    let r: Result<(), String> = match item {
        Item::Apps => page("ms-settings:appsfeatures"),
        Item::Power => page("ms-settings:powersleep"),
        Item::Events => tool("eventvwr.msc", None, None),
        Item::System => page("ms-settings:about"),
        Item::Devices => tool("devmgmt.msc", None, None),
        Item::Network => page("ms-settings:network-status"),
        Item::Disks => tool("diskmgmt.msc", None, None),
        Item::Computer => tool("compmgmt.msc", None, None),
        Item::Terminal => tool("wt.exe", Some("powershell.exe"), None),
        Item::TerminalAdmin => tool("wt.exe", Some("powershell.exe"), Some("runas")),
        Item::TaskManager => tool("taskmgr.exe", None, None),
        Item::Settings => page("ms-settings:"),
        Item::Files => {
            super::commands::run("files");
            Ok(())
        }
        Item::Search => {
            super::launcher::toggle();
            Ok(())
        }
        // Windows' Run box, by the way that needs no key: R may still be held.
        Item::Run => {
            super::opening::start("Run", Default::default(), || apps::run_program("rundll32.exe", "shell32.dll,#61"));
            Ok(())
        }
        Item::Mobility => tool("mblctr.exe", None, None),
        Item::Sleep | Item::Hibernate | Item::SignOut | Item::Restart | Item::ShutDown => {
            leave(match item {
                Item::Sleep => Leave::Sleep,
                Item::Hibernate => Leave::Hibernate,
                Item::SignOut => Leave::SignOut,
                Item::Restart => Leave::Restart,
                _ => Leave::ShutDown,
            });
            Ok(())
        }
        Item::Desktop => {
            super::show_desktop();
            Ok(())
        }
        Item::HullSettings => {
            super::settings::open();
            Ok(())
        }
        Item::QuitHull => {
            super::commands::run("quit");
            Ok(())
        }
        Item::Session | Item::Sep => Ok(()),
    };
    if let Err(e) = r {
        crate::log!("quick-link menu: {e}");
    }
}

/// Leaves the PC, away from the UI thread, and says so when Windows does not do it.
pub fn leave(how: Leave) {
    crate::log!("leaving the PC: {how:?}");
    // Kept awake no longer: this is asked for. As the screen comes on again it is as it was (`awake_again`).
    if matches!(how, Leave::Sleep | Leave::Hibernate) {
        crate::sys::power::keep_awake(false);
    }
    super::spawn("hull-leave", move || {
        let r = crate::sys::power::leave(how);
        crate::log!("leaving the PC: {r:?}");
        // The screen takes a moment to go off.
        std::thread::sleep(std::time::Duration::from_secs(3));
        super::ui_call(move || {
            if !super::idle::screen_off() {
                awake_again();
            }
            if let Err(e) = r {
                super::island::hint(super::draw::icon::POWER, e);
            }
        });
    });
}

/// Keeps the PC awake if that is on.
pub fn awake_again() {
    if with_app(|a| a.keep_awake).unwrap_or(false) {
        crate::sys::power::keep_awake(true);
    }
}

fn step(delta: i32) {
    with_app(|a| {
        let sub = a.power.sub;
        let n = if sub { session().len() } else { ITEMS.len() } as i32;
        let mut i = a.power.sel.filter(|s| s.0 == sub).map(|s| s.1 as i32).unwrap_or(if delta > 0 { -1 } else { n });
        loop {
            i = (i + delta).rem_euclid(n);
            if sub || ITEMS[i as usize].0 != Item::Sep {
                break;
            }
        }
        (a.power.sel, a.power.keyed) = (Some((sub, i as usize)), true);
        render(a);
    });
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        super::WM_HULL_REDRAW => {
            gdi::redraw_taken(hwnd);
            with_app(render);
            LRESULT(0)
        }
        WM_NCHITTEST => draw::panel_hit(hwnd, lparam, M),
        WM_MOUSEMOVE => {
            let (x, y) = util::lparam_point(lparam);
            let r = row_at(x, y);
            let at = gdi::pointer();
            let changed = with_app(|a| {
                let moved = std::mem::replace(&mut a.power.pointer, at) != at;
                let c = moved && r.is_some() && a.power.sel != r;
                if let Some(row) = r.filter(|_| c) {
                    (a.power.sel, a.power.keyed) = (r, false);
                    // The pointer on "Shut down or sign out" opens its panel; on another row of the first, that goes.
                    a.power.beside(row.0 || ITEMS[row.1].0 == Item::Session);
                }
                c
            });
            if changed == Some(true) {
                gdi::invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = util::lparam_point(lparam);
            let r = row_at(x, y);
            with_app(|a| a.power.pressed = r);
            gdi::invalidate(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = util::lparam_point(lparam);
            with_app(|a| a.power.pressed = None);
            gdi::invalidate(hwnd);
            if let Some(i) = row_at(x, y) {
                run(i);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let (open, sub, sel) = with_app(|a| (a.power.open, a.power.sub, a.power.sel)).unwrap_or((false, false, None));
            if !open {
                return LRESULT(0);
            }
            match wparam.0 {
                0x1B | 0x25 | 0x08 if sub => show_session(false, None),
                0x1B => close(),
                0x26 => step(-1),
                0x28 | 0x09 => step(1),
                0x27 if !sub && sel.is_some_and(|s| ITEMS[s.1].0 == Item::Session) => show_session(true, Some(0)),
                0x0D | 0x20 => {
                    if let Some(row) = sel {
                        run(row);
                    }
                }
                // Windows' own letters.
                k @ 0x41..=0x5A => {
                    let c = k as u8 as char;
                    let i = if sub { by_letter(&session(), c) } else { by_letter(&ITEMS, c) };
                    if let Some(i) = i {
                        run((sub, i));
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if util::loword(wparam.0) as u32 == WA_INACTIVE {
                close();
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

/// Screenshot mode: with the second panel out.
pub fn shot_session() {
    show_session(true, Some(0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_is_used_once() {
        for rows in [&ITEMS[..], &SESSION[..]] {
            for (i, r) in rows.iter().enumerate().filter(|r| r.1.0 != Item::Sep) {
                assert_eq!(by_letter(rows, r.2), Some(i), "{}", r.1);
                assert_eq!(by_letter(rows, r.2.to_ascii_lowercase()), Some(i));
            }
            assert_eq!(by_letter(rows, ' '), None);
            assert_eq!(by_letter(rows, 'Z'), None);
        }
    }

    #[test]
    fn it_fits_a_low_screen() {
        assert_eq!(row_height(1060.0), ROW);
        // 1080 lines at 150% with a dock: the way out of Hull is the last row, and has to be on the screen, beside the dock.
        let screen = super::gdi::rect(0, 0, 1920, 1080);
        let gap = 15;
        for (edge, line) in [(crate::ui::config::Edge::Bottom, 972), (crate::ui::config::Edge::Top, 108), (crate::ui::config::Edge::Left, 108)] {
            let at = crate::ui::screens::Anchor { item: super::gdi::rect(900, line - 40, 940, line), edge, line, screen, host: None };
            let r = row_height(at.room(gap) as f32 / 1.5);
            let h = (height(r) * 1.5) as i32;
            let y = at.place(402, h, gap).1;
            assert!(r == ROW && y >= gap && y + h <= 1080 - gap, "{edge:?}: rows of {r}, {y} to {}", y + h);
            if edge == crate::ui::config::Edge::Bottom {
                assert!(y + h <= line - gap, "over the dock");
            }
        }
    }
}
