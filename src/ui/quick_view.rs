//! What the control centre looks like: the grid of controls (four columns, pages), and a page of its own for Wi-Fi,
//! Bluetooth, sound, screens and keyboard layouts. `quick` holds the state and does the work; this file only draws it and
//! says what is where.

use super::anim;
use super::config::{self, PAGE, Size};
use super::draw::{self, R, Text, icon, round, theme};
use super::line::Line;
use super::extras::{self, Tell};
use super::quick::{Act, Detail, Snapshot};
use super::update::Stage;
use crate::sys::{self, bt, extra, media::Now, mixer, status::RadioOn, wifi};

pub const W: f32 = 340.0;
/// Room around the panel for its shadow.
pub const M: f32 = 28.0;
pub const PAD: f32 = 16.0;
pub const INNER: f32 = W - PAD * 2.0;
/// Between controls, both ways.
const GAP: f32 = 8.0;
/// A small control: a tile with its icon over its name.
const TILE_H: f32 = 62.0;
/// A medium one: a card with its button, name and state.
const CARD_H: f32 = 56.0;
const EDIT_HEAD: f32 = 44.0;
/// The panel of hidden controls: its title, a control, and where one is dropped to hide it.
const SIDE_HEAD: f32 = 54.0;
const SIDE_ROW: f32 = 38.0;
const SIDE_DROP: f32 = 50.0;
/// The list's greatest height: the last row cut in half says that there is more.
const SIDE_MAX: f32 = SIDE_ROW * 7.5;
/// Between its two columns.
const SIDE_GAP: f32 = 4.0;
/// Between a page's list and its last row, and around that row.
const FOOT_GAP: f32 = 8.0;
/// The detail pages' header and their list's greatest height.
const HEAD_H: f32 = 40.0;
const LIST_MAX: f32 = 372.0;
const DETAIL_FOOT: f32 = FOOT_ROW + FOOT_GAP;
const FOOT_ROW: f32 = 32.0;
/// Between a page's list and the row under it: room instead of a line.
const LIST_END: f32 = 10.0;
/// The grid's foot: its height, and how far its buttons stay from the panel's corner.
const FOOT_H: f32 = 32.0;
const FOOT_END: f32 = 10.0;
/// The line above it while a newer Hull waits.
const UPDATE_H: f32 = 48.0;
/// The buttons that turn the PC off, under it.
const POWER_H: f32 = 36.0;
/// A line in a large tile.
const TILE_ROW: f32 = 30.0;
/// The most lines in one.
pub const MOST: usize = 4;

