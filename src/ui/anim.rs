//! Motion: easing curves, values that move between two states over time, and the frame clock.
//!
//! The rules: what appears or grows settles as a spring does ([`Curve::Settle`]: there in a third of its time, a hair past it,
//! and back); strong ease-out for what responds, ease-in-out for what moves on screen; leaving is faster than arriving. A motion
//! is never waited for: what a key opens has the keyboard and says what it has to from its first frame on, and a click counts
//! where things are going to be. With Windows' "Animation effects" off, every duration is zero.
//!
//! What is moving and gets a new target keeps its speed: it slows down, turns and settles as a spring with no bounce
//! ([`Spring`]). Only what starts from rest follows its curve. So the island, a panel or a page changing its mind half way
//! never jerks, and a page let go of goes on as fast as the fingers moved it ([`Tween::fling`]).
//!
//! Frames: a window that is still moving calls [`frame`] at the end of drawing; a thread waits for the screen's next refresh
//! and tells the main window, which asks each of those windows to draw again. With none asking, the thread sleeps. (A
//! Windows timer comes at best 64 times a second, unevenly, and only after everything else: motion stuttered.)

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    /// cubic-bezier(.23, 1, .32, 1): entering, responding.
    Out,
    /// cubic-bezier(.77, 0, .175, 1): moving on screen.
    InOut,
    /// cubic-bezier(.32, .72, 0, 1): the island's morph.
    Drawer,
    /// A spring with a little life in it: arriving, growing, taking a new size.
    Settle,
    Linear,
}

/// The spring of [`Curve::Settle`]: how much it is damped (1: not a hair past its target), and how fast it swings, over its time.
const LIVELY: f64 = 0.74;
const SWING: f64 = 9.6;

impl Curve {
    fn points(self) -> (f64, f64, f64, f64) {
        match self {
            Curve::Out => (0.23, 1.0, 0.32, 1.0),
            Curve::InOut => (0.77, 0.0, 0.175, 1.0),
            Curve::Drawer => (0.32, 0.72, 0.0, 1.0),
            Curve::Settle | Curve::Linear => (0.0, 0.0, 1.0, 1.0),
        }
    }

    /// Progress `t` (0..=1 of the time) to progress of the value.
    pub fn ease(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        if self == Curve::Linear || t == 0.0 || t == 1.0 {
            return t;
        }
        if self == Curve::Settle {
            let turn = SWING * (1.0 - LIVELY * LIVELY).sqrt();
            let (sin, cos) = (turn * t).sin_cos();
            return 1.0 - (-LIVELY * SWING * t).exp() * (cos + LIVELY * SWING / turn * sin);
        }
        let (x1, y1, x2, y2) = self.points();
        bezier(x1, y1, x2, y2, t)
    }
}

/// The y of a CSS-style cubic Bézier at x = `x` (Newton's method, then bisection when that stalls).
fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;
    let sx = |t: f64| ((ax * t + bx) * t + cx) * t;
    let dx = |t: f64| (3.0 * ax * t + 2.0 * bx) * t + cx;
    let mut t = x;
    for _ in 0..8 {
        let err = sx(t) - x;
        if err.abs() < 1e-6 {
            return ((ay * t + by) * t + cy) * t;
        }
        let d = dx(t);
        if d.abs() < 1e-6 {
            break;
        }
        t -= err / d;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    t = x;
    for _ in 0..40 {
        let v = sx(t);
        if (v - x).abs() < 1e-6 {
            break;
        }
        if v < x {
            lo = t;
        } else {
            hi = t;
        }
        t = (lo + hi) / 2.0;
    }
    ((ay * t + by) * t + cy) * t
}

