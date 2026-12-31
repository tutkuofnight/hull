//! What the items beside Hull's own tell: how busy the PC is, the weather, a timer, what there is to do and when, what uses
//! the microphone, how much of an AI plan is left. This module keeps it, follows it while something shows it, and says it
//! in one form (`Tell`), so an item looks the same on the bar, on the dock and in the control centre, in each of its sizes.
//!
//! Nothing here runs for an item nobody has put anywhere: `wanted` decides, once a second.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::draw::icon;
use super::{App, config, gdi, island, spawn, ui_call, with_app};
use crate::sys::{
    ics::{Event, time_said},
    in_use::{self, InUse},
    limits::{self, Account},
    load::{self, Load, Meter},
    plans::{self, Own, Plans, Todo},
    weather::{self, Place, Sky, Weather},
    when::{self, DAY},
    zones,
};

/// Readings kept for the graphs: two minutes of them.
const READINGS: usize = 60;
const EVERY: Duration = Duration::from_secs(2);
/// How often the weather and the calendars are asked for, and how soon again when one was not reached.
const OFTEN: Duration = Duration::from_secs(30 * 60);
const SOON: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Debug, PartialEq)]
pub struct Timer {
    /// When it ends, in milliseconds since 1970: it goes on while the PC sleeps and while Hull starts again.
    ends: i64,
    pub total: u64,
    /// What was left when it was stopped for a while.
    held: Option<u64>,
    pub name: String,
}

impl Timer {
    pub fn left(&self) -> u64 {
        self.held.unwrap_or_else(|| ((self.ends - unix_ms()).max(0) as u64).div_ceil(1000))
    }
    pub fn running(&self) -> bool {
        self.held.is_none()
    }
}

/// A code that came in a notification, until it is copied or a while has gone by.
#[derive(Clone, Debug)]
pub struct Code {
    pub code: String,
    pub from: String,
    until: Instant,
}

#[derive(Default)]
pub struct Extras {
    pub load: Load,
    /// The last readings: processor, memory, network.
    pub graphs: [Vec<f32>; 3],
    pub weather: Option<Weather>,
    pub weather_trouble: Option<String>,
    pub plans: Plans,
    /// From calendars of other programs, for the weeks around today.
    others: Vec<Event>,
    pub calendar_trouble: Option<String>,
    pub in_use: InUse,
    pub limits: Vec<Account>,
    /// Where Claude Code and Codex are on this PC, looked up when Settings or the page of the limits opens.
    pub places: Vec<limits::Place>,
    /// They are being asked for, and when they last were.
    pub limits_busy: bool,
    limits_asked: Option<Instant>,
    pub timer: Option<Timer>,
    pub code: Option<Code>,
    /// Events that were spoken of already.
    reminded: Vec<(String, i64)>,
    /// When each is asked for again (None: now).
    weather_due: Option<Instant>,
    limits_due: Option<Instant>,
    others_due: Option<Instant>,
}