/// Everything the panel shows, copied out of the app before drawing.
pub struct View {
    pub snap: Snapshot,
    pub vol: Option<sys::audio::Volume>,
    pub bright: Option<u8>,
    pub media: Option<Now>,
    /// How long the song's title has been there, and how much longer than its room it is, once drawn (it runs, once).
    pub title_t: f64,
    pub title_over: std::cell::Cell<Option<f32>>,
    pub art: Option<std::sync::Arc<sys::image::Image>>,
    pub power: Option<sys::power::Mode>,
    pub power_x: f32,
    pub power_open: bool,
    pub armed: Option<Act>,
    pub hover: Option<Act>,
    pub pressed: Option<Act>,
    /// How far on each switch is (animated), by control.
    pub on: Vec<(&'static str, f32)>,
    pub controls: Vec<String>,
    pub page: usize,
    pub editing: bool,
    /// The control being moved (dimmed where it was), and where it would land.
    pub dragging: Option<String>,
    pub target: Option<usize>,
    pub nets: Option<Result<Vec<wifi::Net>, wifi::Why>>,
    /// The network or device opened in its list, the one being worked on, and what went wrong with one.
    pub sel: Option<String>,
    pub busy: Option<String>,
    pub busy_dev: Option<String>,
    pub scanning: bool,
    /// A saved network whose password is asked for again.
    pub retype: Option<String>,
    pub error: Option<(String, String)>,
    pub password: String,
    pub reveal: bool,
    pub devices: Option<Vec<bt::Device>>,
    pub found: Vec<bt::Device>,
    pub looking: bool,
    pub pin: Option<(String, bool)>,
    pub sound: mixer::Sound,
    pub pics: Vec<super::icons::Icon>,
    pub mic: Option<bool>,
    pub projection: Option<extra::Projection>,
    pub screens: u32,
    pub layouts: Vec<extra::Layout>,
    pub layout: Option<extra::Layout>,
    pub hotspot: Option<bool>,
    pub scroll: f32,
    /// The most the panel can be high here.
    pub room: f32,
    /// The page was opened by itself, from its item on the bar or the dock: there is nowhere to go back to.
    pub alone: bool,
    /// The hidden controls' list, scrolled; something dragged would be hidden if it were dropped now.
    pub side_scroll: f32,
    pub hiding: bool,
    /// How Claude Code is set up to say its limits.
    /// The screens that can be dimmed.
    pub lights: Vec<sys::monitors::Screen>,
    /// What the items that tell something say, and what their pages are made of (see `extras`).
    pub tells: Vec<(&'static str, Tell)>,
    pub load: sys::load::Load,
    pub graphs: [Vec<f32>; 3],
    pub weather: Option<sys::weather::Weather>,
    /// A timer is there (running or held).
    pub timer: bool,
    pub todos: Vec<sys::plans::Todo>,
    /// The one whose text is being changed.
    pub edit: Option<(usize, Line)>,
    pub events: Vec<sys::ics::Event>,
    pub limits: Vec<sys::limits::Account>,
    /// Whole addresses show; and Claude Code is connected, whether it has said anything yet or not.
    pub limit_emails: bool,
    pub limits_busy: bool,
    pub limit_waits: bool,
    /// The newer Hull that waits to be put in, and how that stands.
    pub update: Option<(sys::update::Version, Stage)>,
}

impl View {
    fn amount(&self, id: &str) -> f32 {
        self.on.iter().find(|o| o.0 == id).map(|o| o.1).unwrap_or(0.0)
    }
    fn hot(&self, a: Act) -> bool {
        self.hover == Some(a)
    }
    fn tell(&self, id: &str) -> Option<&Tell> {
        self.tells.iter().find(|t| t.0 == id).map(|t| &t.1)
    }
}

pub fn radio_on(r: Option<RadioOn>) -> bool {
    r == Some(RadioOn::On)
}

// ------------------------------------------------------------------------------------------------------------------ grid

/// A control in its place.
#[derive(Clone, Debug)]
pub struct Placed {
    /// Its place among the settings' entries.
    pub at: usize,
    pub id: String,
    pub size: Size,
    pub r: R,
}

fn span(s: Size) -> usize {
    match s {
        Size::Small => 1,
        Size::Medium => 2,
        _ => 4,
    }
}

/// How high a control is; `lines`: of a large tile with a list, how many it has.
fn height_of(id: &str, s: Size, lines: usize) -> f32 {
    let n = lines.min(MOST) as f32;
    match (s, id) {
        (Size::Small, _) => TILE_H,
        (Size::Medium, _) => CARD_H,
        (Size::Large, "media") => 56.0,
        (Size::Large, "cpu" | "memory" | "disk" | "network") => 44.0,
        (Size::Large, _) => 40.0,
        (Size::Full, "media") => 132.0,
        (Size::Full, "weather") => 52.0 + 86.0,
        (Size::Full, "timer") => 52.0 + 42.0,
        (Size::Full, "limits") => 46.0 + 24.0 * n + 8.0,
        (Size::Full, "volume") => 40.0 + GAP + TILE_ROW * n.min(3.0) + 8.0,
        (Size::Full, "mixer") => 44.0 + 32.0 * 4.0 + 6.0,
        (Size::Full, _) => 48.0 + TILE_ROW * n + 6.0,
    }
}

/// How many pages the entries make. Pure.
pub fn pages(entries: &[String]) -> usize {
    entries.iter().filter(|e| *e == PAGE).count() + 1
}

/// Where one page's entries begin and end among all of them. Pure.
pub fn page_range(entries: &[String], page: usize) -> (usize, usize) {
    let breaks: Vec<usize> = entries.iter().enumerate().filter(|(_, e)| *e == PAGE).map(|(i, _)| i).collect();
    let from = if page == 0 { 0 } else { breaks.get(page - 1).map(|b| b + 1).unwrap_or(entries.len()) };
    (from, breaks.get(page).copied().unwrap_or(entries.len()))
}

/// Lays one page's controls out from (x0, y0) across `inner`, in their order, on four columns: each takes the next place
/// that it fits in its row, else a new row, and those of a row are as high as each other. `lines`: how many lines a control has for a large tile, None when it has nothing to show now. Returns the places and
/// the bottom. Pure.
pub fn layout(entries: &[String], page: usize, x0: f32, y0: f32, inner: f32, lines: impl Fn(&str) -> Option<usize>) -> (Vec<Placed>, f32) {
    let (from, to) = page_range(entries, page);
    let col_w = (inner - GAP * 3.0) / 4.0;
    let mut out: Vec<Placed> = Vec::new();
    let (mut y, mut col, mut row_h) = (y0, 0usize, 0.0f32);
    for (i, e) in entries.iter().enumerate().take(to).skip(from) {
        let Some((c, size)) = config::control_entry(e) else { continue };
        let Some(lines) = lines(c.id) else { continue };
        let n = span(size);
        if col + n > 4 {
            y += row_h + GAP;
            (col, row_h) = (0, 0.0);
        }
        let h = height_of(c.id, size, lines);
        let w = col_w * n as f32 + GAP * (n - 1) as f32;
        out.push(Placed { at: i, id: c.id.to_string(), size, r: R::new(x0 + col as f32 * (col_w + GAP), y, w, h) });
        col += n;
        row_h = row_h.max(h);
        out.iter_mut().rev().take_while(|p| p.r.y == y).for_each(|p| p.r.h = row_h);
    }
    (out, if col > 0 { y + row_h } else { y })
}

/// The place an entry dropped at (x, y) takes: before the first control the point is above or to the left of (in reading
/// order), else the page's end. Pure.
pub fn place_for(placed: &[Placed], end: usize, x: f32, y: f32) -> usize {
    placed.iter().find(|p| y < p.r.y || (y < p.r.bottom() && x < p.r.cx())).map(|p| p.at).unwrap_or(end)
}

/// The controls not in the control centre now (offered while editing).
fn missing(v: &View) -> Vec<usize> {
    (0..config::CONTROLS.len()).filter(|i| !v.controls.iter().any(|x| config::entry_id(x) == config::CONTROLS[*i].id)).collect()
}

pub fn lines(v: &View, id: &str) -> Option<usize> {
    let shows = v.editing
        || match id {
            "brightness" => v.bright.is_some(),
            "media" => v.media.is_some(),
            "power" => v.power.is_some(),
            "battery" => v.snap.battery.is_some(),
            "mic" => v.mic.is_some(),
            _ => true,
        };
    // No taller than its list; with an empty one there is a sentence, on two lines.
    let n = match id {
        "limits" => v.limits.len(),
        "todo" => v.todos.len(),
        "event" => v.events.len(),
        "volume" => v.sound.outputs.len(),
        _ => MOST,
    };
    shows.then_some(if n == 0 { 2 } else { n.min(MOST) })
}

/// The grid page that shows: (the panel's height, how tall its controls are, how much of them shows). They scroll when the
/// screen has no room for all.
pub fn grid_height(v: &View) -> (f32, f32, f32) {
    let head = PAD + if v.editing { EDIT_HEAD } else { 0.0 };
    let (_, bottom) = layout(&v.controls, v.page, 0.0, 0.0, INNER, |id| lines(v, id));
    let all = bottom.max(if v.editing { 56.0 } else { 0.0 });
    let dots = v.editing || pages(&v.controls) > 1;
    let foot = match (v.editing, dots) {
        (true, _) => 14.0 + 20.0,
        // The dots, and the row under them.
        (_, true) => 10.0 + 14.0,
        _ => 10.0,
    } + if v.update.is_some() { UPDATE_H + GAP } else { 0.0 }
        + if v.editing { 0.0 } else { FOOT_H + if v.power_open { GAP + POWER_H + PAD } else { FOOT_END } };
    let shown = all.min((v.room - head - foot).max(120.0));
    (head + shown + foot, all, shown)
}

/// The panel of hidden controls: (its height, how tall its list is, how much of it shows), `room` at most.
pub fn side_height(v: &View, room: f32) -> (f32, f32, f32) {
    let list = missing(v).len().div_ceil(2) as f32 * SIDE_ROW;
    let shown = list.min(SIDE_MAX).min((room - SIDE_HEAD - SIDE_DROP - PAD).max(SIDE_ROW));
    (SIDE_HEAD + shown + SIDE_DROP + PAD, list, shown)
}

/// What a control is for, in a few words.
fn about(id: &str) -> &'static str {
    match id {
        "wifi" => "Networks, on and off",
        "bluetooth" => "Devices, on and off",
        "airplane" => "Wi-Fi and Bluetooth off",
        "dnd" => "Holds notifications back",
        "dark" => "Dark or light windows",
        "awake" => "The screen stays on",
        "nightlight" => "Warmer colours at night",
        "hullsettings" => "Opens Hull's settings",
        "power" => "Longer battery or more speed",
        "brightness" => "A slider for the screen",
        "volume" => "A slider for the sound",
        "media" => "What plays, and its buttons",
        "mixer" => "A slider for each app",
        "mic" => "Mutes the microphone",
        "project" => "What a second screen shows",
        "cast" => "Shows this on a wireless screen",
        "keyboard" => "The language you type in",
        "hotspot" => "Shares this PC's internet",
        "screenshot" => "Takes a part of the screen",
        "record" => "Films the screen",
        "color-picker" => "Copies any colour you see",
        "lock" => "Locks this PC",
        "battery" => "How full it is",
        "accessibility" => "Windows' own options",
        "cpu" => "How busy the processor is",
        "memory" => "How much of it is used",
        "disk" => "How much is free",
        "network" => "Down and up, right now",
        "weather" => "Now, and the days to come",
        "timer" => "Counts down and tells you",
        "event" => "What is next in your calendar",
        "todo" => "What is left to do",
        "limits" => "What is left of an AI plan",
        _ => "",
    }
}

/// Only what of a list shows inside `clip` can be pressed.
fn clipped(own: Vec<(R, Act)>, clip: R) -> impl Iterator<Item = (R, Act)> {
    own.into_iter().filter_map(move |(r, a)| {
        let (t, b) = (r.y.max(clip.y), r.bottom().min(clip.bottom()));
        (b > t).then_some((R::new(r.x, t, r.w, b - t), a))
    })
}

/// How far a list that is `all` tall is scrolled, in the `clip` that shows of it, along `x`.
fn thumb(c: &mut draw::Canvas, x: f32, clip: R, all: f32, scroll: f32) {
    if all > clip.h + 1.0 {
        let th = (clip.h * clip.h / all).max(24.0);
        let ty = clip.y + (clip.h - th) * (scroll / (all - clip.h)).clamp(0.0, 1.0);
        c.rrect(x, ty, 3.0, th, 1.5, theme::fill_hover().alpha(2.0));
    }
}

fn press_scale(v: &View, act: Act) -> f32 {
    if v.pressed == Some(act) { 0.97 } else { 1.0 }
}

/// What a button-like control shows and does.
struct Spec {
    icon: &'static str,
    label: &'static str,
    sub: String,
    /// A switch (its amount on), or not.
    on: Option<f32>,
    detail: Option<Detail>,
}

fn onoff(b: bool) -> String {
    if b { "On".into() } else { "Off".into() }
}

fn spec(v: &View, id: &str) -> Spec {
    let label = config::control(id).map(|c| c.label).unwrap_or("");
    let s = |icon: &'static str, sub: String, switch: bool| Spec { icon, label, sub, on: switch.then(|| v.amount(id)), detail: Detail::of(id) };
    let radio = |r: Option<RadioOn>| match r {
        Some(RadioOn::On) => "On".to_string(),
        Some(RadioOn::Missing) => "None".into(),
        _ => "Off".into(),
    };
    match id {
        "wifi" => {
            let on = radio_on(v.snap.wifi);
            let name = v.snap.network.as_ref().filter(|n| n.wifi && on).map(|n| n.name.clone());
            s(if on { icon::WIFI } else { icon::WIFI_OFF }, name.unwrap_or_else(|| radio(v.snap.wifi)), true)
        }
        "bluetooth" => {
            let on = radio_on(v.snap.bluetooth);
            let names: Vec<&str> = v.devices.iter().flatten().filter(|d| d.connected && on).map(|d| d.name.as_str()).collect();
            let sub = match names.len() {
                0 => radio(v.snap.bluetooth),
                1 => names[0].to_string(),
                n => format!("{n} devices"),
            };
            s(icon::BLUETOOTH, sub, true)
        }
        "airplane" => s(icon::PLANE, onoff(v.amount(id) > 0.5), true),
        "dnd" => s(if v.amount(id) > 0.5 { icon::DND_F } else { icon::DND }, onoff(v.amount(id) > 0.5), true),
        "dark" => s(icon::CONTRAST, onoff(v.amount(id) > 0.5), true),
        "awake" => s(icon::CUP, onoff(v.amount(id) > 0.5), true),
        "hotspot" => s(icon::HOTSPOT, v.hotspot.map(onoff).unwrap_or_else(|| "Off".into()), true),
        "mic" => s(if v.mic == Some(true) { icon::MIC_OFF } else { icon::MIC }, if v.mic == Some(true) { "Muted".into() } else { "On".into() }, true),
        "nightlight" => s(icon::SUNSET, "Windows".into(), false),
        "hullsettings" => s(icon::SLIDERS, "Open".into(), false),
        "mixer" => s(icon::MIXER, match v.sound.apps.iter().filter(|a| !a.path.is_empty()).count() { 0 => "Sound".into(), 1 => "1 app".into(), n => format!("{n} apps") }, false),
        "project" => s(icon::PROJECT, v.projection.and_then(|p| extra::PROJECTIONS.iter().find(|x| x.0 == p)).map(|x| x.2.to_string()).unwrap_or_else(|| "Screens".into()), false),
        "cast" => s(icon::CAST, "Wireless".into(), false),
        "keyboard" => s(icon::KEYBOARD, v.layout.as_ref().map(|l| l.short.clone()).unwrap_or_default(), false),
        "screenshot" => s(icon::CROP, "Choose area".into(), false),
        "record" => s(icon::RECORD, "Snipping Tool".into(), false),
        "color-picker" => s(icon::DROPPER, "Any colour".into(), false),
        "lock" => s(icon::LOCK, "Now".into(), false),
        "accessibility" => s(icon::PERSON, "Windows".into(), false),
        _ if extras::is_mine(id) => match v.tell(id) {
            Some(t) => s(t.icon, t.sub.lines().next().unwrap_or("").to_string(), false),
            None => s(icon::SETTINGS, String::new(), false),
        },
        "battery" => {
            let sub = match v.snap.battery {
                Some(b) if b.charging => "Charging".to_string(),
                Some(b) if b.on_ac => "Plugged in".into(),
                Some(_) => "On battery".into(),
                None => "None".into(),
            };
            s(icon::BATTERY, sub, false)
        }
        _ => s(icon::SETTINGS, String::new(), false),
    }
}

/// What a small tile says under its icon: how things stand where that is more than on or off, else its name, short enough
/// for a quarter of the panel. The tip has both in full (see [`about_now`]).
fn brief(v: &View, id: &str, sp: &Spec) -> String {
    let told = || v.tell(id).map(|t| t.value.clone()).filter(|s| !s.is_empty());
    let name = match id {
        "dnd" => "Quiet",
        "dark" => "Dark",
        "awake" => "Awake",
        "mic" if v.mic == Some(true) => "Muted",
        "mic" => "Mic",
        "hullsettings" => "Settings",
        "mixer" => "Mixer",
        "keyboard" => "Keyboard",
        "hotspot" => "Hotspot",
        "record" => "Record",
        "color-picker" => "Colour",
        "accessibility" => "Accessible",
        "event" => "No events",
        "limits" => "AI limits",
        "disk" => "Disk",
        _ => sp.label,
    };
    match id {
        // Whom it is connected to, when there is room for the name.
        "wifi" | "bluetooth" if sp.on.unwrap_or(0.0) > 0.5 && !matches!(sp.sub.as_str(), "On" | "Off" | "None") && draw::measure(&sp.sub, &tile_text()) <= TILE_TEXT => sp.sub.clone(),
        "keyboard" if !sp.sub.is_empty() => sp.sub.clone(),
        "project" => match v.projection {
            Some(extra::Projection::PcOnly) => "PC only".into(),
            Some(extra::Projection::SecondOnly) => "Second only".into(),
            Some(_) => sp.sub.clone(),
            None => name.into(),
        },
        "battery" => sp.sub.clone(),
        "todo" if !v.todos.is_empty() => told().map(|n| format!("{n} to do")).unwrap_or_else(|| "All done".into()),
        "todo" => "To do".into(),
        _ if extras::is_mine(id) => told().unwrap_or_else(|| name.into()),
        _ => name.into(),
    }
}

/// A small tile's name in full, and how it is now: "Do not disturb: off".
pub fn about_now(v: &View, id: &str) -> String {
    let sp = spec(v, id);
    let sub = match id {
        "battery" => v.snap.battery.and_then(|b| b.percent).map(|p| format!("{p}%, {}", sp.sub)).unwrap_or(sp.sub),
        "keyboard" => v.layout.as_ref().map(|l| l.language.clone()).unwrap_or(sp.sub),
        "limits" | "disk" | "network" | "memory" => v.tell(id).map(|t| t.sub.clone()).unwrap_or(sp.sub),
        _ => sp.sub,
    };
    if sub.is_empty() { sp.label.into() } else { format!("{}: {sub}", sp.label) }
}

/// The room for a small tile's words, and how they look.
const TILE_TEXT: f32 = (INNER - GAP * 3.0) / 4.0 - 8.0;
fn tile_text() -> Text {
    Text::new(11.5, theme::text()).w(500).center().num()
}

/// One line of text, a little smaller where that makes it fit (large text, a long word); one far too long is cut off.
fn fitted(c: &mut draw::Canvas, s: &str, r: R, t: Text) {
    let k = r.w / draw::measure(s, &t).max(1.0);
    let t = if (0.76..1.0).contains(&k) { Text { size: t.size * k, ..t } } else { t };
    c.text(s, if t.align == 1 { r.x - 1.0 } else { r.x }, r.y, r.w + 2.0, r.h, &t);
}

/// A control's name over how it is, around the middle of `r`. The lines' boxes overlap: large text is not cut off.
fn name_and_state(c: &mut draw::Canvas, name: &str, state: &str, r: R) {
    fitted(c, name, R::new(r.x, r.cy() - 20.5, r.w, 22.0), Text::new(12.5, theme::text()).w(600));
    c.text(state, r.x, r.cy() - 2.0, r.w, 22.0, &Text::new(11.5, theme::muted()).num());
}

/// What a press on a control does, but for the switch on it: its page when it has both, else what the control does.
fn body_of(id: &'static str, sp: &Spec) -> Act {
    sp.detail.filter(|_| sp.on.is_some()).map(Act::Open).unwrap_or(Act::Toggle(id))
}

/// A switch that is on: its colour, and that of what lies on it. A muted microphone is a warning, not a switch that is on.
fn lit(id: &str) -> (draw::Color, draw::Color) {
    let red = if theme::light() { theme::empty() } else { theme::DANGER };
    if id == "mic" { (red.alpha(0.18), red) } else { (theme::accent(), theme::on_accent()) }
}

/// The button of a control, with its icon.
fn button_of(c: &mut draw::Canvas, v: &View, act: Act, sp: &Spec, b: R, size: f32) {
    let on = sp.on.unwrap_or(0.0);
    let id = if let Act::Toggle(id) = act { id } else { "" };
    let (full, over) = lit(id);
    c.with_transform(press_scale(v, act), b.cx(), b.cy(), 0.0, 0.0, |c| {
        let off = if v.hot(act) { theme::fill_sel().alpha(1.6) } else { theme::fill_sel() };
        c.knob(b.cx(), b.cy(), b.w / 2.0, off.lerp(full, on), None);
        c.icon(sp.icon, b.cx(), b.cy(), size, theme::text().lerp(over, on), 1.8);
    });
    level_ring(c, v, id, b);
}

/// How full it is, around its icon.
fn level_ring(c: &mut draw::Canvas, v: &View, id: &str, b: R) {
    if let Some((l, warn)) = v.tell(id).and_then(|t| Some((t.level?, t.warn))) {
        c.knob_arc(b.cx(), b.cy(), b.w / 2.0, b.w / 2.0 - 1.0, l, if warn { theme::low() } else { theme::accent() }, 2.2);
    }
}

/// A small control: one tile with its icon over a word. A switch that also has a page opens that from the word.
fn tile(c: &mut draw::Canvas, v: &View, id: &'static str, r: R, hits: &mut Vec<(R, Act)>) {
    let sp = spec(v, id);
    let (act, body) = (Act::Toggle(id), body_of(id, &sp));
    let on = sp.on.unwrap_or(0.0);
    let (full, over) = lit(id);
    let word = R::new(r.x + 4.0, r.bottom() - 28.0, r.w - 8.0, 24.0);
    c.with_transform(if v.pressed == Some(body) { press_scale(v, body) } else { press_scale(v, act) }, r.cx(), r.cy(), 0.0, 0.0, |c| {
        let hot = v.hot(act);
        let lit = if hot { full.alpha(0.88) } else { full };
        c.rrect(r.x, r.y, r.w, r.h, round::CARD, if hot { theme::fill_hover() } else { theme::fill() }.lerp(lit, on));
        let warn = v.tell(id).is_some_and(|t| t.warn);
        // A radio that this PC has not is no more than a picture.
        let gone = matches!((id, v.snap.wifi, v.snap.bluetooth), ("wifi", Some(RadioOn::Missing), _) | ("bluetooth", _, Some(RadioOn::Missing)));
        let col = if gone { theme::faint() } else { theme::text().lerp(over, on) };
        let (cx, cy) = (r.cx(), r.y + 22.0);
        if id == "battery" {
            battery_tile(c, v, r);
        } else if v.tell(id).is_some_and(|t| t.level.is_some()) {
            let b = R::new(cx - 14.0, cy - 14.0, 28.0, 28.0);
            c.knob(cx, cy, 14.0, theme::fill(), None);
            c.icon(sp.icon, cx, cy, 14.0, col, 1.8);
            level_ring(c, v, id, b);
        } else {
            c.icon(sp.icon, cx, cy, 20.0, col, 1.8);
        }
        if body != act && v.hot(body) {
            c.rrect(word.x, word.y, word.w, word.h, round::ROW, theme::text().lerp(over, on).alpha(0.14));
        }
        fitted(c, &brief(v, id, &sp), R::new(r.x + 4.0, r.bottom() - 25.0, r.w - 8.0, 18.0), tile_text().color(if warn { theme::low() } else { col }));
    });
    if body != act {
        hits.push((word, body));
    }
    hits.push((r, act));
}

/// The charge in its tile: filled from the bottom as far as there is charge, with its number.
fn battery_tile(c: &mut draw::Canvas, v: &View, r: R) {
    let (p, col) = charge_of(v);
    let h = (r.h * p.unwrap_or(0) as f32 / 100.0).round();
    c.with_clip(r.x, r.y, r.w, r.h, round::CARD, 1.0, |c| c.rect(r.x, r.bottom() - h, r.w, h, col));
    let t = p.map(|p| format!("{p}%")).unwrap_or_else(|| "–".into());
    c.text(&t, r.x, r.y + 10.0, r.w, 24.0, &Text::new(17.0, theme::text()).w(600).num().center());
}

/// The battery's charge, and the colour of that much of its tile.
fn charge_of(v: &View) -> (Option<u8>, draw::Color) {
    use super::topbar::{Charge, charge, charge_colour};
    let p = v.snap.battery.and_then(|b| b.percent);
    let state = v.snap.battery.and_then(|b| b.percent.map(|p| charge(p, b))).unwrap_or(Charge::Plenty);
    // The accent is for what is switched on.
    (p, charge_colour(state).alpha(if state == Charge::Plenty { 0.14 } else { 0.34 }))
}

/// A large tile of something that is read all the time: its name, its number, and how it went.
fn load_tile(c: &mut draw::Canvas, v: &View, id: &'static str, r: R, hits: &mut Vec<(R, Act)>) {
    let Some(t) = v.tell(id) else { return };
    let act = Act::Toggle(id);
    c.card(r, round::CARD, v.hot(act), 0.0);
    let label = config::control(id).map(|c| c.label).unwrap_or("");
    let col = if t.warn { theme::low() } else { theme::accent() };
    // All on one line, as on its page.
    let name = Text::new(12.5, theme::text()).w(600);
    let x = r.x + 40.0;
    let after = x + draw::measure(label, &name) + 10.0;
    let g = R::new(r.right() - 110.0, r.y + 11.0, 96.0, r.h - 22.0);
    // "10.0 of 16.0 GB", "212 GB free": what there is room for.
    let sub = match id {
        "memory" => used_of(&v.load),
        "disk" => t.sub.split(" on ").next().unwrap_or("").to_string(),
        _ => t.sub.clone(),
    };
    c.icon(t.icon, r.x + 21.0, r.cy(), 17.0, theme::text_2(), 1.7);
    c.text(label, x, r.y, 120.0, r.h, &name);
    c.text(&sub, after, r.y, g.x - after - 8.0, r.h, &Text::new(11.5, theme::muted()).num());
    match id {
        "disk" => meter(c, R::new(g.x, r.cy() - 3.0, g.w, 6.0), t.level.unwrap_or(0.0), col),
        "network" => c.bars(g, &extras::scaled(&t.graph), col.alpha(0.85)),
        _ => c.bars(g, &t.graph, col.alpha(0.85)),
    }
    hits.push((r, act));
}

/// "10.0 of 16.0 GB": the unit once, where it is the same.
fn used_of(l: &sys::load::Load) -> String {
    let (used, all) = (sys::load::size(l.memory_used), sys::load::size(l.memory_total));
    let used = used.split_once(' ').filter(|(_, u)| all.ends_with(u)).map(|(n, _)| n.to_string()).unwrap_or(used);
    format!("{used} of {all}")
}

/// How full something is, as a line.
fn meter(c: &mut draw::Canvas, r: R, part: f32, col: draw::Color) {
    c.rrect(r.x, r.y, r.w, r.h, r.h / 2.0, theme::fill_sel().alpha(1.6));
    if part > 0.0 {
        c.rrect(r.x, r.y, (r.w * part.min(1.0)).max(r.h), r.h, r.h / 2.0, col);
    }
}

/// One day of the weather, in a column.
fn day_column(c: &mut draw::Canvas, d: &sys::weather::Day, today: i64, r: R) {
    // "Tomorrow" is too long for a column: the day's name, as for the others.
    let name = if d.day == today { "Today".into() } else { extras::day_said(d.day, today - 1) };
    c.text(&name, r.x, r.y, r.w, 16.0, &Text::new(11.0, theme::muted()).w(500).center());
    c.icon(extras::sky_icon(d.code, true), r.cx(), r.y + 31.0, 20.0, theme::text_2(), 1.6);
    c.text(&format!("{}°", d.high), r.x, r.y + 46.0, r.w, 16.0, &Text::new(12.0, theme::text()).w(600).num().center());
    c.text(&format!("{}°", d.low), r.x, r.y + 61.0, r.w, 15.0, &Text::new(11.0, theme::muted()).num().center());
}

fn todo_row(c: &mut draw::Canvas, v: &View, i: usize, r: R, hits: &mut Vec<(R, Act)>) {
    let Some(t) = v.todos.get(i) else { return };
    let (act, drop, edit) = (Act::Todo(i), Act::TodoDrop(i), Act::TodoEdit(i));
    let line = v.edit.as_ref().filter(|e| e.0 == i).map(|e| &e.1);
    let hot = line.is_none() && (v.hot(act) || v.hot(drop) || v.hot(edit));
    row_bg(c, r, hot, false);
    let b = R::new(r.x + 10.0, r.cy() - 8.0, 16.0, 16.0);
    if t.done {
        c.rrect(b.x, b.y, b.w, b.h, 5.0, theme::accent());
        c.icon(icon::CHECK, b.cx(), b.cy(), 12.0, theme::on_accent(), 2.4);
    } else {
        c.rrect(b.x, b.y, b.w, b.h, 5.0, theme::fill_sel().alpha(if hot { 2.6 } else { 1.8 }));
    }
    let mut small = |c: &mut draw::Canvas, at: f32, ic: &'static str, size: f32, act: Act| {
        let x = R::new(r.right() - at, r.cy() - 12.0, 24.0, 24.0);
        if v.hot(act) {
            c.rrect(x.x, x.y, x.w, x.h, round::CHIP, theme::fill_sel());
        }
        c.icon(ic, x.cx(), x.cy(), size, if v.hot(act) { theme::text() } else { theme::muted() }, 1.8);
        hits.push((x, act));
    };
    if let Some(l) = line {
        // Changed where it stands: its words stay where they were.
        small(c, 30.0, icon::CHECK, 13.0, edit);
        let f = R::new(r.x + 30.0, r.y + 1.0, r.w - 30.0 - 34.0, r.h - 2.0);
        c.field(f, false, true);
        l.draw(c, todo_words(f), &todo_t());
        hits.extend([(f, Act::TodoType(i)), (R::new(r.x, r.y, 30.0, r.h), act)]);
        return;
    }
    let text = if t.done { todo_t().color(theme::faint()) } else { todo_t() };
    let w = r.w - 36.0 - if hot { 58.0 } else { 12.0 };
    c.text(&t.text, r.x + 36.0, r.y, w, r.h, &text);
    if t.done {
        let tw = draw::measure(&t.text, &text).min(w);
        c.rect(r.x + 36.0, r.cy(), tw, 1.0, theme::faint());
    }
    if hot {
        small(c, 30.0, icon::CLOSE, 10.0, drop);
        small(c, 55.0, icon::PENCIL, 13.0, edit);
    }
    hits.push((r, act));
}