thread_local! {
    static FROZEN: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// The clock stands still from here until `thaw`: everything in one drawing sees the same moment. Without it a motion can
/// end half way through a frame: drawn as still moving, then not asked to be drawn again, it would stay like that.
pub fn freeze() {
    FROZEN.with(|f| f.set(None));
    let now = clock();
    FROZEN.with(|f| f.set(Some(now)));
}

pub fn thaw() {
    FROZEN.with(|f| f.set(None));
}

/// Seconds since some moment, standing still while a drawing is made.
pub fn clock() -> f64 {
    thread_local! {
        static START: Instant = Instant::now();
    }
    FROZEN.with(|f| f.get()).or_else(super::film::clock).unwrap_or_else(|| START.with(|s| s.elapsed().as_secs_f64()))
}

/// Whether Windows' "Animation effects" setting is off (then nothing moves).
pub fn reduced() -> bool {
    if super::config::reduce_motion() {
        return true;
    }
    let mut on = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    !on.as_bool()
}

/// A spring that settles without swinging past its target (critically damped), from any distance and speed.
#[derive(Clone, Copy, Debug)]
struct Spring {
    /// How stiff: it is there, to a thousandth, after `SETTLED / w` seconds.
    w: f64,
    /// Where it starts, seen from the target, and how fast it goes there (per second).
    d: f64,
    v: f64,
}

const SETTLED: f64 = 9.0;

impl Spring {
    fn new(d: f64, v: f64, dur: f64) -> Spring {
        let w = SETTLED / dur;
        // Faster than this towards the target it would go past it.
        let v = if v * d < 0.0 && v.abs() > w * d.abs() { -w * d } else { v };
        Spring { w, d, v }
    }

    /// How far from the target it is after `t` seconds, and its speed.
    fn at(&self, t: f64) -> (f64, f64) {
        let (e, b) = ((-self.w * t).exp(), self.v + self.w * self.d);
        ((self.d + b * t) * e, (b - self.w * (self.d + b * t)) * e)
    }
}

/// A value that moves to a new target over time, from wherever it is now and at the speed it has (so a change mid-way neither
/// jumps nor jerks).
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    from: f32,
    to: f32,
    start: f64,
    dur: f64,
    curve: Curve,
    /// It was moving when it got this target.
    spring: Option<Spring>,
}

impl Tween {
    pub fn new(v: f32) -> Tween {
        Tween { from: v, to: v, start: 0.0, dur: 0.0, curve: Curve::Out, spring: None }
    }

    /// Moves to `to` over `ms` milliseconds (none with reduced motion).
    pub fn to(&mut self, to: f32, ms: u32, curve: Curve) {
        if (to - self.to).abs() < f32::EPSILON && !self.done() {
            return;
        }
        let v = if self.done() { 0.0 } else { self.speed() };
        self.go(to, ms, curve, v);
    }

    /// The same for what a hand let go of while it moved, `v` a second.
    pub fn fling(&mut self, to: f32, ms: u32, curve: Curve, v: f32) {
        self.go(to, ms, curve, v as f64);
    }

    fn go(&mut self, to: f32, ms: u32, curve: Curve, v: f64) {
        let now = self.value();
        self.from = now;
        self.to = to;
        self.start = clock();
        self.dur = if reduced() { 0.0 } else { ms as f64 / 1000.0 };
        self.curve = curve;
        self.spring = (self.dur > 0.0 && v != 0.0).then(|| Spring::new((now - to) as f64, v, self.dur));
    }

    /// How fast it goes now, a second.
    fn speed(&self) -> f64 {
        if self.done() {
            return 0.0;
        }
        let t = clock() - self.start;
        match &self.spring {
            Some(s) => s.at(t).1,
            None => {
                const D: f64 = 0.004;
                let (a, b) = ((t / self.dur - D).max(0.0), (t / self.dur + D).min(1.0));
                (self.to - self.from) as f64 * (self.curve.ease(b) - self.curve.ease(a)) / ((b - a) * self.dur)
            }
        }
    }

    /// Its place changed by `d` the other way: it is seen where it was, and goes on at the speed it has.
    pub fn shift(&mut self, seen: f32) {
        let v = self.speed();
        *self = Tween::new(seen);
        if v != 0.0 {
            // Said again at once by `to`, which asks for the speed.
            self.go(seen, 1000, Curve::Out, v);
        }
    }