fn unix_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Now, on the wall; pictures have a time of their own.
pub fn now() -> i64 {
    if super::film::on() || super::shots::active() {
        let t = super::film::local_time();
        return when::day_of(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * DAY + t.wHour as i64 * 60 + t.wMinute as i64;
    }
    zones::now()
}

// ------------------------------------------------------------------------------------------------------------------ telling

/// What an item says now.
#[derive(Clone, Debug, PartialEq)]
pub struct Tell {
    pub icon: &'static str,
    /// The number or word that matters, for the medium size.
    pub value: String,
    /// What the large size has beside it.
    pub full: String,
    /// The second line in the control centre, and the tip.
    pub sub: String,
    /// How full, how far, 0 to 1.
    pub level: Option<f32>,
    /// It should be looked at.
    pub warn: bool,
    pub graph: Vec<f32>,
    /// Nothing to show now: it is not on the bar at all.
    pub nothing: bool,
}

fn say(icon: &'static str, value: impl Into<String>) -> Tell {
    Tell { icon, value: value.into(), full: String::new(), sub: String::new(), level: None, warn: false, graph: Vec::new(), nothing: false }
}

/// The items this module knows.
pub const ITEMS: [&str; 10] = ["cpu", "memory", "disk", "network", "weather", "timer", "event", "todo", "in-use", "limits"];

pub fn is_mine(id: &str) -> bool {
    ITEMS.contains(&id)
}

pub fn percent(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

pub fn sky_icon(code: u32, daylight: bool) -> &'static str {
    match weather::sky(code).0 {
        Sky::Clear if daylight => icon::SUN,
        Sky::Clear => icon::MOON,
        Sky::Partly if daylight => icon::CLOUD_SUN,
        Sky::Partly | Sky::Cloud => icon::CLOUD,
        Sky::Fog => icon::FOG,
        Sky::Rain => icon::RAIN,
        Sky::Snow => icon::SNOW,
        Sky::Storm => icon::STORM,
    }
}

const SHORT_DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// "Today", "Tomorrow", "Mon", "12 Jan". Pure.
pub fn day_said(day: i64, today: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    match day - today {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        2..=6 => SHORT_DAYS[when::weekday(day) as usize].into(),
        _ => {
            let (_, m, d) = when::civil(day);
            format!("{d} {}", MONTHS[(m - 1) as usize])
        }
    }
}

/// When an appointment is, as the island says it: today's and tomorrow's only, by the minute in the last hour. Pure.
pub fn nears(e: &Event, now: i64, h24: bool) -> Option<String> {
    let today = now.div_euclid(DAY);
    let day = e.start.div_euclid(DAY).max(today);
    Some(match e.start - now {
        _ if day > today + 1 => return None,
        _ if e.all_day => day_said(day, today),
        ..=0 => "now".into(),
        m @ 1..=60 => format!("{m} min"),
        _ if day == today => time_said(e.start, h24),
        _ => format!("Tomorrow {}", time_said(e.start, h24)),
    })
}

/// How long until a limit starts over: "2 h", "3 d". Pure.
pub fn until(seconds: i64) -> String {
    let m = seconds.max(0) / 60;
    if m >= 48 * 60 { format!("{} d", m / 1440) } else if m >= 60 { format!("{} h", (m + 30) / 60) } else { format!("{} min", m.max(1)) }
}

impl Extras {
    /// Everything on at some time between two: Hull's own and the others', in order.
    pub fn events(&self, from: i64, to: i64) -> Vec<Event> {
        let mut v = self.plans.events(from, to);
        v.extend(self.others.iter().filter(|e| e.start < to && e.end.max(e.start + 1) > from).cloned());
        v.sort_by(|a, b| (a.start, !a.all_day, &a.title).cmp(&(b.start, !b.all_day, &b.title)));
        v
    }

    /// The next thing, within a week; one that has just begun still counts, and one without a time counts all its day, after
    /// those of that day with one. Asked every second: nothing is copied but the one it finds.
    pub fn next(&self, now: i64) -> Option<Event> {
        let soon = |e: &Event| if e.all_day { e.end > now } else { e.start >= now - 5 } && e.start < now + 7 * DAY;
        let own = self.plans.next(now, soon);
        let other = self.others.iter().filter(|e| soon(e)).min_by(|a, b| plans::order(a, now).cmp(&plans::order(b, now)));
        match (own, other) {
            (Some(a), Some(b)) if plans::order(b, now) < plans::order(&a, now) => Some(b.clone()),
            (Some(a), _) => Some(a),
            (None, b) => b.cloned(),
        }
    }

    pub fn tell(&self, id: &str, h24: bool) -> Tell {
        let l = &self.load;
        let now = now();
        match id {
            "cpu" => Tell { level: Some(l.cpu), sub: percent(l.cpu), warn: l.cpu > 0.92, graph: self.graphs[0].clone(), ..say(icon::CPU, percent(l.cpu)) },
            "memory" => Tell {
                level: Some(l.memory),
                sub: format!("{} of {}", load::size(l.memory_used), load::size(l.memory_total)),
                warn: l.memory > 0.92,
                graph: self.graphs[1].clone(),
                ..say(icon::MEMORY, percent(l.memory))
            },
            "disk" => {
                let Some(d) = l.disks.iter().find(|d| d.letter == 'C').or(l.disks.first()) else { return Tell { sub: "None".into(), ..say(icon::DISK, "") } };
                Tell { level: Some(d.full()), full: format!("free on {}:", d.letter), sub: format!("{} free on {}:", load::size(d.free), d.letter), warn: d.full() > 0.93, ..say(icon::DISK, load::size(d.free)) }
            }
            "network" => Tell { full: format!("↑ {}", load::speed(l.up)), sub: format!("↓ {}  ↑ {}", load::speed(l.down), load::speed(l.up)), graph: self.graphs[2].clone(), ..say(icon::TRAFFIC, format!("↓ {}", load::speed(l.down))) },
            "weather" => match &self.weather {
                Some(w) => {
                    let words = weather::sky(w.code).1;
                    let day = w.days.first().map(|d| format!("{words}, {}° / {}°", d.high, d.low)).unwrap_or_else(|| words.into());
                    Tell { full: words.into(), sub: day, ..say(sky_icon(w.code, w.daylight), format!("{}°", w.degrees)) }
                }
                None => Tell { sub: if config::get().weather_place.is_empty() { "Choose a place".into() } else { self.weather_trouble.clone().unwrap_or_else(|| "Asking…".into()) }, ..say(icon::CLOUD_SUN, "") },
            },
            "timer" => match &self.timer {
                Some(t) => {
                    let left = t.left();
                    let of = when::length_said(t.total);
                    Tell {
                        level: Some(left as f32 / t.total.max(1) as f32),
                        full: if t.name.is_empty() { format!("of {of}") } else { t.name.clone() },
                        sub: format!("{}{}", when::countdown(left), if t.running() { "" } else { ", paused" }),
                        ..say(if t.running() { icon::TIMER } else { icon::PAUSE }, when::countdown(left))
                    }
                }
                None => Tell { sub: "Off".into(), ..say(icon::TIMER, "") },
            },
            "event" => match self.next(now) {
                Some(e) => {
                    let (day, today) = (e.start.div_euclid(DAY), now.div_euclid(DAY));
                    let time = time_said(e.start, h24);
                    // One that goes on for days began on an earlier one.
                    let at = if e.all_day { day_said(day.max(today), today) } else if day == today { time } else { format!("{} {time}", day_said(day, today)) };
                    Tell { full: e.title.clone(), sub: format!("{}, {at}", e.title), warn: !e.all_day && e.start - now <= 10, ..say(icon::CALENDAR, at) }
                }
                // Its icon stays, as a to-do list's does: an item that was just put on the bar and is not seen looks lost.
                None => Tell { sub: "Nothing this week".into(), ..say(icon::CALENDAR, "") },
            },
            "todo" => {
                let left = self.plans.left();
                let first = self.plans.todos.iter().find(|t| !t.done).map(|t| t.text.clone()).unwrap_or_default();
                Tell { sub: if left == 0 { "All done".into() } else { first.clone() }, full: first, ..say(icon::TODO, if left == 0 { String::new() } else { left.to_string() }) }
            }
            "in-use" => {
                let u = &self.in_use;
                let who = u.mic.first().or(u.camera.first()).cloned().unwrap_or_default();
                let line = |what: &str, v: &[String]| if v.is_empty() { String::new() } else { format!("{what}: {}", v.join(", ")) };
                let sub = [line("Microphone", &u.mic), line("Camera", &u.camera)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
                Tell { sub, nothing: !u.any(), warn: true, ..say(if u.camera.is_empty() { icon::MIC } else { icon::CAMERA }, who) }
            }
            _ => {
                let worst = self.limits.iter().map(Account::worst).fold(0.0, f32::max);
                if self.limits.is_empty() {
                    return Tell { sub: "Not set up yet".into(), ..say(icon::GAUGE, "") };
                }
                // Two of one company go by their addresses.
                let name = |a: &Account| match a.who(false) {
                    who if !who.is_empty() && self.limits.iter().filter(|b| b.name == a.name).count() > 1 => who.split('@').next().unwrap_or("").to_string(),
                    _ => a.name.clone(),
                };
                let sub = self.limits.iter().map(|a| format!("{} {}", name(a), percent(a.worst()))).collect::<Vec<_>>().join(", ");
                Tell { level: Some(worst), sub, warn: worst > 0.9, ..say(icon::GAUGE, percent(worst)) }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- following

/// Whether an item shows somewhere now: on the bar or the dock, or in the control centre while that is open (or its picture in Settings).
fn wanted(a: &App, c: &config::Config, id: &str) -> bool {
    let listed = || c.controls.iter().any(|e| config::entry_id(e) == id);
    c.zone_of(id).is_some() || a.quick.pres.open && (listed() || a.quick.shows_page(id)) || a.settings.shows_controls() && listed() || id == "limits" && a.settings.shows_limits()
}

/// A page about the limits opened, or an account came or went: what is known shows at once, and what is true now as soon as it
/// is told.
pub fn ask_limits() {
    limits_anew(false);
}

/// The button: asks again even if it was just asked, and says what went wrong.
pub fn refresh_limits() {
    limits_anew(true);
}

/// Claude Code was connected or let go: asked at once, however lately the page was opened. Without this, one connected
/// within ten seconds of opening the page was not asked until the page was opened again.
pub fn limits_changed() {
    with_app(|a| {
        if !a.extras.limits_busy {
            a.extras.limits_asked = None;
        }
    });
    limits_anew(false);
}

/// Longer than asking every account takes. Only the answer takes `limits_busy` down, and it comes back as mail: if that mail
/// was ever lost (read while the app's state was in use), nothing was asked again until Hull started anew.
const ASK_MOST: Duration = Duration::from_secs(90);

/// Whether an asking that began `since` ago is still going on. Pure.
fn asking(busy: bool, since: Option<Duration>) -> bool {
    busy && since.is_none_or(|s| s < ASK_MOST)
}

fn limits_anew(pressed: bool) {
    if super::shots::active() || super::film::on() {
        return;
    }
    // Opened and closed a few times, once is enough.
    let ask = with_app(|a| {
        let x = &mut a.extras;
        let busy = asking(x.limits_busy, x.limits_asked.map(|t| t.elapsed()));
        let ask = !busy && (pressed || x.limits_asked.is_none_or(|t| t.elapsed().as_secs() >= 10));
        if ask {
            (x.limits_busy, x.limits_asked) = (true, Some(Instant::now()));
            redraw(a, &["limits"]);
        }
        ask
    }) == Some(true);
    let c = config::get().limits_choice();
    spawn("hull-limits-ask", move || {
        let show = |c: &limits::Choice, done: bool| {
            let (v, p) = (limits::read(c), limits::places(c));
            ui_call(move || {
                with_app(|a| {
                    (a.extras.limits, a.extras.places) = (v, p);
                    a.extras.limits_busy &= !done;
                    redraw(a, &["limits"]);
                });
            });
        };
        show(&c, false);
        if ask {
            let r = limits::refresh(&c);
            // An account may have come or gone while it was asked.
            show(&config::get().limits_choice(), true);
            if let (Err(e), true) = (r, pressed) {
                ui_call(move || island::hint(icon::WARN, e));
            }
        }
    });
}

const LOADS: [&str; 4] = ["cpu", "memory", "disk", "network"];

/// Draws what shows one of these again, and nothing else: the bar, the dock, and the control centre while it is open.
pub fn redraw(a: &App, ids: &[&str]) {
    let c = config::get();
    let on = |dock: bool| ids.iter().any(|i| c.zone_of(i).is_some_and(|z| (z > 2) == dock));
    if on(false) {
        gdi::invalidate(a.topbar.hwnd);
    }
    if on(true) {
        gdi::invalidate(a.taskbar.hwnd);
    }
    if a.quick.pres.open {
        gdi::invalidate(a.quick.hwnd);
    }
    if a.settings.shows_controls() || ids.contains(&"limits") && a.settings.shows_limits() {
        gdi::invalidate(a.settings.hwnd);
    }
}

/// Hull starts: what was kept is read.
pub fn start(real: bool) {
    if !real {
        return;
    }
    spawn("hull-plans", || {
        let p = plans::load(&plans::path());
        let t = load_timer();
        ui_call(move || {
            with_app(|a| {
                a.extras.plans = p;
                a.extras.timer = t;
                redraw(a, &["timer", "event", "todo"]);
            });
            island::refit();
        });
    });
}

/// Follows which programs use the microphone and the camera, and whether the microphone is muted, for as long as Hull runs.
pub fn follow_in_use() {
    spawn("hull-in-use", || {
        in_use::follow(|n| {
            match n {
                in_use::News::InUse(u) => set_in_use(u),
                in_use::News::Mic { muted, pressed } => ui_call(move || super::quick::mic_told(muted, pressed)),
            }
            true
        });
    });
}

fn set_in_use(u: InUse) {
    ui_call(move || {
        let new = with_app(|a| {
            let new = a.extras.in_use != u;
            a.extras.in_use = u;
            if new {
                // The bar's microphone and camera marks, too.
                super::quick::redraw(a);
            }
            new
        });
        if new == Some(true) {
            island::refit();
        }
    });
}

/// Once a second.
pub fn tick() {
    let c = config::get();
    let quiet = super::idle::screen_off() || super::film::on() || super::shots::active();
    let Some((load, weather, limits, mut others)) = with_app(|a| {
        (
            LOADS.iter().any(|i| wanted(a, &c, i)),
            wanted(a, &c, "weather") && !c.weather_at.is_empty(),
            wanted(a, &c, "limits"),
            !c.calendars.is_empty() && (wanted(a, &c, "event") || a.calendar.open || c.remind > 0),
        )
    }) else {
        return;
    };
    others &= !quiet;
    if load && !quiet {
        follow_load();
    }
    let now = Instant::now();
    let due = |on: bool, at: &mut Option<Instant>, every: Duration| {
        let go = on && at.is_none_or(|t| now >= t);
        if go {
            *at = Some(now + every);
        }
        go
    };
    let (w, l, o) = with_app(|a| {
        // An asking that never came back is over, and its ring of dots with it.
        if a.extras.limits_busy && !asking(true, a.extras.limits_asked.map(|t| t.elapsed())) {
            a.extras.limits_busy = false;
            redraw(a, &["limits"]);
        }
        let x = &mut a.extras;
        (due(weather && !quiet, &mut x.weather_due, OFTEN), due(limits && !quiet, &mut x.limits_due, Duration::from_secs(60)), due(others, &mut x.others_due, OFTEN))
    })
    .unwrap_or_default();
    if w {
        ask_weather();
    }
    if l {
        let choice = c.limits_choice();
        spawn("hull-limits", move || {
            let v = limits::read(&choice);
            ui_call(move || {
                with_app(|a| {
                    if a.extras.limits != v {
                        a.extras.limits = v;
                        redraw(a, &["limits"]);
                    }
                });
            });
        });
    }
    if o {
        ask_calendars(c.calendars.clone());
    }
    tick_timer();
    remind(&c);
    let gone = with_app(|a| {
        let over = a.extras.code.as_ref().is_some_and(|c| Instant::now() >= c.until);
        if over {
            a.extras.code = None;
        }
        over
    });
    if gone == Some(true) {
        island::refit();
    }
}

/// Reads how busy the PC is every other second, on a thread that ends when nothing shows it any more.
fn follow_load() {
    static RUNS: AtomicBool = AtomicBool::new(false);
    if RUNS.swap(true, Ordering::SeqCst) {
        return;
    }
    spawn("hull-load", || {
        let mut m = Meter::default();
        m.read(true, true);
        std::thread::sleep(Duration::from_millis(400));
        // What of it shows: the rest is not read. The processor and the memory cost nothing.
        let (mut net, mut disks) = (true, true);
        loop {
            let l = m.read(net, disks);
            let (tx, rx) = std::sync::mpsc::channel();
            ui_call(move || {
                let c = config::get();
                let on = with_app(|a| {
                    on_load(a, &c, l);
                    LOADS.map(|i| wanted(a, &c, i))
                });
                let _ = tx.send(on.unwrap_or([true; 4]).map(|w| w && !super::idle::screen_off()));
            });
            let Ok(on) = rx.recv_timeout(Duration::from_secs(20)) else { break };
            if !on.contains(&true) {
                break;
            }
            (disks, net) = (on[2], on[3]);
            std::thread::sleep(EVERY);
        }
        RUNS.store(false, Ordering::SeqCst);
    });
}

/// Whether an item on the bar or the dock looks different now: a graph moves with each reading, a number seldom. Pure.
fn differs(size: config::Size, was: &Tell, is: &Tell) -> bool {
    size == config::Size::Large && was.graph != is.graph || (&was.value, &was.full, was.warn) != (&is.value, &is.full, is.warn)
}

fn on_load(a: &mut App, c: &config::Config, l: Load) {
    let placed: Vec<&str> = LOADS.into_iter().filter(|i| c.zone_of(i).is_some()).collect();
    let before: Vec<Tell> = placed.iter().map(|i| a.extras.tell(i, true)).collect();
    keep_load(&mut a.extras, l);
    let new: Vec<&str> = placed.iter().zip(&before).filter(|(i, was)| differs(c.item_size(i), was, &a.extras.tell(i, true))).map(|(i, _)| *i).collect();
    redraw(a, &new);
}

fn keep_load(x: &mut Extras, l: Load) {
    let speed = (l.down + l.up) as f32;
    for (g, v) in x.graphs.iter_mut().zip([l.cpu, l.memory, speed]) {
        g.push(v);
        let n = g.len().saturating_sub(READINGS);
        g.drain(..n);
    }
    x.load = l;
}

/// The network's graph against its own highest reading (at least 100 KB a second, so that a quiet line stays flat). Pure.
pub fn scaled(g: &[f32]) -> Vec<f32> {
    let top = g.iter().copied().fold(100.0 * 1024.0, f32::max);
    g.iter().map(|v| (v / top).sqrt()).collect()
}

fn ask_weather() {
    let c = config::get();
    let at = c.weather_at.split_once(',').and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?)));
    let Some(at) = at else { return };
    let (f, place) = (c.fahrenheit, c.weather_at.clone());
    spawn("hull-weather", move || {
        let r = weather::now(&Place { at, ..Default::default() }, f);
        ui_call(move || {
            // Another place was chosen meanwhile: it has been asked for already.
            let is = config::get();
            if (&is.weather_at, is.fahrenheit) != (&place, f) {
                return;
            }
            with_app(|a| {
                match r {
                    Ok(w) => (a.extras.weather, a.extras.weather_trouble) = (Some(w), None),
                    Err(e) => {
                        crate::log!("weather: {e}");
                        a.extras.weather_trouble = Some("Not reached".into());
                        // The last answer still shows.
                        a.extras.weather_due = Some(Instant::now() + SOON);
                    }
                }
                redraw(a, &["weather"]);
            });
        });
    });
}

/// The place whose weather is shown ("" for none): looked up once, then only its coordinates are used.
pub fn set_place(name: &str) {
    let name = name.trim().to_string();
    if name.is_empty() {
        super::settings::apply(|c| (c.weather_place, c.weather_at) = Default::default());
        weather_again();
        return;
    }
    spawn("hull-place", move || {
        let r = weather::find(&name);
        ui_call(move || match r {
            Ok(p) => {
                let said = if p.country.is_empty() { p.name.clone() } else { format!("{}, {}", p.name, p.country) };
                super::settings::apply(|c| {
                    c.weather_place = said.clone();
                    c.weather_at = format!("{:.4},{:.4}", p.at.0, p.at.1);
                });
                island::hint(icon::CLOUD_SUN, format!("Weather for {said}"));
            }
            Err(e) => island::hint(icon::WARN, e),
        });
    });
}

/// Another place, or other degrees.
pub fn weather_again() {
    with_app(|a| {
        (a.extras.weather, a.extras.weather_due, a.extras.weather_trouble) = (None, None, None);
        redraw(a, &["weather"]);
    });
}

fn ask_calendars(places: Vec<String>) {
    let now = now();
    spawn("hull-calendars", move || {
        let (from, to) = (now - 45 * DAY, now + 400 * DAY);
        let read: Vec<_> = places.iter().map(|p| plans::calendar(p, from, to)).collect();
        ui_call(move || {
            // The list changed meanwhile: these numbers would stand for other calendars.
            if config::get().calendars != places {
                return;
            }
            with_app(|a| {
                let x = &mut a.extras;
                x.calendar_trouble = take_calendars(&mut x.others, read);
                if let Some(t) = &x.calendar_trouble {
                    crate::log!("{t}");
                    x.others_due = Some(Instant::now() + SOON);
                }
                redraw(a, &["event"]);
                gdi::invalidate(a.calendar.hwnd);
            });
            island::refit();
        });
    });
}

/// What each calendar was read as, in their order, takes the place of what was known of it. One that cannot be reached now keeps
/// what it had. Returns what went wrong. Pure.
fn take_calendars(all: &mut Vec<Event>, read: Vec<Result<Vec<Event>, String>>) -> Option<String> {
    let mut trouble = None;
    for (i, r) in read.into_iter().enumerate() {
        match r {
            Ok(v) => {
                all.retain(|e| e.from != i + 1);
                all.extend(v.into_iter().map(|e| Event { from: i + 1, ..e }));
            }
            Err(e) => trouble = Some(format!("Calendar {}: {e}", i + 1)),
        }
    }
    trouble
}

/// The settings' list of calendars changed.
pub fn calendars_again() {
    with_app(|a| {
        a.extras.others.clear();
        (a.extras.others_due, a.extras.calendar_trouble) = (None, None);
        redraw(a, &["event"]);
        gdi::invalidate(a.calendar.hwnd);
    });
}

/// What Hull says on its own behalf, with one of its icons: `kind` is "timer", "event", "agent" or "code".
pub fn tell_user(kind: &str, app: &str, title: String, body: String) {
    super::popup::note(super::notif::Item { app: app.into(), title, body, app_id: format!("Hull.{kind}"), ..Default::default() });
}

fn chime() {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
    unsafe {
        let _ = PlaySoundW(windows::core::w!("Notification.Reminder"), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
    }
}

fn remind(c: &config::Config) {
    if c.remind == 0 {
        return;
    }
    let now = now();
    // Times have no seconds: once a minute is enough.
    static LOOKED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    if LOOKED.swap(now, Ordering::Relaxed) == now {
        return;
    }
    let due = with_app(|a| {
        let x = &mut a.extras;
        x.reminded.retain(|r| r.1 > now - DAY);
        let v: Vec<Event> = x.events(now, now + c.remind as i64 + 1).into_iter().filter(|e| !e.all_day && e.start >= now && e.start - now <= c.remind as i64 && !x.reminded.contains(&(e.title.clone(), e.start))).collect();
        x.reminded.extend(v.iter().map(|e| (e.title.clone(), e.start)));
        v
    })
    .unwrap_or_default();
    for e in due {
        let m = e.start - now;
        let body = format!("{}, {}", time_said(e.start, c.clock_24h), if m == 0 { "now".into() } else { format!("in {m} min") });
        tell_user("event", "Calendar", e.title, body);
        chime();
    }
}

// -------------------------------------------------------------------------------------------------------------------- timer

fn timer_file() -> std::path::PathBuf {
    plans::path().with_file_name("timer.txt")
}

/// Files written on threads of their own, in the order things changed: whichever thread is first, the newest stays.
struct Turns {
    next: std::sync::atomic::AtomicU64,
    last: std::sync::Mutex<u64>,
}

impl Turns {
    const fn new() -> Turns {
        Turns { next: std::sync::atomic::AtomicU64::new(1), last: std::sync::Mutex::new(0) }
    }
    fn take(&self) -> u64 {
        self.next.fetch_add(1, Ordering::SeqCst)
    }
    /// Does it, unless a newer one has been done.
    fn run(&self, turn: u64, f: impl FnOnce()) {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if turn > *last {
            *last = turn;
            f();
        }
    }
}

fn save_timer(t: &Option<Timer>) {
    static TURNS: Turns = Turns::new();
    let turn = TURNS.take();
    let text = t.as_ref().map(|t| format!("{}\n{}\n{}\n{}", t.ends, t.total, t.held.map(|h| h.to_string()).unwrap_or_default(), t.name.replace('\n', " ")));
    spawn("hull-timer-save", move || {
        TURNS.run(turn, || {
            let f = timer_file();
            match text {
                Some(t) => {
                    if let Some(d) = f.parent() {
                        let _ = std::fs::create_dir_all(d);
                    }
                    let _ = std::fs::write(&f, t);
                }
                None => {
                    let _ = std::fs::remove_file(&f);
                }
            }
        });
    });
}

fn load_timer() -> Option<Timer> {
    read_timer(&std::fs::read_to_string(timer_file()).ok()?, unix_ms())
}

/// One that ended while Hull was not there is told of, unless that is long ago. Pure.
fn read_timer(text: &str, now: i64) -> Option<Timer> {
    let mut l = text.lines();
    let ends = l.next()?.parse().ok()?;
    let total = l.next()?.parse().ok()?;
    let held = l.next().and_then(|h| h.parse().ok());
    let t = Timer { ends, total, held, name: l.next().unwrap_or("").to_string() };
    (t.held.is_some() || ends > now - 10 * 60_000).then_some(t)
}

fn change_timer(f: impl FnOnce(&mut Option<Timer>)) {
    let t = with_app(|a| {
        f(&mut a.extras.timer);
        redraw(a, &["timer"]);
        a.extras.timer.clone()
    });
    if let Some(t) = t {
        if !super::shots::active() {
            save_timer(&t);
        }
    }
    island::refit();
}

pub fn timer_start(secs: u64, name: &str) {
    let t = Timer { ends: unix_ms() + secs as i64 * 1000, total: secs, held: None, name: name.trim().to_string() };
    change_timer(|x| *x = Some(t));
    let where_ = with_app(|a| config::get().island_shows("timer") && (a.island.idle_shown || config::get().zone_of("island").is_some())).unwrap_or(false);
    if !where_ {
        island::hint(icon::TIMER, format!("Timer: {}", when::length_said(secs)));
    }
}

pub fn timer_hold() {
    change_timer(|x| {
        if let Some(t) = x {
            match t.held.take() {
                Some(left) => t.ends = unix_ms() + left as i64 * 1000,
                None => t.held = Some(((t.ends - unix_ms()).max(0) as u64).div_ceil(1000)),
            }
        }
    });
}

pub fn timer_add(secs: u64) {
    change_timer(|x| {
        if let Some(t) = x {
            t.total += secs;
            t.ends += secs as i64 * 1000;
            t.held = t.held.map(|h| h + secs);
        }
    });
}

pub fn timer_stop() {
    change_timer(|x| *x = None);
}

fn tick_timer() {
    let Some((on, over)) = with_app(|a| match &a.extras.timer {
        Some(t) => {
            if t.running() {
                // The island sees by itself that its line changed.
                redraw(a, &["timer"]);
            }
            (true, (t.running() && t.left() == 0).then(|| t.clone()))
        }
        None => (false, None),
    }) else {
        return;
    };
    if !on {
        return;
    }
    if let Some(t) = over {
        timer_stop();
        let of = when::length_said(t.total);
        // Asked for by the user: it is said in Do not disturb, too.
        let (title, body) = if t.name.is_empty() { ("Time is up".into(), format!("Your timer of {of} has ended")) } else { (t.name, format!("Time is up after {of}")) };
        tell_user("timer", "Timer", title, body);
        chime();
    }
}

// -------------------------------------------------------------------------------------------------------------------- plans

fn change_plans(f: impl FnOnce(&mut Plans)) {
    let p = with_app(|a| {
        f(&mut a.extras.plans);
        redraw(a, &["event", "todo"]);
        gdi::invalidate(a.calendar.hwnd);
        a.extras.plans.clone()
    });
    let Some(p) = p.filter(|_| !super::shots::active()) else { return };
    static TURNS: Turns = Turns::new();
    let turn = TURNS.take();
    spawn("hull-plans-save", move || {
        TURNS.run(turn, || {
            if let Err(e) = plans::save(&plans::path(), &p) {
                ui_call(move || island::hint(icon::WARN, format!("Not saved: {e}")));
            }
        });
    });
}

pub fn todo_add(text: &str) {
    let text = text.trim().to_string();
    if !text.is_empty() {
        change_plans(|p| p.todos.push(Todo { text, done: false }));
    }
}

/// Ticks one off, or takes the tick back.
pub fn todo_tick(i: usize) {
    change_plans(|p| {
        if let Some(t) = p.todos.get_mut(i) {
            t.done = !t.done;
        }
    });
}

/// Which one of them is `text`: the nth, unless the list has changed since.
pub fn todo_at(p: &Plans, i: usize, text: &str) -> Option<usize> {
    if p.todos.get(i).is_some_and(|t| t.text == text) { Some(i) } else { p.todos.iter().position(|t| t.text == text) }
}

/// Another text for one, which was the nth when it said `old`.
pub fn todo_edit(i: usize, old: &str, new: &str) {
    let new = new.trim();
    if new.is_empty() || new == old {
        return;
    }
    change_plans(|p| {
        if let Some(i) = todo_at(p, i, old) {
            p.todos[i].text = new.to_string();
        }
    });
}

pub fn todo_drop(i: usize) {
    change_plans(|p| {
        if i < p.todos.len() {
            p.todos.remove(i);
        }
    });
}

pub fn todo_clear_done() {
    change_plans(|p| p.todos.retain(|t| !t.done));
}

pub fn event_add(s: &when::Said) {
    let e = Own { title: s.title.clone(), start: s.day * DAY + s.time.unwrap_or(0), length: if s.time.is_some() { 60 } else { 0 } };
    change_plans(|p| {
        // What is long over is not kept for ever.
        let old = e.start.min(now()) - 400 * DAY;
        p.own.retain(|x| x.start > old);
        p.own.push(e);
    });
}

/// Another title, day or time for one of Hull's own; it stays as long as it was.
pub fn event_edit(e: &Event, s: &when::Said) {
    change_plans(|p| {
        if let Some(o) = p.own.iter_mut().find(|o| o.title == e.title && o.start == e.start) {
            if !s.title.is_empty() {
                o.title = s.title.clone();
            }
            o.start = s.day * DAY + s.time.unwrap_or(0);
            o.length = match s.time {
                None => 0,
                Some(_) if o.length == 0 => 60,
                Some(_) => o.length,
            };
        }
    });
}

/// Takes one of Hull's own appointments away.
pub fn event_drop(e: &Event) {
    change_plans(|p| {
        if let Some(i) = p.own.iter().position(|o| o.title == e.title && o.start == e.start) {
            p.own.remove(i);
        }
    });
}

// ------------------------------------------------------------------------------------------------------------ codes and agents

/// A notification came: a code in it waits in the island. Returns whether there was one.
pub fn on_note(title: &str, body: &str, app: &str) -> bool {
    if !config::get().island_shows("codes") {
        return false;
    }
    let Some(code) = super::codes::find(&format!("{title}\n{body}")) else { return false };
    with_app(|a| a.extras.code = Some(Code { code, from: app.to_string(), until: Instant::now() + Duration::from_secs(60) }));
    island::refit();
    true
}

/// The code goes on the clipboard, and out of the island.
pub fn code_take() {
    let Some((c, h)) = with_app(|a| a.extras.code.take().map(|c| (c, a.clip.hwnd))).flatten() else { return };
    if crate::sys::clip::write_secret(h, &c.code) {
        island::hint(icon::CLIPBOARD, format!("{} copied", c.code));
    }
    island::refit();
}

/// A coding agent is done, or waits for the user.
pub fn on_agent(t: limits::Told) -> bool {
    if !config::get().island_shows("agents") {
        return false;
    }
    tell_user("agent", &t.who, t.title, t.body);
    if t.asks {
        chime();
    }
    true
}

/// Screenshot mode: a code waits.
pub fn shot_code() {
    with_app(|a| a.extras.code = Some(Code { code: "482 913".into(), from: "Studio".into(), until: Instant::now() + Duration::from_secs(600) }));
}

/// Screenshot mode: made-up readings, so that no picture shows real ones.
pub fn shot() {
    let now = now();
    let today = now.div_euclid(DAY);
    with_app(|a| {
        let x = &mut a.extras;
        let g = |k: f32| (0..READINGS).map(|i| ((i as f32 * k).sin() * 0.28 + 0.42 + (i as f32 * k * 2.7).cos() * 0.14).clamp(0.02, 1.0)).collect::<Vec<_>>();
        x.load = Load { cpu: 0.37, memory: 0.61, memory_used: 10 << 30, memory_total: 16 << 30, disks: vec![load::Disk { letter: 'C', free: 212 << 30, total: 475 << 30 }, load::Disk { letter: 'D', free: 60 << 30, total: 931 << 30 }], down: 3_400_000, up: 260_000 };
        x.graphs = [g(0.31), g(0.07), g(0.23).into_iter().map(|v| v * 4e6).collect()];
        let day = |i: i64, code, high, low| weather::Day { day: today + i, code, high, low };
        x.weather = Some(Weather { degrees: 7, code: 2, daylight: true, days: vec![day(0, 2, 9, 3), day(1, 61, 8, 4), day(2, 3, 6, 1), day(3, 71, 1, -3), day(4, 0, 4, -2), day(5, 95, 5, 0)] });
        x.plans = Plans {
            todos: [("Send the invoice", false), ("Book the train", false), ("Water the plants", true), ("Reply to Ana", false)].iter().map(|(t, d)| Todo { text: t.to_string(), done: *d }).collect(),
            own: vec![Own { title: "Design review".into(), start: now + 25, length: 45 }, Own { title: "Dentist".into(), start: (today + 1) * DAY + 900, length: 60 }, Own { title: "Lena's birthday".into(), start: (today + 2) * DAY, length: 0 }],
        };
        let w = |label: &str, used, h: i64| limits::Window { label: label.into(), used, resets: Some(limits::unix_now() + h * 3600) };
        let acc = |id: &str, name: &str, email: &str, plan: &str, windows| Account { id: id.into(), name: name.into(), email: email.into(), plan: plan.into(), windows };
        x.limits = vec![
            acc("claude-00000001.json", "Claude", "ana.smith@mail.example", "Max 5x", vec![w("5 h", 0.42, 2), w("7 d", 0.63, 70)]),
            acc("claude-00000002.json", "Claude", "studio@work.example", "Pro", vec![w("5 h", 0.08, 3), w("7 d", 0.27, 120)]),
            acc(limits::CODEX, "Codex", "", "Plus", vec![w("5 h", 0.12, 4), w("7 d", 0.93, 30)]),
        ];
        let place = |tool, folder: &str, usual, email: &str, link| limits::Place { tool, folder: folder.into(), usual, email: email.into(), link };
        x.places = vec![
            place(limits::Tool::Claude, r"C:\Users\ana\.claude", true, "ana.smith@mail.example", limits::Link::Ours),
            place(limits::Tool::Claude, r"C:\Users\ana\.claude-lab", false, "lab@mail.example", limits::Link::Can),
            place(limits::Tool::Claude, r"C:\Users\ana\.claude-old", false, "", limits::Link::Other),
            place(limits::Tool::Codex, r"C:\Users\ana\.codex-work", false, "", limits::Link::Can),
        ];
        x.in_use = InUse { mic: vec!["Video call".into()], camera: vec!["Video call".into()] };
        x.timer = Some(Timer { ends: 0, total: 1500, held: Some(1123), name: "Tea".into() });
        super::quick::redraw(a);
    });
}

/// Five plans of four companies, for a picture.
pub fn shot_five() {
    with_app(|a| {
        let w = |label: &str, used, h: i64| limits::Window { label: label.into(), used, resets: Some(limits::unix_now() + h * 3600) };
        let acc = |id: &str, name: &str, email: &str, plan: &str, windows| Account { id: id.into(), name: name.into(), email: email.into(), plan: plan.into(), windows };
        a.extras.limits = vec![
            acc("claude-00000001.json", "Claude", "ana.smith@mail.example", "Max 5x", vec![w("5 h", 0.42, 2), w("7 d", 0.63, 70)]),
            acc("claude-00000002.json", "Claude", "studio@work.example", "Pro", vec![w("5 h", 0.08, 3), w("7 d", 0.27, 120)]),
            acc(limits::CODEX, "Codex", "", "Plus", vec![w("5 h", 0.12, 4), w("7 d", 0.93, 30)]),
            acc("opencode.json", "OpenCode", "", "Go", vec![w("5 h", 0.35, 1), w("7 d", 0.51, 96)]),
            acc("gemini.json", "Gemini", "", "AI Pro", vec![w("24 h", 0.18, 9)]),
        ];
        super::quick::redraw(a);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_asking_that_never_came_back_is_over() {
        let s = |n| Some(Duration::from_secs(n));
        assert!(asking(true, s(0)) && asking(true, s(30)), "Claude Code may take its time");
        assert!(!asking(true, s(90)) && !asking(true, s(4000)), "or the limits would never be asked for again");
        assert!(!asking(false, s(0)) && !asking(false, None));
    }

    #[test]
    fn a_timer_outlives_hull() {
        let t = read_timer("600000\n300\n\ntea", 400_000).unwrap();
        assert_eq!((t.total, t.name.as_str(), t.running()), (300, "tea", true));
        assert!(read_timer("600000\n300\n\ntea", 600_000 + 5 * 60_000).is_some(), "just over: still told");
        assert!(read_timer("600000\n300\n\ntea", 600_000 + 60 * 60_000).is_none());
        assert_eq!(read_timer("600000\n300\n42\n", i64::MAX / 2).unwrap().left(), 42, "held, it waits");
        assert!(read_timer("x", 0).is_none());
    }

    #[test]
    fn every_item_says_something() {
        let x = Extras::default();
        for id in ITEMS {
            let t = x.tell(id, true);
            assert!(!t.icon.is_empty());
            assert!(config::BAR_ITEMS.iter().any(|b| b.0 == id), "{id}");
        }
        assert!(!x.tell("event", true).nothing && x.tell("in-use", true).nothing);
        assert!(!x.tell("weather", true).nothing, "it says what is missing");
    }

    #[test]
    fn a_calendar_out_of_reach_keeps_its_events() {
        let e = |t: &str, from| Event { title: t.into(), start: 0, end: 1, all_day: false, from };
        let mut all = vec![e("old", 1), e("kept", 2)];
        let said = take_calendars(&mut all, vec![Ok(vec![e("new", 0)]), Err("not reached".into())]);
        assert_eq!(all, [e("kept", 2), e("new", 1)]);
        assert_eq!(said.as_deref(), Some("Calendar 2: not reached"));
        assert_eq!(take_calendars(&mut all, vec![Ok(vec![]), Ok(vec![])]), None);
        assert!(all.is_empty());
    }

    #[test]
    fn a_reading_is_drawn_when_it_says_something_else() {
        use config::Size;
        let t = |v: &str, g: f32| Tell { graph: vec![g], ..say(icon::CPU, v) };
        assert!(!differs(Size::Medium, &t("4%", 0.040), &t("4%", 0.041)));
        assert!(differs(Size::Medium, &t("4%", 0.04), &t("5%", 0.05)));
        assert!(differs(Size::Large, &t("4%", 0.040), &t("4%", 0.041)), "its graph moves");
    }

    #[test]
    fn the_newest_stays() {
        let (t, mut did) = (Turns::new(), Vec::new());
        let (a, b) = (t.take(), t.take());
        t.run(b, || did.push("b"));
        t.run(a, || did.push("a"));
        assert_eq!(did, ["b"]);
    }

    #[test]
    fn what_is_next() {
        let mut x = Extras::default();
        let own = |t: &str, start, length| Own { title: t.into(), start, length };
        x.plans.own = vec![own("later", 5000, 30), own("soon", 1010, 30), own("all day", 0, 0), own("over", 900, 30)];
        x.others = vec![Event { title: "theirs".into(), start: 1005, end: 1035, all_day: false, from: 1 }];
        assert_eq!(x.next(1000).unwrap().title, "theirs");
        assert_eq!(x.next(1011).unwrap().title, "soon", "it began a minute ago");
        assert_eq!(x.next(1100).unwrap().title, "all day", "nothing with a time is left today");
        assert_eq!(x.next(1500).unwrap().title, "later");
        let near = |start, all_day| nears(&Event { title: String::new(), start, end: start + 1, all_day, from: 0 }, 600, true);
        assert_eq!([near(600, false), near(625, false), near(900, false), near(0, true)].map(Option::unwrap), ["now", "25 min", "15:00", "Today"]);
        assert_eq!((near(DAY + 540, false).as_deref(), near(DAY, true).as_deref(), near(2 * DAY, false)), (Some("Tomorrow 09:00"), Some("Tomorrow"), None));
        assert_eq!(x.events(0, DAY).len(), 4);
        assert_eq!((day_said(20813, 20813), day_said(20815, 20813), day_said(20830, 20813)), ("Today".into(), "Mon".into(), "12 Jan".into()));
        assert_eq!((until(7100), until(40), until(400_000)), ("2 h".into(), "1 min".into(), "4 d".into()));
    }
}