fn todo_t() -> Text {
    Text::new(12.5, theme::text())
}
/// Where the words are in the field one is changed in.
fn todo_words(f: R) -> R {
    R::new(f.x + 6.0, f.y, f.w - 12.0, f.h)
}
/// The caret goes where the field `f` was clicked.
pub fn todo_click(l: &mut Line, f: R, x: f32) {
    let w = todo_words(f);
    l.click(x - w.x, w.w, &todo_t());
}

fn event_row(c: &mut draw::Canvas, e: &sys::ics::Event, r: R) {
    let day = extras::day_said(e.start.div_euclid(sys::when::DAY), extras::now().div_euclid(sys::when::DAY));
    let when = if e.all_day { day } else { format!("{day} {}", sys::ics::time_said(e.start, config::get().clock_24h)) };
    c.rrect(r.x + 12.0, r.y + 7.0, 3.0, r.h - 14.0, 1.5, if e.from == 0 { theme::accent() } else { theme::faint() });
    let t = Text::new(11.5, theme::muted()).num();
    let w = draw::measure(&when, &t);
    c.text(&e.title, r.x + 24.0, r.y, r.w - 24.0 - w - 22.0, r.h, &Text::new(12.5, theme::text()));
    c.text(&when, r.right() - w - 12.0, r.y, w + 2.0, r.h, &t);
}

/// One limit of a plan: its name, how much is used, and when it starts over. As wide as there is room.
fn limit_cell(c: &mut draw::Canvas, w: &sys::limits::Window, r: R) {
    let warn = w.used > 0.9;
    let col = if warn { theme::low() } else { theme::text() };
    let t = Text::new(11.5, theme::muted());
    let from = (draw::measure(&w.label, &t) + 8.0).clamp(26.0, r.w * 0.4);
    c.text(&w.label, r.x, r.y, from - 4.0, r.h, &t);
    let resets = w.resets.map(|t| extras::until(t - sys::limits::unix_now())).unwrap_or_default();
    let m = R::new(r.x + from, r.cy() - 2.5, r.w - from - 66.0, 5.0);
    meter(c, m, w.used, if warn { theme::low() } else { theme::accent() });
    c.text(&extras::percent(w.used), m.right(), r.y, 34.0, r.h, &Text::new(11.5, col).w(600).num().right());
    c.text(&resets, r.right() - 34.0, r.y, 34.0, r.h, &Text::new(10.5, theme::muted()).num().right());
}

/// Two limits beside each other; one that is alone has the line.
fn limit_pair(c: &mut draw::Canvas, pair: &[sys::limits::Window], r: R) {
    const BETWEEN: f32 = 22.0;
    let w = if pair.len() > 1 { (r.w - BETWEEN) / 2.0 } else { r.w };
    for (i, l) in pair.iter().enumerate() {
        limit_cell(c, l, R::new(r.x + i as f32 * (w + BETWEEN), r.y, w, r.h));
    }
}

fn timer_buttons(c: &mut draw::Canvas, v: &View, r: R, hits: &mut Vec<(R, Act)>) {
    let paused = v.tell("timer").is_some_and(|t| t.sub.ends_with("paused"));
    let all: Vec<(Act, String, bool)> = if v.timer {
        vec![(Act::TimerHold, if paused { "Go on" } else { "Pause" }.into(), paused), (Act::TimerMore, "+1 min".into(), false), (Act::TimerStop, "Stop".into(), false)]
    } else {
        [5u32, 10, 15, 25, 45].iter().map(|m| (Act::Timer(m * 60), format!("{m} min"), false)).collect()
    };
    let w = (r.w - 6.0 * (all.len() - 1) as f32) / all.len() as f32;
    for (i, (act, label, strong)) in all.into_iter().enumerate() {
        let b = R::new(r.x + i as f32 * (w + 6.0), r.y, w, r.h);
        pill(c, v, act, &label, b, strong, act == Act::TimerStop);
        hits.push((b, act));
    }
}

/// The big tiles of what tells something.
fn full_tile(c: &mut draw::Canvas, v: &View, id: &'static str, r: R, hits: &mut Vec<(R, Act)>) {
    c.card(r, round::CARD, false, 0.0);
    head_row(c, v, id, r, hits);
    let note = |c: &mut draw::Canvas, s: &str| c.text(s, r.x + 12.0, r.y + 52.0, r.w - 24.0, r.h - 60.0, &Text::new(12.0, theme::muted()).center().wrap());
    let top = r.y + 52.0;
    match id {
        "weather" => match &v.weather {
            Some(w) => {
                c.text(&format!("{}°", w.degrees), r.right() - 96.0, r.y + 6.0, 64.0, 36.0, &Text::new(22.0, theme::text()).w(600).num().right());
                let n = w.days.len().min(6);
                let cw = (r.w - 16.0) / n.max(1) as f32;
                for (i, d) in w.days.iter().take(6).enumerate() {
                    day_column(c, d, w.days[0].day, R::new(r.x + 8.0 + i as f32 * cw, top + 4.0, cw, 78.0));
                }
            }
            None => note(c, "Click to choose a town"),
        },
        "timer" => timer_buttons(c, v, R::new(r.x + 10.0, top, r.w - 20.0, 30.0), hits),
        "todo" => {
            // What is left to do first.
            let mut order: Vec<usize> = (0..v.todos.len()).filter(|i| !v.todos[*i].done).collect();
            order.extend((0..v.todos.len()).filter(|i| v.todos[*i].done));
            if order.is_empty() {
                note(c, "Nothing to do. Type + in the search to add something.");
            }
            for (k, i) in order.into_iter().take(4).enumerate() {
                todo_row(c, v, i, R::new(r.x + 4.0, r.y + 48.0 + k as f32 * TILE_ROW, r.w - 8.0, TILE_ROW), hits);
            }
        }
        "event" => {
            if v.events.is_empty() {
                note(c, "Nothing this week");
            }
            for (k, e) in v.events.iter().take(4).enumerate() {
                event_row(c, e, R::new(r.x + 2.0, r.y + 48.0 + k as f32 * TILE_ROW, r.w - 4.0, TILE_ROW));
            }
        }
        _ => {
            if v.limits.is_empty() {
                note(c, "Not set up yet. Click to see how.");
            }
            for (k, a) in v.limits.iter().take(4).enumerate() {
                let r = R::new(r.x + 10.0, r.y + 46.0 + k as f32 * 24.0, r.w - 20.0, 24.0);
                c.company(&a.name, r.x + 8.0, r.cy(), 14.0);
                limit_pair(c, &a.windows[..a.windows.len().min(2)], R::new(r.x + 24.0, r.y, r.w - 24.0, r.h));
            }
        }
    }
}