    /// Jumps to `v` (no motion: keyboard-opened surfaces, first values).
    pub fn set(&mut self, v: f32) {
        *self = Tween::new(v);
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn value(&self) -> f32 {
        if self.dur <= 0.0 {
            return self.to;
        }
        let t = (clock() - self.start) / self.dur;
        if t >= 1.0 {
            return self.to;
        }
        match &self.spring {
            Some(s) => self.to + s.at(t * self.dur).0 as f32,
            None => self.from + (self.to - self.from) * self.curve.ease(t) as f32,
        }
    }

    pub fn done(&self) -> bool {
        self.dur <= 0.0 || clock() - self.start >= self.dur
    }
}

/// The light under what the pointer is on in a list. It glides from one to the next, and comes and goes in its place; to what
/// a key chose it goes at once.
#[derive(Clone, Copy, Debug)]
pub struct Glow {
    y: Tween,
    lit: Tween,
}

impl Glow {
    pub fn new() -> Glow {
        Glow { y: Tween::new(0.0), lit: Tween::new(0.0) }
    }

    /// Where it belongs now: at `y`, or nowhere.
    pub fn to(&mut self, y: Option<f32>, by_key: bool) {
        let on = y.is_some();
        if let Some(y) = y {
            // From nowhere it does not come flying in.
            if by_key || self.lit.value() <= 0.01 {
                self.y.set(y);
            } else if self.y.target() != y {
                self.y.to(y, 130, Curve::Out);
            }
        }
        let k = if on { 1.0 } else { 0.0 };
        if by_key {
            self.lit.set(k);
        } else if self.lit.target() != k {
            self.lit.to(k, if on { 70 } else { 110 }, Curve::Out);
        }
    }

    /// Where it is, and how bright, 0 to 1.
    pub fn seen(&self) -> (f32, f32) {
        (self.y.value(), self.lit.value())
    }

    pub fn moving(&self) -> bool {
        !self.y.done() || !self.lit.done()
    }
}

/// What is chosen, seen as one thing that flows from place to place along a line: the side in front hurries and the other
/// follows, so it stretches on its way. From nowhere it comes up in its place.
#[derive(Clone, Copy, Debug)]
pub struct Flow {
    from: Tween,
    to: Tween,
    seen: bool,
}

impl Flow {
    pub fn new() -> Flow {
        Flow { from: Tween::new(0.0), to: Tween::new(0.0), seen: false }
    }

    /// Where it belongs now: `len` long, from `at` on.
    pub fn go(&mut self, at: f32, len: f32) {
        const HURRIES: u32 = 190;
        const FOLLOWS: u32 = 300;
        if !self.seen {
            return self.put(at, len);
        }
        let (a, b) = if at + len > self.to.target() { (FOLLOWS, HURRIES) } else { (HURRIES, FOLLOWS) };
        if self.from.target() != at {
            self.from.to(at, a, Curve::Settle);
        }
        if self.to.target() != at + len {
            self.to.to(at + len, b, Curve::Settle);
        }
    }

    /// There at once.
    pub fn put(&mut self, at: f32, len: f32) {
        self.from.set(at);
        self.to.set(at + len);
        self.seen = true;
    }

    /// Seen nowhere: it comes up in its place the next time.
    pub fn forget(&mut self) {
        self.seen = false;
    }

    /// Where it is, and how long.
    pub fn seen(&self) -> (f32, f32) {
        let (a, b) = (self.from.value(), self.to.value());
        (a, (b - a).max(1.0))
    }

    pub fn moving(&self) -> bool {
        !self.from.done() || !self.to.done()
    }
}

/// Rows that arrive one after the other, each rising the last bit into its place.
#[derive(Clone, Copy, Debug)]
pub struct Cascade(Option<f64>);

impl Cascade {
    /// How long one takes, and how much later each next one starts. Past `MOST` they all come together.
    const TAKES: f64 = 0.26;
    const APART: f64 = 0.022;
    const MOST: usize = 9;

    /// All are there.
    pub fn over() -> Cascade {
        Cascade(None)
    }

