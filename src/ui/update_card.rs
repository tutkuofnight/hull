//! The card about updates, under the top bar: a newer Hull is out, Hull has updated itself, or an update did not start and
//! Hull went back. Each is said once (see `update`), and the card goes by itself; what is out stays in the control centre.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::anim::{self, Presence};
use super::draw::{self, Canvas, R, Surface, Text, icon, round, theme};
use super::update::{self, News, Stage};
use super::{App, gdi, with_app};
use crate::sys::update::name;
use crate::util;

const M: f32 = 28.0;
const PAD: f32 = 14.0;
const W: f32 = 400.0;
const HEAD: f32 = 40.0;
const BUTTON: f32 = 32.0;
/// How long it waits for an answer, how long it says what was done, and how long it stays after the pointer was on it.
const ASKS: Duration = Duration::from_secs(20);
const SAYS: Duration = Duration::from_secs(10);
const AFTER: Duration = Duration::from_secs(4);
const TIMER_GO: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Notes,
    Later,
    Update,
    Close,
}

pub struct UpdateCard {
    pub hwnd: HWND,
    surf: Surface,
    pres: Presence,
    news: Option<News>,
    until: Option<Instant>,
    hits: Vec<(R, Hit)>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
}

impl UpdateCard {
    pub fn create() -> UpdateCard {
        let hwnd = draw::layered_popup(gdi::register_class("HullUpdate", Some(proc_)), WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW);
        UpdateCard { hwnd, surf: Surface::new(hwnd), pres: Presence::new(), news: None, until: None, hits: Vec::new(), hover: None, pressed: None }
    }
}

pub fn show(news: News) {
    let hwnd = with_app(|a| {
        let u = &mut a.update;
        u.news = Some(news);
        u.until = Some(Instant::now() + if matches!(news, News::Out(_)) { ASKS } else { SAYS });
        (u.hover, u.pressed) = (None, None);
        u.pres.show(!anim::reduced());
        render(a);
        a.update.hwnd
    });
    if let Some(h) = hwnd {
        draw::show(h, true, false);
        unsafe {
            let _ = SetTimer(Some(h), TIMER_GO, 400, None);
        }
    }
}

pub fn close() {
    with_app(|a| {
        let u = &mut a.update;
        unsafe {
            let _ = KillTimer(Some(u.hwnd), TIMER_GO);
        }
        if u.pres.open {
            u.pres.hide(!anim::reduced());
            gdi::invalidate(u.hwnd);
        }
    });
}

/// How the update stands has changed: what went wrong stays long enough to be read.
pub fn changed() {
    with_app(|a| {
        let u = &mut a.update;
        if u.pres.open {
            u.until = Some(Instant::now() + ASKS);
            gdi::invalidate(u.hwnd);
        }
    });
}

/// What it says, and its buttons, from the right.
struct Words {
    title: String,
    sub: String,
    notes: bool,
    buttons: &'static [(Hit, &'static str)],
}

/// Pure.
fn words(news: News, stage: Option<&Stage>, me: &str) -> Words {
    const GONE: &str = "The dock and the bar are gone for a few seconds.";
    match (news, stage) {
        (News::Out(v), Some(Stage::Installing)) => Words { title: format!("Updating to Hull {}…", name(v)), sub: GONE.into(), notes: false, buttons: &[] },
        (News::Out(v), Some(Stage::Failed(why))) => Words { title: format!("Could not update to Hull {}", name(v)), sub: format!("{why}."), notes: false, buttons: &[(Hit::Update, "Try again"), (Hit::Later, "Later")] },
        (News::Out(v), _) => Words { title: format!("Hull {} is out", name(v)), sub: format!("This is Hull {me}. Updating takes a few seconds."), notes: true, buttons: &[(Hit::Update, "Update"), (Hit::Later, "Later")] },
        (News::In(v), _) => Words { title: format!("Updated to Hull {}", name(v)), sub: String::new(), notes: true, buttons: &[] },
        (News::Back(v), _) => Words { title: format!("Hull {} did not start", name(v)), sub: format!("This is Hull {me} again."), notes: false, buttons: &[] },
    }
}