/// One control, drawn in its place.
fn draw_control(c: &mut draw::Canvas, v: &View, p: &Placed, hits: &mut Vec<(R, Act)>) {
    let r = p.r;
    let id = config::control(&p.id).map(|c| c.id).unwrap_or("");
    match (id, p.size) {
        ("power", _) => power_mode(c, v, r, p.size, hits),
        ("brightness" | "volume", Size::Large | Size::Medium) => {
            // Its own page is a button beside it; the brightness has one when there are several screens.
            if p.size == Size::Large && (id == "volume" || v.lights.len() > 1) {
                slider(c, v, id, R::new(r.x, r.y, r.w - 48.0, r.h), hits);
                let b = R::new(r.right() - 40.0, r.y, 40.0, 40.0);
                let act = Act::Open(if id == "volume" { Detail::Sound } else { Detail::Screens });
                c.with_transform(press_scale(v, act), b.cx(), b.cy(), 0.0, 0.0, |c| {
                    c.card(b, b.h / 2.0, v.hot(act), 0.0);
                    c.icon(if id == "volume" { icon::MIXER } else { icon::DESKTOP }, b.cx(), b.cy(), 17.0, theme::text_2(), 1.7);
                });
                hits.push((b, act));
            } else {
                slider(c, v, id, r, hits);
            }
        }
        ("volume", _) => {
            slider(c, v, id, R::new(r.x, r.y, r.w, 40.0), hits);
            let l = R::new(r.x, r.y + 40.0 + GAP, r.w, r.h - 40.0 - GAP);
            c.card(l, round::CARD, false, 0.0);
            for (i, o) in v.sound.outputs.iter().take(3).enumerate() {
                output_row(c, v, i, o, R::new(l.x + 4.0, l.y + 4.0 + i as f32 * TILE_ROW, l.w - 8.0, TILE_ROW), hits);
            }
        }
        ("media", s) => media(c, v, r, s, hits),
        ("cpu" | "memory" | "disk" | "network", Size::Large) => load_tile(c, v, id, r, hits),
        ("weather" | "timer" | "todo" | "event" | "limits", Size::Full) => full_tile(c, v, id, r, hits),
        ("mixer", Size::Full) => {
            c.card(r, round::CARD, false, 0.0);
            head_row(c, v, id, r, hits);
            let apps = &v.sound.apps;
            if apps.is_empty() {
                c.text("Nothing is playing sound", r.x, r.y + 44.0, r.w, r.h - 50.0, &Text::new(12.0, theme::muted()).center());
            }
            for (i, _) in apps.iter().take(4).enumerate() {
                app_row(c, v, i, R::new(r.x + 10.0, r.y + 44.0 + i as f32 * 32.0, r.w - 20.0, 32.0), hits);
            }
        }
        ("wifi" | "bluetooth", Size::Full) => {
            c.card(r, round::CARD, false, v.amount(id));
            head_row(c, v, id, r, hits);
            let (mut y, x, w) = (r.y + 48.0, r.x + 4.0, r.w - 8.0);
            let note = |c: &mut draw::Canvas, s: &str| c.text(s, r.x + 12.0, r.y + 52.0, r.w - 24.0, r.h - 60.0, &Text::new(12.0, theme::muted()).center().wrap());
            if id == "wifi" {
                match &v.nets {
                    _ if !radio_on(v.snap.wifi) => note(c, "Wi-Fi is off"),
                    Some(Ok(n)) => {
                        for (i, _) in n.iter().take(4).enumerate() {
                            net_row(c, v, i, R::new(x, y, w, TILE_ROW), hits);
                            y += TILE_ROW;
                        }
                    }
                    Some(Err(wifi::Why::Location)) => note(c, "Turn on location in Windows to list networks"),
                    Some(Err(_)) => note(c, "No networks"),
                    None => note(c, "Looking for networks…"),
                }
            } else {
                match &v.devices {
                    _ if !radio_on(v.snap.bluetooth) => note(c, "Bluetooth is off"),
                    Some(d) if !d.is_empty() => {
                        for (i, _) in d.iter().take(4).enumerate() {
                            device_row(c, v, i, R::new(x, y, w, TILE_ROW), hits);
                            y += TILE_ROW;
                        }
                    }
                    Some(_) => note(c, "No devices yet"),
                    None => note(c, "Looking for devices…"),
                }
            }
        }
        (_, Size::Small) => tile(c, v, id, r, hits),
        _ => {
            let sp = spec(v, id);
            let (act, body) = (Act::Toggle(id), body_of(id, &sp));
            // A muted microphone is marked on its button alone.
            let on = if id == "mic" { 0.0 } else { sp.on.unwrap_or(0.0) };
            c.with_transform(press_scale(v, body), r.cx(), r.cy(), 0.0, 0.0, |c| {
                c.card(r, round::CARD, v.hot(body), on);
                let b = R::new(r.x + 10.0, r.cy() - 18.0, 36.0, 36.0);
                if id == "battery" { battery_level(c, v, b, act) } else { button_of(c, v, act, &sp, b, 16.0) }
                let (tx, tw) = (b.right() + 10.0, r.right() - b.right() - 16.0);
                name_and_state(c, sp.label, &sp.sub, R::new(tx, r.y, tw, r.h));
                // The button is the switch, the rest opens the page.
                if body != act {
                    hits.push((b, act));
                }
            });
            hits.push((r, body));
        }
    }
}

/// The charge: its number in the same button as the other controls', filled from the bottom as far as there is charge.
fn battery_level(c: &mut draw::Canvas, v: &View, b: R, act: Act) {
    let (p, col) = charge_of(v);
    let r = b.w / 2.0;
    c.knob(b.cx(), b.cy(), r, if v.hot(act) { theme::fill_hover().alpha(1.6) } else { theme::fill_sel() }, None);
    let h = (b.h * p.unwrap_or(0) as f32 / 100.0).round();
    c.in_knob(b.cx(), b.cy(), r, |c| c.rect(b.x, b.bottom() - h, b.w, h, col.alpha(1.4)));
    let t = p.map(|p| p.to_string()).unwrap_or_else(|| "–".into());
    fitted(c, &t, R::new(b.x + 3.0, b.y, b.w - 6.0, b.h), Text::new(12.5, theme::text()).w(600).num().center());
}

fn power_mode(c: &mut draw::Canvas, v: &View, r: R, size: Size, hits: &mut Vec<(R, Act)>) {
    use sys::power::Mode;
    let small = size == Size::Medium;
    // Windows' power mode: three segments with a highlight that slides.
    c.card(r, round::CARD, false, 0.0);
    let sw = (r.w - 8.0) / 3.0;
    if v.power.is_some() {
        c.rrect(r.x + 4.0 + v.power_x * sw, r.y + 4.0, sw, r.h - 8.0, round::ROW, theme::fill_sel().alpha(1.4));
    }
    for (i, (m, ic, label)) in [(Mode::Efficiency, icon::LEAF, "Efficiency"), (Mode::Balanced, icon::BALANCE, "Balanced"), (Mode::Performance, icon::BOLT, "Performance")].iter().enumerate() {
        let sr = R::new(r.x + 4.0 + i as f32 * sw, r.y, sw, r.h);
        let on = v.power == Some(*m);
        let col = if on { theme::text() } else if v.hot(Act::PowerMode(*m)) { theme::text_2() } else { theme::muted() };
        if small {
            c.icon(ic, sr.cx(), sr.cy(), 16.0, col, 1.7);
        } else {
            let mut t = Text::new(12.0, col).w(if on { 600 } else { 500 });
            // A larger text size leaves the icon its place.
            t.size *= ((sr.w - 28.0) / draw::measure(label, &t)).min(1.0);
            let tw = draw::measure(label, &t);
            let x = sr.cx() - (20.0 + tw) / 2.0;
            c.icon(ic, x + 7.0, sr.cy(), 14.0, col, 1.7);
            c.text(label, x + 20.0, sr.y, tw + 2.0, sr.h, &t);
        }
        hits.push((sr, Act::PowerMode(*m)));
    }
}

/// A thick slider with its icon inside: `value` 0 to 1 (None: not known). What lies on it changes its colour where the
/// filled part ends under it.
fn bar(c: &mut draw::Canvas, r: R, value: Option<f32>, muted: bool, label: bool, draw_icon: impl Fn(&mut draw::Canvas, f32, f32, draw::Color)) {
    c.card(r, round::CARD, false, 0.0);
    let f = value.unwrap_or(0.0).clamp(0.0, 1.0);
    let fw = (r.w * f).max(if f > 0.0 { 24.0 } else { 0.0 });
    // Muted, how loud it would be is a grey: nothing is on.
    let (fill, over) = if muted { (theme::fill_sel(), theme::text()) } else { (theme::accent(), theme::on_accent()) };
    let t = if !label { String::new() } else if muted { "Muted".to_string() } else { value.map(|v| format!("{:.0}", v * 100.0)).unwrap_or_default() };
    let contents = |c: &mut draw::Canvas, icon: draw::Color, number: draw::Color| {
        draw_icon(c, r.x + 21.0, r.cy(), icon);
        c.text(&t, r.right() - 64.0, r.y, 50.0, r.h, &Text::new(12.0, number).w(500).num().right());
    };
    contents(c, theme::text(), theme::muted());
    if fw > 0.0 {
        // The filled part covers them, and has its own: so they change along its end, however round that is.
        c.with_clip(r.x, r.y, r.w, r.h, round::CARD, 1.0, |c| {
            c.with_clip(r.x, r.y, fw, r.h, round::CARD, 1.0, |c| {
                c.rect(r.x, r.y, fw, r.h, theme::solid());
                c.rect(r.x, r.y, fw, r.h, fill);
                contents(c, over, over);
            })
        });
    }
}

fn slider(c: &mut draw::Canvas, v: &View, id: &str, r: R, hits: &mut Vec<(R, Act)>) {
    let wide = r.w > 180.0;
    if id == "volume" {
        let (level, muted) = (v.vol.map(|x| x.level), v.vol.is_some_and(|x| x.muted));
        bar(c, r, level, muted, wide, |c, x, y, col| super::island::speaker(c, x, y, 17.0, if muted { None } else { level }, col));
        hits.push((r, Act::Volume));
    } else {
        bar(c, r, v.bright.map(|b| b as f32 / 100.0), false, wide, |c, x, y, col| c.icon(icon::SUN, x, y, 17.0, col, 1.8));
        hits.push((r, Act::Bright));
    }
}

fn media(c: &mut draw::Canvas, v: &View, r: R, size: Size, hits: &mut Vec<(R, Act)>) {
    c.card(r, round::CARD, false, 0.0);
    let a = match size {
        Size::Full => 84.0,
        Size::Medium => 36.0,
        _ => 40.0,
    };
    let inset = if size == Size::Full { 12.0 } else { (r.h - a) / 2.0 };
    let art = R::new(r.x + inset.min(12.0), r.y + inset, a, a);
    let Some(m) = &v.media else {
        // Editing, with nothing playing: where it will show.
        c.rrect(art.x, art.y, art.w, art.h, round::CHIP, theme::fill_sel());
        c.icon(icon::PLAY, art.cx(), art.cy(), 16.0, theme::faint(), 1.8);
        c.text("Now playing", art.right() + 12.0, r.y, r.right() - art.right() - 20.0, r.h, &Text::new(12.5, theme::muted()).w(500));
        return;
    };
    match &v.art {
        Some(img) => c.image(img, art, round::CHIP, 1.0),
        None => c.letter_tile(&m.title, art, round::CHIP),
    }
    let title = |c: &mut draw::Canvas, x: f32, y: f32, w: f32, h: f32, t: &Text| {
        let over = draw::measure(&m.title, t) - w;
        v.title_over.set(Some(over));
        match anim::run(over, v.title_t) {
            (_, anim::Run::Over) => c.text(&m.title, x, y, w, h, t),
            (by, _) => c.text_run(&m.title, x, y, w, h, t, by),
        }
    };
    let button = |c: &mut draw::Canvas, act: Act, ic: &'static str, b: R, s: f32, hits: &mut Vec<(R, Act)>| {
        c.with_transform(press_scale(v, act), b.cx(), b.cy(), 0.0, 0.0, |c| {
            if v.hot(act) {
                c.knob(b.cx(), b.cy(), b.w / 2.0, theme::fill_hover(), None);
            }
            c.icon(ic, b.cx(), b.cy(), s, theme::text(), 1.8);
        });
        hits.push((b, act));
    };
    let toggle = if m.playing { icon::PAUSE } else { icon::PLAY };
    let x = art.right() + 12.0;
    let artist = if m.artist.is_empty() { "Now playing" } else { &m.artist };
    match size {
        Size::Medium => {
            title(c, x - 2.0, r.y, r.right() - x - 36.0, r.h, &Text::new(12.0, theme::text()).w(500));
            button(c, Act::MediaToggle, toggle, R::new(r.right() - 38.0, r.cy() - 16.0, 32.0, 32.0), 14.0, hits);
        }
        Size::Full => {
            let w = r.right() - x - 12.0;
            title(c, x, r.y + 11.0, w, 22.0, &Text::new(14.0, theme::text()).w(600));
            c.text(artist, x, r.y + 30.0, w, 22.0, &Text::new(12.0, theme::muted()));
            let y = r.y + 54.0;
            if let Some((at, len)) = m.at {
                // How far it is: a line to pull, the times at its ends.
                let s = R::new(r.x + 48.0, r.bottom() - 22.0, r.w - 96.0, 4.0);
                let part = (at / len) as f32;
                let t = Text::new(10.5, theme::muted()).num();
                c.text(&sys::when::countdown(at as u64), r.x + 6.0, s.y - 8.0, 38.0, 20.0, &t.right());
                c.text(&sys::when::countdown(len as u64), s.right() + 6.0, s.y - 8.0, 44.0, 20.0, &t);
                c.rrect(s.x, s.y, s.w, s.h, 2.0, theme::fill_sel().alpha(1.6));
                c.rrect(s.x, s.y, s.w * part, s.h, 2.0, theme::accent());
                let held = v.hot(Act::Seek) || v.pressed == Some(Act::Seek);
                c.handle(s.x + s.w * part, s.cy(), if held { 6.5 } else { 5.0 }, theme::text(), None);
                hits.push((R::new(s.x, s.y - 9.0, s.w, 22.0), Act::Seek));
            }
            for (i, (act, ic, s)) in [(Act::MediaPrev, icon::PREV, 14.0), (Act::MediaToggle, toggle, 18.0), (Act::MediaNext, icon::NEXT, 14.0)].into_iter().enumerate() {
                button(c, act, ic, R::new(x - 8.0 + i as f32 * 44.0, y, 36.0, 36.0), s, hits);
            }
        }
        _ => {
            let w = r.w - 64.0 - 108.0;
            title(c, x, r.cy() - 21.0, w, 22.0, &Text::new(13.0, theme::text()).w(600));
            c.text(artist, x, r.cy() - 2.0, w, 22.0, &Text::new(12.0, theme::muted()));
            for (i, (act, ic, s)) in [(Act::MediaPrev, icon::PREV, 13.0), (Act::MediaToggle, toggle, 16.0), (Act::MediaNext, icon::NEXT, 13.0)].into_iter().enumerate() {
                button(c, act, ic, R::new(r.right() - 10.0 - 32.0 * (3 - i) as f32, r.cy() - 16.0, 32.0, 32.0), s, hits);
            }
        }
    }
}

/// The top of a big control: its switch, its name and state, and a way to its page.
fn head_row(c: &mut draw::Canvas, v: &View, id: &'static str, r: R, hits: &mut Vec<(R, Act)>) {
    let sp = spec(v, id);
    let b = R::new(r.x + 9.0, r.y + 8.0, 34.0, 34.0);
    let body = R::new(r.x, r.y, r.w, 48.0);
    let act = Act::Toggle(id);
    button_of(c, v, act, &sp, b, 16.0);
    name_and_state(c, sp.label, &sp.sub, R::new(b.right() + 10.0, b.y, r.w - 80.0, b.h));
    // The next event opens the calendar, which is no page of this panel.
    if id == "event" {
        c.icon(icon::CHEVRON, r.right() - 16.0, body.cy(), 12.0, if v.hot(act) { theme::text() } else { theme::muted() }, 1.8);
        hits.push((body, act));
    }
    if sp.detail.is_some() {
        let o = body_of(id, &sp);
        c.icon(icon::CHEVRON, r.right() - 16.0, body.cy(), 12.0, if v.hot(o) { theme::text() } else { theme::muted() }, 1.8);
        if o != act {
            hits.push((b, act));
        }
        hits.push((body, o));
    }
}