    /// The first one starts in `ms`.
    pub fn begin(ms: u32) -> Cascade {
        Cascade((!reduced()).then(|| clock() + ms as f64 / 1000.0))
    }

    /// How far row `i` has come, 0 to 1.
    pub fn of(&self, i: usize) -> f32 {
        self.after(i.min(Self::MOST) as f64)
    }

    /// The same for one of the `n` rows of a long list, closer together: the last one starts when the fifth of a short one
    /// does, so no part of it stands empty.
    pub fn of_many(&self, i: usize, n: usize) -> f32 {
        self.after(4.0 * i as f64 / n.saturating_sub(1).max(4) as f64)
    }

    /// How far what starts `steps` rows after the first has come.
    fn after(&self, steps: f64) -> f32 {
        self.0.map_or(1.0, |start| Curve::Out.ease((clock() - start - steps * Self::APART) / Self::TAKES) as f32)
    }

    pub fn moving(&self) -> bool {
        self.0.is_some_and(|start| clock() - start < Self::TAKES + Self::MOST as f64 * Self::APART)
    }
}

/// How far a panel comes, from the bar it opens from to its place (DIPs).
pub const SLIDE: f32 = 10.0;

/// How large a panel is while it opens (`k`, 0 to 1, a hair more as it settles): it grows out of what it belongs to.
pub fn grow(k: f32) -> f32 {
    0.88 + 0.12 * k
}

/// What a title that is running does next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Run {
    /// Stands for so many more seconds.
    Waits(f64),
    Moves,
    /// It has been shown to its end and is back.
    Over,
}

/// A title `over` DIPs longer than its room, `t` seconds after it came up: how far it has run, and what it does next. It
/// stands, runs to its end at reading speed, stands and comes back, once: nothing goes on moving in the corner of the eye.
pub fn run(over: f32, t: f64) -> (f32, Run) {
    const STANDS: f64 = 1.2;
    const BACK: f64 = 0.6;
    let soft = |k: f64| k * k * (3.0 - 2.0 * k);
    let going = over as f64 / 45.0 + 0.4;
    if over <= 0.0 || t >= STANDS * 2.0 + going + BACK {
        (0.0, Run::Over)
    } else if t < STANDS {
        (0.0, Run::Waits(STANDS - t))
    } else if t < STANDS + going {
        ((over as f64 * soft((t - STANDS) / going)) as f32, Run::Moves)
    } else if t < STANDS * 2.0 + going {
        (over, Run::Waits(STANDS * 2.0 + going - t))
    } else {
        ((over as f64 * (1.0 - soft((t - STANDS * 2.0 - going) / BACK))) as f32, Run::Moves)
    }
}

thread_local! {
    static WANT: RefCell<HashSet<isize>> = RefCell::new(HashSet::new());
    static MAIN: RefCell<isize> = const { RefCell::new(0) };
}

/// The window that is told of frames (Hull's main window).
pub fn init(main: HWND) {
    MAIN.with(|m| *m.borrow_mut() = main.0 as isize);
}

/// The thread that waits for the screen: sent a window, it posts `WM_HULL_FRAME` to it at the next refresh.
fn pacer() -> &'static Sender<isize> {
    static PACER: OnceLock<Sender<isize>> = OnceLock::new();
    PACER.get_or_init(|| {
        let (tx, rx) = channel::<isize>();
        let _ = std::thread::Builder::new().name("hull-frames".into()).spawn(move || {
            while let Ok(main) = rx.recv() {
                let asked = Instant::now();
                let ok = unsafe { windows::Win32::Graphics::Dwm::DwmFlush() }.is_ok();
                // It can return at once (no screen to wait for): never a busy loop.
                if !ok || asked.elapsed() < Duration::from_millis(1) {
                    std::thread::sleep(Duration::from_millis(4));
                }
                unsafe {
                    let _ = PostMessageW(Some(HWND(main as *mut _)), super::WM_HULL_FRAME, WPARAM(0), LPARAM(0));
                }
            }
        });
        tx
    })
}