fn button(c: &mut Canvas, b: R, label: &str, strong: bool, hot: bool, down: bool) {
    c.with_transform(if down { 0.97 } else { 1.0 }, b.cx(), b.cy(), 0.0, 0.0, |c| {
        if strong {
            c.rrect(b.x, b.y, b.w, b.h, round::ROW, theme::accent().alpha(if hot { 0.88 } else { 1.0 }));
        } else {
            c.card(b, round::ROW, hot, 0.0);
        }
        c.text(label, b.x, b.y, b.w, b.h, &button_text(strong).center());
    });
}

fn button_text(strong: bool) -> Text {
    Text::new(12.5, if strong { theme::on_accent() } else { theme::text() }).w(500)
}

fn render(a: &mut App) {
    // Past the bar, whether it is out now or not and whether windows go under it or not: nothing covers the island.
    let top = super::screens::inset_at_rest(super::config::Edge::Top);
    let u = &mut a.update;
    let hwnd = u.hwnd;
    let Some(news) = u.news.filter(|_| !u.pres.gone()) else {
        gdi::hide(hwnd);
        u.surf.rest();
        u.news = None;
        return;
    };
    let offer = update::offer();
    let w = words(news, offer.as_ref().map(|o| &o.1), env!("CARGO_PKG_VERSION"));
    // What was done is one line with its button beside it; what is asked has its buttons under it.
    let asks = !w.buttons.is_empty();
    let busy = !asks && matches!(news, News::Out(_));
    let h = PAD * 2.0 + HEAD + if asks { 12.0 + BUTTON } else { 0.0 };
    let (k, hover, pressed) = (u.pres.t.value(), u.hover, u.pressed);
    let mut hits = Vec::new();
    u.surf.draw(W + M * 2.0, h + M * 2.0, |c| {
        c.with_transform(1.0, 0.0, 0.0, 0.0, -8.0 * (1.0 - k), |c| {
            c.panel(M, M, W, h, round::PANEL);
            let (x, y, right) = (M + PAD, M + PAD, M + W - PAD);
            c.app_mark(R::new(x, y, HEAD, HEAD));
            let mut end = right;
            let mut put = |c: &mut Canvas, b: R, hit: Hit, label: &str, strong: bool| {
                button(c, b, label, strong, hover == Some(hit), pressed == Some(hit));
                hits.push((b, hit));
            };
            let wide = |label: &str, strong: bool| draw::measure(label, &button_text(strong)).ceil() + 28.0;
            if asks {
                let by = y + HEAD + 12.0;
                let mut bx = right;
                for (hit, label) in w.buttons {
                    let strong = *hit == Hit::Update;
                    let bw = wide(label, strong);
                    bx -= bw;
                    put(c, R::new(bx, by, bw, BUTTON), *hit, label, strong);
                    bx -= 8.0;
                }
                if w.notes {
                    put(c, R::new(x, by, wide("What's new", false), BUTTON), Hit::Notes, "What's new", false);
                }
            } else if busy {
                c.spinner(right - 14.0, y + HEAD / 2.0, 7.0, theme::muted());
                end = right - 32.0;
            } else {
                let b = R::new(right - 26.0, y + (HEAD - 26.0) / 2.0, 26.0, 26.0);
                if hover == Some(Hit::Close) {
                    c.rrect(b.x, b.y, b.w, b.h, round::ROW, theme::fill_hover());
                }
                c.icon(icon::CLOSE, b.cx(), b.cy(), 11.0, theme::muted(), 1.8);
                end = b.x - 8.0;
                if w.notes {
                    let bw = wide("What's new", false);
                    end -= bw;
                    put(c, R::new(end, y + (HEAD - BUTTON) / 2.0, bw, BUTTON), Hit::Notes, "What's new", false);
                    end -= 8.0;
                }
                hits.push((b, Hit::Close));
            }
            let tx = x + HEAD + 12.0;
            let th = if w.sub.is_empty() { HEAD } else { 21.0 };
            c.text(&w.title, tx, y, end - tx, th, &Text::new(14.0, theme::text()).w(600));
            c.text(&w.sub, tx, y + 21.0, end - tx, 18.0, &Text::new(12.0, theme::muted()));
        });
    });
    u.hits = hits;
    let (s, at) = (&u.surf, gdi::screen());
    let (x, y) = ((at.left + at.right - s.px(W)) / 2 - s.px(M), at.top + s.px(top + super::screens::GAP) - s.px(M));
    u.surf.present(x, y, k);
    if u.pres.moving() {
        anim::frame(hwnd);
    }
}