// ------------------------------------------------------------------------------------------------------------- list rows

fn row_bg(c: &mut draw::Canvas, r: R, hot: bool, open: bool) {
    if hot || open {
        c.rrect(r.x, r.y + 1.0, r.w, r.h - 2.0, round::ROW, if hot { theme::fill_hover() } else { theme::fill() });
    }
}

fn net_row(c: &mut draw::Canvas, v: &View, i: usize, r: R, hits: &mut Vec<(R, Act)>) {
    let Some(Ok(nets)) = &v.nets else { return };
    let Some(n) = nets.get(i) else { return };
    let act = Act::Net(i);
    row_bg(c, r, v.hot(act), v.sel.as_deref() == Some(n.ssid.as_str()));
    // The signal: the whole sign faint, the part received strong.
    let col = if n.connected { theme::accent() } else { theme::text_2() };
    let strong = 0.35 + 0.65 * (n.signal as f32 / 100.0);
    c.icon(icon::WIFI, r.x + 18.0, r.cy(), 16.0, col.alpha(strong), 1.8);
    let state = if v.busy.as_deref() == Some(n.ssid.as_str()) {
        "Connecting…"
    } else if n.connected {
        "Connected"
    } else if n.profile.is_some() {
        "Saved"
    } else {
        ""
    };
    let t = Text::new(11.5, theme::muted());
    let sw = if state.is_empty() { 0.0 } else { draw::measure(state, &t) + 8.0 };
    let lock = if n.secured { 20.0 } else { 0.0 };
    c.text(&n.ssid, r.x + 36.0, r.y, r.w - 46.0 - sw - lock, r.h, &Text::new(12.5, theme::text()).w(if n.connected { 600 } else { 400 }));
    c.text(state, r.right() - 10.0 - lock - sw, r.y, sw, r.h, &t.right());
    if n.secured {
        c.icon(icon::LOCK, r.right() - 16.0, r.cy(), 12.0, theme::muted(), 1.8);
    }
    hits.push((r, act));
}

fn kind_icon(k: bt::Kind) -> &'static str {
    match k {
        bt::Kind::Audio => icon::HEADPHONES,
        bt::Kind::Phone => icon::PHONE,
        bt::Kind::Keyboard => icon::KEYBOARD,
        bt::Kind::Mouse => icon::MOUSE,
        bt::Kind::Gamepad => icon::GAMEPAD,
        bt::Kind::Computer => icon::DESKTOP,
        bt::Kind::Other => icon::BLUETOOTH,
    }
}

fn device_row(c: &mut draw::Canvas, v: &View, i: usize, r: R, hits: &mut Vec<(R, Act)>) {
    let Some(d) = v.devices.iter().flatten().nth(i) else { return };
    let act = Act::Dev(i);
    row_bg(c, r, v.hot(act), v.sel.as_deref() == Some(d.id.as_str()));
    let state = if v.busy_dev.as_deref() == Some(d.id.as_str()) { "Working…" } else if d.connected { "Connected" } else { "" };
    c.icon(kind_icon(d.kind), r.x + 18.0, r.cy(), 16.0, if d.connected { theme::accent() } else { theme::text_2() }, 1.7);
    c.text(&d.name, r.x + 36.0, r.y, r.w - 120.0, r.h, &Text::new(12.5, theme::text()).w(if d.connected { 600 } else { 400 }));
    c.text(state, r.right() - 90.0, r.y, 80.0, r.h, &Text::new(11.5, theme::muted()).right());
    hits.push((r, act));
}

fn output_row(c: &mut draw::Canvas, v: &View, i: usize, o: &mixer::Output, r: R, hits: &mut Vec<(R, Act)>) {
    let act = Act::Output(i);
    choice_row(c, v, act, if o.name.to_lowercase().contains("head") { icon::HEADPHONES } else { icon::SPEAKER }, &o.name, "", o.current, true, r);
    hits.push((r, act));
}

/// A row that is one of several choices, with a tick when it is the one now.
#[allow(clippy::too_many_arguments)]
fn choice_row(c: &mut draw::Canvas, v: &View, act: Act, ic: &'static str, label: &str, sub: &str, on: bool, live: bool, r: R) {
    row_bg(c, r, live && v.hot(act), false);
    let col = if !live { theme::dim() } else if on { theme::accent() } else { theme::text_2() };
    c.icon(ic, r.x + 18.0, r.cy(), 16.0, col, 1.7);
    let t = Text::new(12.5, if live { theme::text() } else { theme::faint() }).w(if on { 600 } else { 400 });
    let w = draw::measure(label, &t).min(r.w - 70.0);
    c.text(label, r.x + 36.0, r.y, w + 2.0, r.h, &t);
    if !sub.is_empty() {
        c.text(sub, r.x + 44.0 + w, r.y, (r.w - w - 76.0).max(0.0), r.h, &Text::new(11.5, theme::muted()));
    }
    if on {
        c.icon(icon::CHECK, r.right() - 16.0, r.cy(), 14.0, theme::accent(), 2.0);
    }
}

fn app_row(c: &mut draw::Canvas, v: &View, i: usize, r: R, hits: &mut Vec<(R, Act)>) {
    let Some(a) = v.sound.apps.get(i) else { return };
    let mute = Act::AppMute(i);
    let ib = R::new(r.x, r.cy() - 12.0, 24.0, 24.0);
    c.with_transform(press_scale(v, mute), ib.cx(), ib.cy(), 0.0, 0.0, |c| {
        use super::icons::Icon;
        match v.pics.get(i).cloned().unwrap_or(Icon::None) {
            Icon::Ready(p) => c.picture(&p, ib.x + 1.0, ib.y + 1.0, 22.0, if a.muted { 0.35 } else { 1.0 }),
            Icon::Coming => c.rrect(ib.x, ib.y, ib.w, ib.h, round::CHIP, theme::fill()),
            Icon::None if a.path.is_empty() => c.icon(icon::WINDOWS, ib.cx(), ib.cy(), 15.0, theme::text_2(), 1.7),
            Icon::None => c.letter_tile(&a.name, ib, round::CHIP),
        }
        if a.muted {
            c.icon(icon::MUTE_X, ib.cx() - 4.0, ib.cy(), 18.0, theme::DANGER, 2.0);
        }
    });
    hits.push((ib, mute));
    fitted(c, &a.name, R::new(r.x + 34.0, r.y, 84.0, r.h), Text::new(12.0, theme::text()));
    // A thin line with a knob: the thick bar above is the whole volume.
    let s = R::new(r.x + 126.0, r.cy() - 2.0, r.w - 126.0 - 34.0, 4.0);
    let act = Act::AppVol(i);
    let on = s.w * a.level;
    c.rrect(s.x, s.y, s.w, s.h, 2.0, theme::fill_sel().alpha(1.6));
    c.rrect(s.x, s.y, on, s.h, 2.0, if a.muted { theme::faint() } else { theme::accent() });
    c.handle(s.x + on, s.cy(), if v.hot(act) || v.pressed == Some(act) { 7.0 } else { 6.0 }, theme::text(), None);
    c.text(&format!("{:.0}", a.level * 100.0), r.right() - 28.0, r.y, 28.0, r.h, &Text::new(11.5, theme::muted()).num().right());
    hits.push((R::new(s.x, r.y, s.w, r.h), act));
}

// ---------------------------------------------------------------------------------------------------------------- detail