/// Asks for `hwnd` to be drawn again on the next frame.
pub fn frame(hwnd: HWND) {
    // Nothing is seen while the screen is off: the last picture stands until it comes back.
    if super::idle::screen_off() {
        return;
    }
    let first = WANT.with(|w| {
        let mut w = w.borrow_mut();
        let was_empty = w.is_empty();
        w.insert(hwnd.0 as isize);
        was_empty
    });
    if first {
        let _ = pacer().send(MAIN.with(|m| *m.borrow()));
    }
}

/// The next frame: every window that asked draws again.
pub fn tick() {
    let want: Vec<isize> = WANT.with(|w| w.borrow_mut().drain().collect());
    for h in want {
        super::gdi::invalidate(HWND(h as *mut _));
    }
}

/// A pop-up's presence: 0 closed, 1 open, with the close running to the end before the window is hidden.
#[derive(Clone, Copy, Debug)]
pub struct Presence {
    pub open: bool,
    pub t: Tween,
}

impl Presence {
    pub fn new() -> Presence {
        Presence { open: false, t: Tween::new(0.0) }
    }

    pub fn show(&mut self, animate: bool) {
        self.open = true;
        if animate {
            self.t.to(1.0, 340, Curve::Settle);
        } else {
            self.t.set(1.0);
        }
    }

    pub fn hide(&mut self, animate: bool) {
        self.open = false;
        if animate {
            self.t.to(0.0, 130, Curve::Out);
        } else {
            self.t.set(0.0);
        }
    }

    /// Whether the window can be hidden now (closed and done moving).
    pub fn gone(&self) -> bool {
        !self.open && self.t.done()
    }

    pub fn moving(&self) -> bool {
        !self.t.done()
    }
}