fn press(h: Hit) {
    let news = with_app(|a| a.update.news).flatten();
    match (h, news) {
        (Hit::Notes, Some(News::Out(v))) => update::notes(v),
        (Hit::Notes, Some(News::In(v))) => {
            update::notes(v);
            close();
        }
        // It stays, and says how that goes.
        (Hit::Update, _) => update::press(),
        _ => close(),
    }
}

fn hit_at(x: i32, y: i32) -> Option<Hit> {
    with_app(|a| {
        let (dx, dy) = a.update.surf.dip(x, y);
        a.update.hits.iter().find(|h| h.0.contains(dx, dy)).map(|h| h.1)
    })
    .flatten()
}

/// It has been there long enough. Not while the pointer is on it or while the update is on its way, whose dots turn.
fn on_timer(hwnd: HWND) {
    let busy = matches!(update::offer(), Some((_, Stage::Installing)));
    let over = with_app(|a| {
        let u = &mut a.update;
        if busy && matches!(u.news, Some(News::Out(_))) {
            unsafe {
                let _ = SetTimer(Some(hwnd), TIMER_GO, 100, None);
            }
            gdi::invalidate(hwnd);
            return false;
        }
        if u.hover.is_some() || u.pressed.is_some() {
            u.until = u.until.max(Some(Instant::now() + AFTER));
        }
        u.until.is_none_or(|t| Instant::now() >= t)
    })
    .unwrap_or(true);
    if over {
        close();
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let set = |f: &dyn Fn(&mut UpdateCard)| {
        with_app(|a| f(&mut a.update));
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
        WM_TIMER if wparam.0 == TIMER_GO => {
            on_timer(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let h = hit_at(x, y);
            super::tips::track_leave(hwnd);
            if with_app(|a| a.update.hover != h).unwrap_or(false) { set(&|u| u.hover = h) } else { LRESULT(0) }
        }
        // The pointer left.
        0x02A3 => set(&|u| (u.hover, u.pressed) = (None, None)),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let h = hit_at(x, y);
            set(&|u| u.pressed = h)
        }
        WM_LBUTTONUP => {
            let was = with_app(|a| a.update.pressed.take()).flatten();
            gdi::invalidate(hwnd);
            if let Some(h) = was.filter(|h| hit_at(x, y) == Some(*h)) {
                press(h);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            close();
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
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
    fn it_says_how_the_update_goes() {
        let v = (3, 2, 0);
        let title = |n, s: Option<Stage>| words(n, s.as_ref(), "3.1.0").title;
        assert_eq!(title(News::Out(v), Some(Stage::Out)), "Hull 3.2.0 is out");
        assert_eq!(title(News::Out(v), Some(Stage::Installing)), "Updating to Hull 3.2.0…");
        assert_eq!(title(News::Out(v), Some(Stage::Failed("No network".into()))), "Could not update to Hull 3.2.0");
        // What another update does is not what this one says.
        assert_eq!(title(News::In(v), Some(Stage::Installing)), "Updated to Hull 3.2.0");
        assert!(words(News::Out(v), Some(&Stage::Installing), "3.1.0").buttons.is_empty(), "nothing to press twice");
    }
}