/// One line of a detail page's list.
#[derive(Clone, Debug, PartialEq)]
enum Row {
    Label(&'static str),
    Note(String),
    Net(usize),
    /// What can be done with the opened network or device.
    NetOpen(usize),
    Dev(usize),
    DevOpen(usize),
    Found(usize),
    Pin,
    Button(Act, &'static str, &'static str),
    Volume,
    Output(usize),
    App(usize),
    Mic,
    Proj(usize),
    Lay(usize),
    Screen(usize),
    /// A reading: processor, memory, network, then the disks.
    Meter(usize),
    /// The weather now, and a day of it.
    Sky,
    Day(usize),
    Clock,
    Buttons,
    /// Add something, and beside it clear what is done.
    TodoDo,
    Todo(usize),
    /// An account with an AI plan; then its limits, two from the second number on.
    Plan(usize),
    Limit(usize, usize),
}

/// Between two accounts in the list of limits.
const PLAN_GAP: f32 = 8.0;

fn row_h(v: &View, r: &Row) -> f32 {
    match r {
        Row::Label(_) => 26.0,
        // Lines end at a word: a little short of the full width.
        Row::Note(t) => 13.0 + 17.0 * (draw::measure(t, &Text::new(12.0, theme::muted())) / (INNER - 24.0)).ceil().max(1.0),
        Row::NetOpen(i) => {
            let field = v.nets.iter().flatten().flatten().nth(*i).is_some_and(|n| wants_password(n, v.retype.as_deref()));
            let err = v.error.is_some();
            12.0 + 34.0 + if field { 42.0 } else { 0.0 } + if err { 20.0 } else { 0.0 }
        }
        Row::DevOpen(_) => 12.0 + 34.0 + if v.error.is_some() { 20.0 } else { 0.0 },
        Row::Pin => 96.0,
        Row::Volume => 48.0,
        Row::Button(..) | Row::TodoDo => 36.0,
        Row::Screen(_) => 62.0,
        Row::Meter(_) => 32.0,
        Row::Sky => 56.0,
        Row::Day(_) => 28.0,
        Row::Clock => 82.0,
        Row::Buttons => 38.0,
        // A little air between two accounts.
        Row::Plan(a) => 24.0 + if *a > 0 { PLAN_GAP } else { 0.0 },
        Row::Limit(..) => 22.0,
        _ => 32.0,
    }
}

/// Whether joining it needs a password typed here.
pub fn wants_password(n: &wifi::Net, retype: Option<&str>) -> bool {
    n.secured && n.simple && !n.connected && (n.profile.is_none() || retype == Some(n.ssid.as_str()))
}

fn rows(v: &View, d: Detail) -> Vec<Row> {
    let mut out = Vec::new();
    match d {
        Detail::Wifi => match &v.nets {
            _ if !radio_on(v.snap.wifi) => out.push(Row::Note("Wi-Fi is off. Turn it on to see networks.".into())),
            Some(Ok(n)) if !n.is_empty() => {
                for (i, n) in n.iter().enumerate() {
                    out.push(Row::Net(i));
                    if v.sel.as_deref() == Some(n.ssid.as_str()) {
                        out.push(Row::NetOpen(i));
                    }
                }
            }
            Some(Ok(_)) => out.push(Row::Note("No networks in reach.".into())),
            Some(Err(wifi::Why::Location)) => {
                out.push(Row::Note("Windows lists networks only while location is on for desktop apps.".into()));
                out.push(Row::Button(Act::Location, "Open location settings", icon::SETTINGS));
            }
            Some(Err(_)) => out.push(Row::Note("This PC has no Wi-Fi adapter that answers.".into())),
            None => out.push(Row::Note("Looking for networks…".into())),
        },
        Detail::Bluetooth => {
            if !radio_on(v.snap.bluetooth) {
                out.push(Row::Note("Bluetooth is off. Turn it on to see devices.".into()));
                return out;
            }
            if v.pin.is_some() {
                out.push(Row::Pin);
            }
            match &v.devices {
                Some(list) => {
                    for (i, d) in list.iter().enumerate() {
                        out.push(Row::Dev(i));
                        if v.sel.as_deref() == Some(d.id.as_str()) {
                            out.push(Row::DevOpen(i));
                        }
                    }
                    if list.is_empty() && !v.looking {
                        out.push(Row::Note("No devices yet.".into()));
                    }
                }
                None => out.push(Row::Note("Reading the devices…".into())),
            }
            if v.looking || !v.found.is_empty() {
                out.push(Row::Label("Nearby"));
                out.extend((0..v.found.len()).map(Row::Found));
                if v.looking && v.found.is_empty() {
                    out.push(Row::Note("Looking… put the device in pairing mode.".into()));
                }
            }
            if !v.looking {
                out.push(Row::Button(Act::Look, "Add a device", icon::PLUS));
            }
        }
        Detail::Sound => {
            out.push(Row::Volume);
            if v.mic.is_some() {
                out.push(Row::Mic);
            }
            if !v.sound.outputs.is_empty() {
                out.push(Row::Label("Output"));
                out.extend((0..v.sound.outputs.len()).map(Row::Output));
            }
            out.push(Row::Label("Apps"));
            out.extend((0..v.sound.apps.len()).map(Row::App));
            if v.sound.apps.is_empty() {
                out.push(Row::Note("Nothing is playing sound.".into()));
            }
        }
        Detail::Project => {
            out.extend((0..extra::PROJECTIONS.len()).map(Row::Proj));
            if v.screens < 2 {
                out.push(Row::Note("No second screen is connected.".into()));
            }
            out.push(Row::Button(Act::Toggle("cast"), "Cast to a wireless display", icon::CAST));
        }
        Detail::Keyboard => out.extend((0..v.layouts.len()).map(Row::Lay)),
        Detail::Screens => {
            out.extend((0..v.lights.len()).map(Row::Screen));
            if v.lights.is_empty() {
                out.push(Row::Note("No screen here lets a program change its brightness. Some monitors have it switched off: look for DDC/CI in the monitor's own menu.".into()));
            }
        }
        Detail::Load => out.extend((0..3 + v.load.disks.len()).map(Row::Meter)),
        Detail::Weather => match &v.weather {
            Some(w) => {
                out.push(Row::Sky);
                out.extend((0..w.days.len()).map(Row::Day));
            }
            None => {
                let t = v.tell("weather").map(|t| t.sub.clone()).unwrap_or_default();
                out.push(Row::Note(if t == "Choose a place" { "Name a town, and Hull asks Open-Meteo for its weather every half hour while it shows somewhere. Until then nobody is asked.".into() } else { t }));
                out.push(Row::Button(Act::Place, "Choose a place", icon::PENCIL));
            }
        },
        Detail::Timer => out.extend([Row::Clock, Row::Buttons]),
        Detail::Todo => {
            out.extend((0..v.todos.len()).filter(|i| !v.todos[*i].done).map(Row::Todo));
            out.extend((0..v.todos.len()).filter(|i| v.todos[*i].done).map(Row::Todo));
            if v.todos.is_empty() {
                out.push(Row::Note("Nothing to do.".into()));
            }
            out.push(Row::TodoDo);
        }
        Detail::Limits => {
            for (a, x) in v.limits.iter().enumerate() {
                out.push(Row::Plan(a));
                out.extend((0..x.windows.len()).step_by(2).map(|w| Row::Limit(a, w)));
            }
            if v.limits.is_empty() {
                out.push(Row::Note(
                    if v.limit_waits {
                        "Claude Code is connected. Its limits show here as soon as it tells them."
                    } else {
                        "How much of your Claude or Codex plan is used, and when it starts over. The programs tell Hull themselves: no sign-in and no key."
                    }
                    .into(),
                ));
            }
        }
    }
    out
}

/// (the page's height, how tall its list is, how much of it shows).
pub fn detail_height(v: &View, d: Detail) -> (f32, f32, f32) {
    let list: f32 = rows(v, d).iter().map(|r| row_h(v, r)).sum();
    let shown = list.min(LIST_MAX).min((v.room - PAD - HEAD_H - 6.0 - DETAIL_FOOT).max(80.0));
    (PAD + HEAD_H - 4.0 + shown + LIST_END + DETAIL_FOOT, list, shown)
}

fn pill(c: &mut draw::Canvas, v: &View, act: Act, label: &str, r: R, strong: bool, danger: bool) {
    c.with_transform(press_scale(v, act), r.cx(), r.cy(), 0.0, 0.0, |c| {
        let hot = v.hot(act);
        let (bg, fg) = if strong {
            (if hot { theme::accent().alpha(0.88) } else { theme::accent() }, theme::on_accent())
        } else if danger && hot {
            (theme::DANGER.alpha(0.18), theme::DANGER)
        } else {
            (if hot { theme::fill_hover().alpha(1.6) } else { theme::fill_sel() }, theme::text())
        };
        c.rrect(r.x, r.y, r.w, r.h, round::ROW, bg);
        c.text(label, r.x, r.y, r.w, r.h, &Text::new(12.0, fg).w(if strong { 600 } else { 500 }).center());
    });
}

/// A switch, `on` from 0 to 1.
fn switch(c: &mut draw::Canvas, r: R, on: f32, hot: bool) {
    c.rrect(r.x, r.y, r.w, r.h, r.h / 2.0, theme::fill_sel().alpha(if hot { 2.2 } else { 1.6 }).lerp(theme::accent(), on));
    let k = r.h / 2.0 - 3.0;
    c.knob(r.x + 3.0 + k + (r.w - 6.0 - k * 2.0) * on, r.cy(), k, theme::text().lerp(theme::on_accent(), on), None);
}

/// Where a page's list begins and ends, from the row under it.
pub fn list_span(foot: R) -> (f32, f32) {
    (M + PAD + HEAD_H - 4.0, foot.y - LIST_END)
}

/// Around the control the keyboard is on.
pub fn focus_ring(c: &mut draw::Canvas, r: R) {
    let k = if r.h >= 40.0 { round::CARD } else { round::ROW } + 2.0;
    let r = r.inset(-2.0);
    c.rrect_line(r.x, r.y, r.w, r.h, k.min(r.h / 2.0), theme::text(), 2.0);
}

/// A detail page. `h`: the panel's height now.
pub fn paint_detail(c: &mut draw::Canvas, v: &View, d: Detail, hits: &mut Vec<(R, Act)>) {
    let x0 = M + PAD;
    let y0 = M + PAD - 4.0;
    // Back, the title, and its switch.
    let back = R::new(x0 - 6.0, y0, 32.0, 32.0);
    if !v.alone {
        c.with_transform(press_scale(v, Act::Back), back.cx(), back.cy(), 0.0, 0.0, |c| {
            if v.hot(Act::Back) {
                c.rrect(back.x, back.y, back.w, back.h, round::ROW, theme::fill_hover());
            }
            c.icon(icon::CHEVRON_LEFT, back.cx(), back.cy(), 15.0, theme::text(), 2.0);
        });
        hits.push((back, Act::Back));
    }
    c.text(d.title(), if v.alone { x0 + 2.0 } else { back.right() + 6.0 }, y0, 160.0, 32.0, &Text::new(14.5, theme::text()).w(600));
    let mut rx = x0 + INNER;
    if let Some(id) = match d {
        Detail::Wifi => Some("wifi"),
        Detail::Bluetooth => Some("bluetooth"),
        _ => None,
    } {
        let s = R::new(rx - 40.0, y0 + 5.0, 40.0, 22.0);
        let act = Act::Toggle(id);
        switch(c, s, v.amount(id), v.hot(act));
        hits.push((R::new(s.x - 4.0, y0, 48.0, 32.0), act));
        rx -= 52.0;
        let working = if d == Detail::Wifi { v.scanning } else { v.looking };
        if v.amount(id) > 0.5 && working {
            // Looking: said, with the ring of dots turning.
            c.spinner(rx - 14.0, y0 + 16.0, 7.0, theme::accent());
            c.text("Scanning…", rx - 112.0, y0, 84.0, 32.0, &Text::new(11.5, theme::muted()).right());
        } else if v.amount(id) > 0.5 && d == Detail::Wifi {
            let b = R::new(rx - 30.0, y0 + 1.0, 30.0, 30.0);
            if v.hot(Act::Rescan) {
                c.rrect(b.x, b.y, b.w, b.h, round::ROW, theme::fill_hover());
            }
            c.with_transform(press_scale(v, Act::Rescan), b.cx(), b.cy(), 0.0, 0.0, |c| c.icon(icon::REFRESH, b.cx(), b.cy(), 15.0, theme::text_2(), 1.8));
            hits.push((b, Act::Rescan));
        }
    }
    if d == Detail::Limits && (!v.limits.is_empty() || v.limit_waits) {
        // At the end, as for the networks: ask again, or that it is being asked.
        let b = R::new(rx - 30.0, y0 + 1.0, 30.0, 30.0);
        let act = Act::LimitsAnew;
        if v.limits_busy {
            c.spinner(b.cx(), b.cy(), 7.0, theme::accent());
        } else {
            if v.hot(act) {
                c.rrect(b.x, b.y, b.w, b.h, round::ROW, theme::fill_hover());
            }
            c.with_transform(press_scale(v, act), b.cx(), b.cy(), 0.0, 0.0, |c| c.icon(icon::REFRESH, b.cx(), b.cy(), 15.0, theme::text_2(), 1.8));
            hits.push((b, act));
        }
        rx -= 32.0;
    }
    if d == Detail::Limits && v.limits.iter().any(|a| !a.email.is_empty()) {
        // Whole addresses, or only how they begin.
        let b = R::new(rx - 30.0, y0 + 1.0, 30.0, 30.0);
        let act = Act::LimitsEmails;
        if v.hot(act) {
            c.rrect(b.x, b.y, b.w, b.h, round::ROW, theme::fill_hover());
        }
        let ic = if v.limit_emails { icon::EYE } else { icon::EYE_OFF };
        c.with_transform(press_scale(v, act), b.cx(), b.cy(), 0.0, 0.0, |c| c.icon(ic, b.cx(), b.cy(), 15.0, if v.limit_emails { theme::text_2() } else { theme::muted() }, 1.7));
        hits.push((b, act));
    }
    // The list, scrolled and clipped.
    let (_, list_h, shown) = detail_height(v, d);
    // As wide as the row under it.
    let clip = R::new(M + FOOT_GAP, M + PAD + HEAD_H - 4.0, W - FOOT_GAP * 2.0, shown);
    let mut own: Vec<(R, Act)> = Vec::new();
    c.scrolled(clip, v.scroll, list_h - shown - v.scroll, |c| {
        let mut y = clip.y - v.scroll;
        for row in rows(v, d) {
            let h = row_h(v, &row);
            if y + h > clip.y && y < clip.bottom() {
                detail_row(c, v, &row, R::new(clip.x, y, clip.w, h), &mut own);
            }
            y += h;
        }
    });
    thumb(c, M + W - 6.0, clip, list_h, v.scroll);
    hits.extend(clipped(own, clip));
    // Windows' own settings for it.
    let f = R::new(M + FOOT_GAP, clip.bottom() + LIST_END, W - FOOT_GAP * 2.0, FOOT_ROW);
    let act = Act::WindowsSettings(d);
    let hot = v.hot(act);
    if hot {
        c.rrect(f.x, f.y, f.w, f.h, round::CARD, theme::fill_hover());
    }
    let more = if d == Detail::Limits && v.limits.is_empty() && !v.limit_waits { "Add an account" } else { d.more() };
    let col = if hot { theme::text() } else { theme::muted() };
    c.text(more, f.x + 12.0, f.y, f.w - 42.0, f.h, &Text::new(12.5, col).w(500));
    c.icon(icon::CHEVRON, f.right() - 18.0, f.cy(), 12.0, col, 1.8);
    hits.push((f, act));
}

fn row_button(c: &mut draw::Canvas, v: &View, act: Act, label: &str, ic: &'static str, p: R, hits: &mut Vec<(R, Act)>) {
    c.with_transform(press_scale(v, act), p.cx(), p.cy(), 0.0, 0.0, |c| {
        c.card(p, round::ROW, v.hot(act), 0.0);
        c.icon(ic, p.x + 17.0, p.cy(), 14.0, theme::text_2(), 1.8);
        c.text(label, p.x + 34.0, p.y, p.w - 40.0, p.h, &Text::new(12.5, theme::text()).w(500));
    });
    hits.push((p, act));
}

fn detail_row(c: &mut draw::Canvas, v: &View, row: &Row, r: R, hits: &mut Vec<(R, Act)>) {
    let b = |act: Act, label: &str, x: f32, w: f32, y: f32, strong: bool, danger: bool, c: &mut draw::Canvas, hits: &mut Vec<(R, Act)>| {
        let p = R::new(x, y, w, 30.0);
        pill(c, v, act, label, p, strong, danger);
        hits.push((p, act));
    };
    match row {
        Row::Label(t) => c.text(t, r.x + 8.0, r.y + 4.0, r.w, r.h - 4.0, &Text::new(11.5, theme::muted()).w(600)),
        Row::Note(t) => c.text(t, r.x + 8.0, r.y, r.w - 16.0, r.h, &Text::new(12.0, theme::muted()).wrap()),
        Row::Net(i) => net_row(c, v, *i, r, hits),
        Row::NetOpen(i) => {
            let Some(n) = v.nets.iter().flatten().flatten().nth(*i) else { return };
            let (x, w) = (r.x + 36.0, r.w - 46.0);
            let mut y = r.y + 4.0;
            let busy = v.busy.as_deref() == Some(n.ssid.as_str());
            if wants_password(n, v.retype.as_deref()) {
                // The password, typed here: dots, unless shown.
                let f = R::new(x, y, w, 34.0);
                c.field(f, false, true);
                let t = Text::new(13.0, theme::text());
                let show = if v.reveal { v.password.clone() } else { "•".repeat(v.password.chars().count()) };
                let tw = draw::measure(&show, &t);
                let room = f.w - 52.0;
                c.push_clip(R::new(f.x + 10.0, f.y, room, f.h));
                if show.is_empty() {
                    c.text("Password", f.x + 14.0, f.y, room, f.h, &t.color(theme::dim()));
                } else {
                    c.text(&show, f.x + 10.0 - (tw - room + 4.0).max(0.0), f.y, tw + 4.0, f.h, &t);
                }
                c.rrect(f.x + 10.0 + tw.min(room - 3.0), f.cy() - 8.0, 1.5, 16.0, 0.75, theme::accent());
                c.pop_clip();
                let e = R::new(f.right() - 34.0, f.y + 2.0, 30.0, 30.0);
                c.icon(icon::EYE, e.cx(), e.cy(), 15.0, if v.reveal { theme::accent() } else { theme::muted() }, 1.7);
                hits.push((e, Act::Reveal));
                y += 42.0;
            }
            if let Some((who, msg)) = &v.error {
                if *who == n.ssid {
                    c.text(msg, x, y, w, 18.0, &Text::new(11.5, theme::DANGER));
                }
                y += 20.0;
            }
            let half = (w - 8.0) / 2.0;
            if n.connected {
                b(Act::NetLeave(*i), "Disconnect", x, half, y, false, false, c, hits);
                b(Act::NetForget(*i), "Forget", x + half + 8.0, half, y, false, true, c, hits);
            } else if !n.simple && n.profile.is_none() {
                b(Act::WindowsSettings(Detail::Wifi), "Join in Windows Settings", x, w, y, false, false, c, hits);
            } else {
                let w1 = if n.profile.is_some() { half } else { w };
                b(Act::NetJoin(*i), if busy { "Connecting…" } else { "Connect" }, x, w1, y, true, false, c, hits);
                if n.profile.is_some() {
                    b(Act::NetForget(*i), "Forget", x + half + 8.0, half, y, false, true, c, hits);
                }
            }
        }
        Row::Dev(i) => device_row(c, v, *i, r, hits),
        Row::DevOpen(i) => {
            let Some(d) = v.devices.iter().flatten().nth(*i) else { return };
            let (x, w) = (r.x + 36.0, r.w - 46.0);
            let mut y = r.y + 4.0;
            if let Some((who, msg)) = &v.error {
                if *who == d.id {
                    c.text(msg, x, y, w, 18.0, &Text::new(11.5, theme::DANGER));
                }
                y += 20.0;
            }
            let half = (w - 8.0) / 2.0;
            if d.can_connect() {
                b(Act::DevConnect(*i), if v.busy_dev.as_deref() == Some(d.id.as_str()) { "Working…" } else if d.connected { "Disconnect" } else { "Connect" }, x, half, y, !d.connected, false, c, hits);
                b(Act::DevForget(*i), "Forget", x + half + 8.0, half, y, false, true, c, hits);
            } else {
                c.text(if d.connected { "In use" } else { "Connects when used" }, x, y, half + 8.0, 30.0, &Text::new(11.5, theme::muted()));
                b(Act::DevForget(*i), "Forget", x + half + 8.0, half, y, false, true, c, hits);
            }
        }
        Row::Found(i) => {
            let Some(d) = v.found.get(*i) else { return };
            let act = Act::Pair(*i);
            row_bg(c, r, v.hot(act), false);
            c.icon(kind_icon(d.kind), r.x + 18.0, r.cy(), 16.0, theme::text_2(), 1.7);
            c.text(&d.name, r.x + 36.0, r.y, r.w - 120.0, r.h, &Text::new(12.5, theme::text()));
            let failed = v.error.as_ref().is_some_and(|e| e.0 == d.id);
            let st = if v.busy_dev.as_deref() == Some(d.id.as_str()) { "Pairing…" } else if failed { "Try again" } else { "Pair" };
            c.text(st, r.right() - 90.0, r.y, 80.0, r.h, &Text::new(11.5, if failed { theme::DANGER } else { theme::text() }).w(500).right());
            hits.push((r, act));
        }
        Row::Pin => {
            let Some((pin, typed)) = &v.pin else { return };
            let p = R::new(r.x + 2.0, r.y + 2.0, r.w - 4.0, r.h - 8.0);
            c.card(p, round::CARD, false, 0.0);
            c.text(if *typed { "Type this on the device" } else { "Does the device show this number?" }, p.x + 14.0, p.y + 8.0, p.w - 28.0, 18.0, &Text::new(12.0, theme::muted()));
            c.text(pin, p.x + 14.0, p.y + 28.0, 140.0, 44.0, &Text::new(22.0, theme::text()).w(600).mono());
            if !*typed {
                b(Act::Pin(true), "Yes", p.right() - 138.0, 60.0, p.y + 38.0, true, false, c, hits);
                b(Act::Pin(false), "No", p.right() - 70.0, 56.0, p.y + 38.0, false, false, c, hits);
            }
        }
        Row::Button(act, label, ic) => row_button(c, v, *act, label, ic, R::new(r.x, r.y + 4.0, r.w, r.h - 4.0), hits),
        Row::TodoDo => {
            let p = R::new(r.x, r.y + 4.0, r.w, r.h - 4.0);
            let done = v.todos.iter().any(|t| t.done);
            let w = if done { (p.w - 6.0) / 2.0 } else { p.w };
            row_button(c, v, Act::TodoAdd, "Add something", icon::PLUS, R::new(p.x, p.y, w, p.h), hits);
            if done {
                row_button(c, v, Act::TodoClear, "Clear what is done", icon::TRASH, R::new(p.right() - w, p.y, w, p.h), hits);
            }
        }
        Row::Volume => slider(c, v, "volume", R::new(r.x, r.y + 2.0, r.w, 40.0), hits),
        Row::Output(i) => {
            if let Some(o) = v.sound.outputs.get(*i) {
                output_row(c, v, *i, o, r, hits);
            }
        }
        Row::App(i) => app_row(c, v, *i, R::new(r.x + 10.0, r.y, r.w - 18.0, r.h), hits),
        Row::Mic => {
            let muted = v.mic == Some(true);
            let act = Act::Toggle("mic");
            row_bg(c, r, v.hot(act), false);
            c.icon(if muted { icon::MIC_OFF } else { icon::MIC }, r.x + 20.0, r.cy(), 16.0, if muted { theme::DANGER } else { theme::text_2() }, 1.7);
            c.text("Microphone", r.x + 40.0, r.y, 160.0, r.h, &Text::new(12.5, theme::text()));
            switch(c, R::new(r.right() - 46.0, r.cy() - 10.0, 36.0, 20.0), 1.0 - v.amount("mic"), v.hot(act));
            hits.push((r, act));
        }
        Row::Proj(i) => {
            let (p, _, label) = extra::PROJECTIONS[*i];
            let live = v.screens > 1 || p == extra::Projection::PcOnly;
            choice_row(c, v, Act::Proj(*i), if p == extra::Projection::PcOnly { icon::DESKTOP } else { icon::PROJECT }, label, "", v.projection == Some(p), live, r);
            if live {
                hits.push((r, Act::Proj(*i)));
            }
        }
        Row::Screen(i) => {
            let Some(s) = v.lights.get(*i) else { return };
            let name = if s.way == sys::monitors::Way::Hdr { format!("{} (HDR)", s.name) } else { s.name.clone() };
            c.text(&name, r.x + 8.0, r.y, r.w - 16.0, 22.0, &Text::new(12.0, theme::text()).w(500));
            let b = R::new(r.x, r.y + 22.0, r.w, 34.0);
            bar(c, b, Some(s.percent as f32 / 100.0), false, true, |c, x, y, col| c.icon(icon::SUN, x, y, 17.0, col, 1.8));
            hits.push((b, Act::Screen(*i)));
        }
        Row::Meter(i) => {
            let l = &v.load;
            let (ic, name, value, sub, part, g) = match i {
                0 => (icon::CPU, "Processor".to_string(), extras::percent(l.cpu), String::new(), l.cpu, Some(v.graphs[0].clone())),
                1 => (icon::MEMORY, "Memory".into(), extras::percent(l.memory), used_of(l), l.memory, Some(v.graphs[1].clone())),
                2 => (icon::TRAFFIC, "Network".into(), String::new(), format!("↓ {}  ↑ {}", sys::load::speed(l.down), sys::load::speed(l.up)), 0.0, Some(extras::scaled(&v.graphs[2]))),
                n => {
                    let Some(d) = l.disks.get(n - 3) else { return };
                    (icon::DISK, format!("Disk {}:", d.letter), extras::percent(d.full()), format!("{} free", sys::load::size(d.free)), d.full(), None)
                }
            };
            let warn = part > 0.92;
            let col = if warn { theme::low() } else { theme::accent() };
            // All on one line: what it is, how much, its last minute, and the share.
            c.icon(ic, r.x + 17.0, r.cy(), 16.0, theme::text_2(), 1.7);
            c.text(&name, r.x + 34.0, r.y, 68.0, r.h, &Text::new(12.5, theme::text()).w(500));
            c.text(&sub, r.x + 104.0, r.y, 100.0, r.h, &Text::new(11.0, theme::muted()).num());
            c.text(&value, r.right() - 48.0, r.y, 40.0, r.h, &Text::new(12.5, if warn { theme::low() } else { theme::text() }).w(600).num().right());
            let m = R::new(r.x + 206.0, r.y + 7.0, if value.is_empty() { r.w - 214.0 } else { r.w - 214.0 - 46.0 }, r.h - 14.0);
            match g {
                Some(g) => c.bars(m, &g, col.alpha(0.85)),
                None => meter(c, R::new(m.x, r.cy() - 3.0, m.w, 6.0), part, col),
            }
        }
        Row::Sky => {
            let Some(w) = &v.weather else { return };
            // Now, where, and a pencil for another place: one line.
            let y = r.y + 24.0;
            c.icon(extras::sky_icon(w.code, w.daylight), r.x + 28.0, y, 34.0, theme::accent(), 1.4);
            let (now, t) = (format!("{}°", w.degrees), Text::new(28.0, theme::text()).w(600).num());
            c.text(&now, r.x + 54.0, y - 20.0, 90.0, 40.0, &t);
            let x = r.x + 54.0 + draw::measure(&now, &t) + 14.0;
            let b = R::new(r.right() - 36.0, y - 15.0, 30.0, 30.0);
            let place = config::get().weather_place.clone();
            c.text(&place, x, y - 18.0, b.x - x - 6.0, 18.0, &Text::new(12.5, theme::text()).w(500));
            c.text(sys::weather::sky(w.code).1, x, if place.is_empty() { y - 8.0 } else { y }, b.x - x - 6.0, 17.0, &Text::new(11.5, theme::muted()));
            if v.hot(Act::Place) {
                c.rrect(b.x, b.y, b.w, b.h, round::ROW, theme::fill_hover());
            }
            c.with_transform(press_scale(v, Act::Place), b.cx(), b.cy(), 0.0, 0.0, |c| c.icon(icon::PENCIL, b.cx(), b.cy(), 14.0, theme::text_2(), 1.7));
            hits.push((b, Act::Place));
        }
        Row::Day(i) => {
            let Some((d, first)) = v.weather.as_ref().and_then(|w| Some((w.days.get(*i)?, w.days.first()?.day))) else { return };
            c.text(&extras::day_said(d.day, first), r.x + 10.0, r.y, 90.0, r.h, &Text::new(12.5, theme::text()).w(if *i == 0 { 600 } else { 400 }));
            c.icon(extras::sky_icon(d.code, true), r.x + 114.0, r.cy(), 17.0, theme::text_2(), 1.6);
            c.text(sys::weather::sky(d.code).1, r.x + 134.0, r.y, 100.0, r.h, &Text::new(11.5, theme::muted()));
            c.text(&format!("{}°", d.high), r.right() - 82.0, r.y, 36.0, r.h, &Text::new(12.5, theme::text()).w(600).num().right());
            c.text(&format!("{}°", d.low), r.right() - 44.0, r.y, 36.0, r.h, &Text::new(12.5, theme::muted()).num().right());
        }
        Row::Clock => {
            let t = v.tell("timer").cloned();
            let (value, level, full) = t.filter(|_| v.timer).map(|t| (t.value, t.level.unwrap_or(0.0), t.full)).unwrap_or(("0:00".into(), 0.0, "How long? Or type it in the search: timer 1h30 tea".into()));
            c.text(&value, r.x, r.y + 2.0, r.w, 42.0, &Text::new(34.0, if v.timer { theme::text() } else { theme::dim() }).w(600).num().center());
            c.text(&full, r.x, r.y + 46.0, r.w, 18.0, &Text::new(12.0, theme::muted()).center());
            meter(c, R::new(r.x + 30.0, r.y + 71.0, r.w - 60.0, 5.0), level, theme::accent());
        }
        Row::Buttons => timer_buttons(c, v, R::new(r.x, r.y + 5.0, r.w, 30.0), hits),
        Row::Todo(i) => todo_row(c, v, *i, r, hits),
        Row::Plan(a) => {
            let Some(p) = v.limits.get(*a) else { return };
            let r = if *a > 0 { R::new(r.x, r.y + PLAN_GAP, r.w, r.h - PLAN_GAP) } else { r };
            c.company(&p.name, r.x + 15.0, r.cy(), 14.0);
            let t = Text::new(11.5, theme::muted()).w(500);
            let w = draw::measure(&p.plan, &t);
            c.text(&p.title(v.limit_emails), r.x + 29.0, r.y, r.w - 29.0 - w - 18.0, r.h, &Text::new(12.5, theme::text()).w(500));
            c.text(&p.plan, r.right() - w - 9.0, r.y, w + 2.0, r.h, &t);
        }
        Row::Limit(a, w) => {
            let Some(p) = v.limits.get(*a) else { return };
            let pair = &p.windows[(*w).min(p.windows.len())..(*w + 2).min(p.windows.len())];
            limit_pair(c, pair, R::new(r.x + 8.0, r.y, r.w - 16.0, r.h));
        }
        Row::Lay(i) => {
            let Some(l) = v.layouts.get(*i) else { return };
            choice_row(c, v, Act::Layout(*i), icon::KEYBOARD, &l.language, &l.layout, v.layout.as_ref().is_some_and(|x| x.hkl == l.hkl), true, r);
            hits.push((r, Act::Layout(*i)));
        }
    }
}

// ------------------------------------------------------------------------------------------------------------------ page

/// The grid: the pages at `page_x` (between two while sliding), the dots, and the footer. Returns the controls drawn on
/// the page that shows, and where that page ends among the entries.
pub fn paint_grid(c: &mut draw::Canvas, v: &View, page_x: f32, hits: &mut Vec<(R, Act)>) -> (Vec<Placed>, usize) {
    let x0 = M + PAD;
    let mut y = M + PAD;
    if v.editing {
        edit_head(c, v, x0, y, hits);
        y += EDIT_HEAD;
    }
    let n = pages(&v.controls);
    let mut out = (Vec::new(), v.controls.len());
    let (_, all, shown) = grid_height(v);
    let scrolls = all > shown + 0.5;
    let clip = R::new(M, y, W, shown);
    let top = y - if scrolls { v.scroll } else { 0.0 };
    let mut body = |c: &mut draw::Canvas| {
        for p in 0..n {
            let off = (p as f32 - page_x) * W;
            if off.abs() >= W - 0.5 && p != v.page {
                continue;
            }
            let (placed, _) = layout(&v.controls, p, x0 + off, top, INNER, |id| lines(v, id));
            let mut own = Vec::new();
            controls(c, v, &placed, &mut own);
            if p == v.page {
                if v.editing && placed.is_empty() {
                    let r = R::new(x0 + off, top, INNER, 56.0);
                    c.card(r, round::CARD, false, 0.0);
                    c.text("A new page: drag controls here", r.x, r.y, r.w, r.h, &Text::new(12.0, theme::muted()).center());
                }
                hits.extend(clipped(own, R::new(clip.x, clip.y - 7.0, clip.w, clip.h + 7.0)));
                out = (placed, page_range(&v.controls, p).1);
            }
        }
        // Where a control being moved would land.
        if let Some(t) = v.target {
            landing(c, &out.0, t, x0, top);
        }
    };
    if scrolls {
        // The badges of the first row reach a little past it. No line parts the rest from the foot: it fades out there.
        c.scrolled(R::new(clip.x, clip.y - 5.0, clip.w, clip.h + 5.0), v.scroll, all - shown - v.scroll, body);
        thumb(c, M + W - 6.0, clip, all, v.scroll);
    } else {
        body(c);
    }
    y += shown + if v.editing { 14.0 } else { 10.0 };

    // The pages: a dot each, and a way to add one while editing.
    if v.editing || n > 1 {
        let add = if v.editing { 28.0 } else { 0.0 };
        let mut dx = M + W / 2.0 - (n as f32 * 14.0 + add) / 2.0;
        for p in 0..n {
            let on = (1.0 - (p as f32 - page_x).abs()).clamp(0.0, 1.0);
            let act = Act::Page(p);
            let w = 6.0 + 8.0 * on;
            c.rrect(dx + 7.0 - w / 2.0, y - 1.0, w, 6.0, 3.0, theme::dim().lerp(theme::text(), if v.hot(act) { 0.8 } else { on }));
            hits.push((R::new(dx, y - 8.0, 14.0, 20.0), act));
            dx += 14.0;
        }
        if v.editing {
            let b = R::new(dx + 6.0, y - 8.0, 20.0, 20.0);
            c.rrect(b.x, b.y, b.w, b.h, 10.0, if v.hot(Act::AddPage) { theme::fill_sel().alpha(1.8) } else { theme::fill_sel() });
            c.icon(icon::PLUS, b.cx(), b.cy(), 10.0, theme::text_2(), 2.0);
            hits.push((b, Act::AddPage));
        }
        y += 14.0;
    }

    if let Some((new, stage)) = &v.update {
        update_line(c, v, *new, stage, R::new(x0, y, INNER, UPDATE_H), hits);
        y += UPDATE_H + GAP;
    }
    if !v.editing {
        footer(c, v, x0, y, hits);
    }
    out
}

/// Marks where a control being moved would land: before entry `t`, or after the last of `placed`, which begin at (x0, y0).
pub fn landing(c: &mut draw::Canvas, placed: &[Placed], t: usize, x0: f32, y0: f32) {
    let mark = match (placed.iter().find(|p| p.at >= t), placed.last()) {
        (Some(p), _) if span(p.size) < 4 => R::new(p.r.x - 5.5, p.r.y + 4.0, 3.0, p.r.h - 8.0),
        (Some(p), _) => R::new(p.r.x, p.r.y - 5.5, p.r.w, 3.0),
        (None, Some(p)) if p.r.right() < x0 + INNER - 60.0 => R::new(p.r.right() + 2.5, p.r.y + 4.0, 3.0, p.r.h - 8.0),
        (None, Some(p)) => R::new(x0, p.r.bottom() + 2.5, INNER, 3.0),
        (None, None) => R::new(x0, y0, INNER, 3.0),
    };
    c.rrect(mark.x, mark.y, mark.w, mark.h, 1.5, theme::accent());
}

/// Above the controls while they are edited: what can be done, back to the defaults, and done. Up here nothing covers them.
fn edit_head(c: &mut draw::Canvas, v: &View, x0: f32, y: f32, hits: &mut Vec<(R, Act)>) {
    let t = Text::new(14.0, theme::text()).w(600);
    c.text("Edit controls", x0, y - 4.0, 140.0, 20.0, &t);
    c.text("Drag to move", x0, y + 15.0, 120.0, 16.0, &Text::new(11.5, theme::muted()));
    let i = R::new(x0 + draw::measure("Edit controls", &t) + 4.0, y - 5.0, 22.0, 22.0);
    c.icon(icon::INFO, i.cx(), i.cy(), 14.0, if v.hot(Act::Hint) { theme::text() } else { theme::faint() }, 1.6);
    hits.push((i, Act::Hint));
    let done = R::new(x0 + INNER - 62.0, y - 3.0, 62.0, 32.0);
    c.with_transform(press_scale(v, Act::Done), done.cx(), done.cy(), 0.0, 0.0, |c| {
        c.rrect(done.x, done.y, done.w, done.h, round::ROW, if v.hot(Act::Done) { theme::accent().alpha(0.88) } else { theme::accent() });
        c.text("Done", done.x, done.y, done.w, done.h, &Text::new(12.5, theme::on_accent()).w(600).center());
    });
    hits.push((done, Act::Done));
    let hot = v.hot(Act::ResetControls);
    let t = Text::new(12.5, if hot { theme::text() } else { theme::muted() }).w(500);
    let w = draw::measure("Reset", &t) + 20.0;
    let r = R::new(done.x - 4.0 - w, done.y, w, 32.0);
    if hot {
        c.rrect(r.x, r.y, r.w, r.h, round::ROW, theme::fill_hover());
    }
    c.text("Reset", r.x, r.y, r.w, r.h, &t.center());
    hits.push((r, Act::ResetControls));
}

/// The controls that are hidden, in a panel of their own at `p`: a click or a drag shows one, and one dragged here is hidden.
pub fn paint_side(c: &mut draw::Canvas, v: &View, p: R, hits: &mut Vec<(R, Act)>) {
    let x0 = p.x + PAD;
    c.text("Hidden", x0, p.y + PAD - 4.0, INNER, 20.0, &Text::new(14.0, theme::text()).w(600));
    let miss = missing(v);
    // What the one under the pointer is for; it may be hidden here because it is out there.
    let cfg = config::get();
    let pointed = miss.iter().find(|i| v.hot(Act::Add(**i))).map(|i| config::CONTROLS[*i].id);
    let sub = match pointed {
        Some(id) => match cfg.zone_of(id) {
            Some(0..=2) => "On the top bar now",
            Some(_) => "On the dock now",
            None => about(id),
        },
        None if miss.is_empty() => "Every control is shown",
        None => "Click or drag one to show it",
    };
    c.text(sub, x0, p.y + PAD + 15.0, INNER, 16.0, &Text::new(11.5, theme::muted()));
    let (_, all, shown) = side_height(v, p.h);
    let clip = R::new(p.x + FOOT_GAP, p.y + SIDE_HEAD, p.w - FOOT_GAP * 2.0, shown);
    let col = (clip.w - SIDE_GAP) / 2.0;
    let mut own = Vec::new();
    c.scrolled(clip, v.side_scroll, all - shown - v.side_scroll, |c| {
        for (k, idx) in miss.into_iter().enumerate() {
            let r = R::new(clip.x + (k % 2) as f32 * (col + SIDE_GAP), clip.y - v.side_scroll + (k / 2) as f32 * SIDE_ROW, col, SIDE_ROW);
            if r.bottom() < clip.y || r.y > clip.bottom() {
                continue;
            }
            let (k, act) = (&config::CONTROLS[idx], Act::Add(idx));
            let hot = v.hot(act);
            // One being dragged away is dimmed where it was.
            let dim = if v.dragging.as_deref() == Some(k.id) { 0.35 } else { 1.0 };
            row_bg(c, r, hot, false);
            c.knob(r.x + 20.0, r.cy(), 13.5, theme::fill_sel().alpha(dim), None);
            c.icon(super::topbar::icon_of(k.id), r.x + 20.0, r.cy(), 14.0, theme::text_2().alpha(dim), 1.7);
            c.text(k.label, r.x + 41.0, r.y, r.w - 41.0 - 22.0, r.h, &Text::new(12.5, theme::text().alpha(dim)).w(500));
            c.icon(icon::PLUS, r.right() - 13.0, r.cy(), 11.0, if hot { theme::text() } else { theme::muted() }, 2.0);
            own.push((r, act));
        }
    });
    thumb(c, p.right() - 6.0, clip, all, v.side_scroll);
    hits.extend(clipped(own, clip));
    // Where one is dropped to hide it (anywhere on this panel will do).
    let d = R::new(x0, clip.bottom() + 12.0, INNER, SIDE_DROP - 12.0);
    c.card(d, round::CARD, false, if v.hiding { 1.0 } else { 0.0 });
    if v.hiding {
        c.rrect_line(d.x, d.y, d.w, d.h, round::CARD, theme::accent(), 1.0);
    }
    c.text(if v.hiding { "Let go to hide it" } else { "Drag a control here to hide it" }, d.x, d.y, d.w, d.h, &Text::new(12.0, if v.hiding { theme::text() } else { theme::muted() }).center());
}

/// One page's controls.
pub fn controls(c: &mut draw::Canvas, v: &View, placed: &[Placed], hits: &mut Vec<(R, Act)>) {
    // While editing, a press anywhere on a control takes it (to move it), and its badge takes it away.
    let mut badges: Vec<(R, Act)> = Vec::new();
    let mut slots: Vec<(R, Act)> = Vec::new();
    for p in placed {
        let r = p.r;
        let mut own = Vec::new();
        if v.dragging.as_deref() == Some(p.id.as_str()) {
            c.with_clip(r.x - 4.0, r.y - 4.0, r.w + 8.0, r.h + 8.0, 0.0, 0.3, |c| draw_control(c, v, p, &mut own));
        } else {
            draw_control(c, v, p, &mut own);
        }
        if !v.editing {
            hits.extend(own);
            continue;
        }
        let (bx, by) = (r.x - 5.0, r.y - 5.0);
        let act = Act::Remove(p.at);
        let hot = v.hot(act);
        c.knob(bx + 9.0, by + 9.0, 10.5, theme::solid(), None);
        c.knob(bx + 9.0, by + 9.0, 8.5, if hot { theme::DANGER } else { theme::fill_sel().alpha(2.0) }, None);
        c.icon(icon::MINUS, bx + 9.0, by + 9.0, 10.0, theme::text(), 2.0);
        badges.push((R::new(bx - 2.0, by - 2.0, 22.0, 22.0), act));
        slots.push((r, Act::Slot(p.at)));
    }
    hits.extend(badges);
    hits.extend(slots);
}

/// A newer Hull is out: its button puts it in, and the line then says how that goes.
fn update_line(c: &mut draw::Canvas, v: &View, new: sys::update::Version, stage: &Stage, r: R, hits: &mut Vec<(R, Act)>) {
    let new = sys::update::name(new);
    let (title, sub, button) = match stage {
        Stage::Out => (format!("Hull {new} is out"), String::new(), "Update"),
        Stage::Installing => (format!("Updating to Hull {new}…"), String::new(), ""),
        Stage::Failed(why) => (format!("Could not update to {new}"), why.clone(), "Try again"),
    };
    c.card(r, round::CARD, false, 0.0);
    c.app_mark(R::new(r.x + 10.0, r.cy() - 14.0, 28.0, 28.0));
    let mut end = r.right() - 10.0;
    if button.is_empty() {
        c.spinner(end - 10.0, r.cy(), 7.0, theme::muted());
        end -= 28.0;
    } else {
        let w = draw::measure(button, &Text::new(12.0, theme::text()).w(600)).ceil() + 24.0;
        let b = R::new(end - w, r.cy() - 15.0, w, 30.0);
        pill(c, v, Act::Update, button, b, true, false);
        hits.push((b, Act::Update));
        end = b.x - 8.0;
    }
    let x = r.x + 48.0;
    let t = Text::new(13.0, theme::text()).w(600);
    if sub.is_empty() {
        c.text(&title, x, r.y, end - x, r.h, &t);
    } else {
        name_and_state(c, &title, &sub, R::new(x, r.y, end - x, r.h));
    }
}

/// Battery, then edit, lock, settings and power.
fn footer(c: &mut draw::Canvas, v: &View, x0: f32, mut y: f32, hits: &mut Vec<(R, Act)>) {
    match v.snap.battery.and_then(|b| b.percent.map(|p| (p, b))) {
        Some((p, b)) => {
            super::topbar::battery(c, x0 + 2.0, y + 16.0, p, b);
            let t = if b.charging { format!("{p}% · Charging") } else if b.on_ac { format!("{p}% · Plugged in") } else { format!("{p}%") };
            c.text(&t, x0 + 32.0, y, 150.0, 32.0, &Text::new(12.0, theme::muted()).num());
        }
        None => c.text("Plugged in", x0, y, 150.0, 32.0, &Text::new(12.0, theme::muted())),
    }
    // The last one's icon is as far from the panel's side as from its bottom.
    let mut bx = M + W - FOOT_END - FOOT_H * 4.0 - 4.0 * 3.0;
    for (act, ic) in [(Act::Edit, icon::PENCIL), (Act::Toggle("lock"), icon::LOCK), (Act::Settings, icon::SETTINGS), (Act::Power, icon::POWER)] {
        let b = R::new(bx, y, 32.0, 32.0);
        let on = act == Act::Power && v.power_open;
        c.with_transform(press_scale(v, act), b.cx(), b.cy(), 0.0, 0.0, |c| {
            if v.hot(act) || on {
                c.rrect(b.x, b.y, b.w, b.h, round::ROW, if on { theme::fill_sel() } else { theme::fill_hover() });
            }
            c.icon(ic, b.cx(), b.cy(), 16.0, if on { theme::text() } else { theme::text_2() }, 1.7);
        });
        hits.push((b, act));
        bx += 36.0;
    }
    y += FOOT_H;
    // Power row: press again to confirm.
    if v.power_open {
        y += GAP;
        let items = [(Act::Sleep, "Sleep", "Sleep"), (Act::Restart, "Restart", "Restart?"), (Act::ShutDown, "Shut down", "Shut down?"), (Act::SignOut, "Sign out", "Sign out?")];
        let bw = (INNER - GAP * 3.0) / 4.0;
        for (i, (act, label, ask)) in items.iter().enumerate() {
            let b = R::new(x0 + i as f32 * (bw + GAP), y, bw, POWER_H);
            let armed = v.armed == Some(*act);
            c.with_transform(press_scale(v, *act), b.cx(), b.cy(), 0.0, 0.0, |c| {
                let bg = if armed { theme::DANGER.alpha(0.18) } else if v.hot(*act) { theme::fill_hover() } else { theme::fill() };
                c.rrect(b.x, b.y, b.w, b.h, round::ROW, bg);
                fitted(c, if armed { ask } else { label }, b.inset(3.0), Text::new(12.0, if armed { theme::DANGER } else { theme::text() }).w(500).center());
            });
            hits.push((b, *act));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn controls_flow_on_four_columns() {
        let e = v(&["wifi:m", "airplane", "dnd", "volume", "dark:s", "bluetooth:m", "awake:m"]);
        let (p, bottom) = layout(&e, 0, 0.0, 0.0, 308.0, |_| Some(MOST));
        // Half, a quarter, a quarter: one row; the volume its own; then a quarter and a half, and what no longer fits below.
        assert_eq!(p[0].r.y, p[2].r.y);
        assert!(p[3].r.y > p[2].r.y && p[3].r.w == 308.0);
        assert_eq!(p[4].r.y, p[5].r.y);
        assert!(p[6].r.y > p[5].r.y && p[6].r.x == 0.0);
        assert_eq!(bottom, p[6].r.bottom());
        // Something that shows nothing now takes no room.
        let (q, _) = layout(&e, 0, 0.0, 0.0, 308.0, |id| (id != "volume").then_some(MOST));
        assert_eq!(q.len(), 6);
    }

    #[test]
    fn pages_split_the_entries() {
        let e = v(&["wifi", "|", "mic", "lock", "|"]);
        assert_eq!(pages(&e), 3);
        assert_eq!((page_range(&e, 0), page_range(&e, 1), page_range(&e, 2)), ((0, 1), (2, 4), (5, 5)));
        let (p, _) = layout(&e, 1, 0.0, 0.0, 308.0, |_| Some(MOST));
        assert_eq!(p.iter().map(|p| p.at).collect::<Vec<_>>(), [2, 3]);
        // A drop: before the control it is left of, or at the page's end.
        assert_eq!(place_for(&p, 4, 0.0, 10.0), 2);
        assert_eq!(place_for(&p, 4, 300.0, 10.0), 4);
    }
}