impl Default for Presence {
    fn default() -> Self {
        Presence::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_title_runs_once_and_comes_back() {
        assert_eq!(run(0.0, 0.0), (0.0, Run::Over), "it fits");
        assert_eq!(run(90.0, 0.0), (0.0, Run::Waits(1.2)));
        assert_eq!(run(90.0, 1.2 + 2.4 + 0.1).0, 90.0, "its end stands too");
        assert_eq!(run(90.0, 60.0), (0.0, Run::Over));
        let (mut last, mut t) = (0.0f32, 0.0);
        while t < 6.0 {
            let (x, _) = run(90.0, t);
            assert!((0.0..=90.0).contains(&x) && (x - last).abs() < 7.0, "no jump at {t}: {last} to {x}");
            (last, t) = (x, t + 0.008);
        }
    }

    #[test]
    fn the_light_glides_only_between_things() {
        let mut g = Glow::new();
        g.to(Some(40.0), false);
        assert_eq!(g.seen().0, 40.0, "it comes up in its place");
        g.to(Some(80.0), true);
        assert_eq!(g.seen(), (80.0, 1.0), "a key: at once");
        g.to(None, false);
        assert_eq!(g.y.target(), 80.0, "it goes out where it is");
    }

    #[test]
    fn curve_ends() {
        for c in [Curve::Out, Curve::InOut, Curve::Drawer, Curve::Settle, Curve::Linear] {
            assert!((c.ease(0.0)).abs() < 1e-6);
            assert!((c.ease(1.0) - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn ease_out_is_fast_first() {
        // Strong ease-out: well past half way at a quarter of the time.
        assert!(Curve::Out.ease(0.25) > 0.6);
        // Ease-in-out: slow start; this curve is slightly ahead at half time (0.596, as CSS computes it).
        assert!(Curve::InOut.ease(0.2) < 0.1);
        assert!((Curve::InOut.ease(0.5) - 0.596).abs() < 0.01);
    }

    #[test]
    fn what_settles_is_quick_and_barely_overshoots() {
        let at: Vec<f64> = (0..=200).map(|i| Curve::Settle.ease(i as f64 / 200.0)).collect();
        assert!(at[70] > 0.95, "nearly there in a third of its time: {}", at[70]);
        let most = at.iter().cloned().fold(0.0, f64::max);
        assert!((1.01..1.05).contains(&most), "a hair past it: {most}");
        assert!((at[199] - 1.0).abs() < 0.003, "no jump at its end: {}", at[199]);
    }

    #[test]
    fn the_choice_stretches_on_its_way() {
        let mut f = Flow::new();
        f.go(40.0, 40.0);
        assert_eq!(f.seen(), (40.0, 40.0), "from nowhere: in its place");
        f.go(200.0, 40.0);
        // Where Windows has animation off (as GitHub's machines have) it is there at once.
        if reduced() {
            return assert_eq!((f.seen(), f.moving()), ((200.0, 40.0), false));
        }
        // Its own clock: stopped where it is seen.
        std::thread::sleep(Duration::from_millis(60));
        let (at, len) = f.seen();
        assert!(at < 200.0 && len > 41.0, "at {at}, {len} long");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!((f.seen(), f.moving()), ((200.0, 40.0), false));
        f.forget();
        f.go(0.0, 40.0);
        assert_eq!(f.seen(), (0.0, 40.0));
    }

    #[test]
    fn rows_arrive_in_turn() {
        let c = Cascade::begin(0);
        if reduced() {
            return assert!(c.of(0) == 1.0 && c.of(40) == 1.0 && !c.moving());
        }
        std::thread::sleep(Duration::from_millis(90));
        assert!(c.of(0) > c.of(2) && c.of(2) > c.of(5) && c.moving(), "{} {} {}", c.of(0), c.of(2), c.of(5));
        std::thread::sleep(Duration::from_millis(400));
        assert!(c.of(0) == 1.0 && c.of(40) == 1.0 && !c.moving());
        assert!(Cascade::over().of(3) == 1.0 && !Cascade::over().moving());
    }

    #[test]
    fn a_motion_does_not_end_inside_a_frame() {
        let mut t = Tween::new(0.0);
        t.to(1.0, 30, Curve::Linear);
        freeze();
        let (was, v) = (t.done(), t.value());
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert_eq!((t.done(), t.value()), (was, v));
        thaw();
        assert!(t.done());
    }

    #[test]
    fn a_spring_starts_as_it_was_and_settles_without_going_past() {
        for (d, v) in [(100.0, 0.0), (100.0, 900.0), (-40.0, -300.0), (100.0, -400.0), (100.0, -90_000.0)] {
            let s = Spring::new(d, v, 0.2);
            assert!((s.at(0.0).0 - d).abs() < 1e-9 && (s.at(0.0).1 - s.v).abs() < 1e-9);
            assert!((0..=200).all(|i| s.at(i as f64 / 1000.0).0 * d >= 0.0), "{d} {v} went past");
            let most = d.abs() + v.abs() * 0.2;
            assert!(s.at(0.2).0.abs() < most * 0.003, "{d} {v}: {} left", s.at(0.2).0);
        }
    }

    #[test]
    fn turning_back_half_way_keeps_the_speed() {
        // As a panel that is closed while it still opens: no jump, and no jerk either.
        let mut t = Tween { from: 0.0, to: 1.0, start: 0.0, dur: 0.2, curve: Curve::Out, spring: None };
        FROZEN.set(Some(0.05));
        let (at, v) = (t.value(), t.speed());
        assert!(v > 1.0);
        t.go(0.0, 130, Curve::Out, v);
        if reduced() {
            return FROZEN.set(None);
        }
        assert!((t.value() - at).abs() < 1e-5 && (t.speed() - v).abs() < 1e-3);
        FROZEN.set(Some(0.0501));
        assert!(t.value() > at, "it goes on a moment before it turns");
        FROZEN.set(Some(0.05 + 0.13));
        assert!(t.done() && t.value() == 0.0);
        FROZEN.set(None);
    }

    #[test]
    fn tween_jumps_when_set() {
        let mut t = Tween::new(0.0);
        t.set(1.0);
        assert_eq!(t.value(), 1.0);
        assert!(t.done());
    }
}
