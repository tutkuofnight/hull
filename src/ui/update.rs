//! Updates as Settings, the control centre and the card under the bar show them, and automatic ones: once a day Hull asks
//! whether there is a newer version. It then says so, or puts it in while nobody is at the PC, as the dock and the bar are
//! gone for the few seconds that takes.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use super::{gdi, settings, spawn, ui_call, update_card, with_app};
use crate::sys::{rollback, update::{self, Told, Version}};

#[derive(Clone, PartialEq)]
enum State {
    /// Not asked yet.
    Unknown,
    Checking,
    Latest,
    Available(Version),
    Installing(Version),
    /// It was put in and did not start: this is the Hull from before it.
    Back(Version),
    /// What went wrong, and the version that was being put in (None: asking failed).
    Failed(String, Option<Version>),
}

/// How an update that can be put in now stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Out,
    Installing,
    /// What went wrong.
    Failed(String),
}

/// What the card has to say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum News {
    Out(Version),
    In(Version),
    Back(Version),
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State::Unknown) };
    /// What the user was told last, as in its file.
    static TOLD: Cell<Option<(Told, Version)>> = const { Cell::new(None) };
    /// GitHub is being asked.
    static ASKING: Cell<bool> = const { Cell::new(false) };
    /// After asking or downloading failed (no network, say), not again by itself before this.
    static NOT_BEFORE: Cell<Option<Instant>> = const { Cell::new(None) };
    /// This is the Hull in daily use, not one for tests or pictures.
    static ON: Cell<bool> = const { Cell::new(false) };
}

const DAY: u64 = 24 * 60 * 60;
/// Nobody has touched the PC for this long: they are not at it.
const AWAY: u64 = 5 * 60;
/// Somebody has within this long: they are there to see the card.
const THERE: u64 = 60;

fn state() -> State {
    STATE.with(|s| s.borrow().clone())
}

fn set(s: State) {
    if let State::Failed(why, _) = &s {
        crate::log!("update: {why}");
    }
    STATE.with(|x| *x.borrow_mut() = s);
    settings::refresh();
    with_app(|a| gdi::invalidate(a.quick.hwnd));
    update_card::changed();
}

fn mark(t: Told, v: Version) {
    TOLD.with(|x| x.set(Some((t, v))));
    update::mark_told(t, v);
}

/// The update that waits to be put in, for the control centre, the foot of Settings and the card. One that did not start is
/// offered only on its page in Settings.
pub fn offer() -> Option<(Version, Stage)> {
    match state() {
        State::Available(v) => Some((v, Stage::Out)),
        State::Installing(v) => Some((v, Stage::Installing)),
        State::Failed(why, Some(v)) => Some((v, Stage::Failed(capital(&why)))),
        _ => None,
    }
}

/// What the user should hear now, given how things stand, what Hull does by itself, what they were told last and which Hull
/// this is. Pure.
fn news(state: &State, how: &str, told: Option<(Told, Version)>, me: Option<Version>) -> Option<News> {
    match (state, told) {
        // The Hull before this one put it in.
        (_, Some((Told::Putting, v))) if Some(v) == me => Some(News::In(v)),
        (State::Back(v), t) if t != Some((Told::Back, *v)) => Some(News::Back(*v)),
        (State::Available(v), t) if how == "tell" && t.is_none_or(|t| t.1 < *v) => Some(News::Out(*v)),
        _ => None,
    }
}

/// Says what there is to say, once somebody is there to see it and nothing asks for quiet.
fn tell() {
    let c = super::config::get();
    let Some(n) = news(&state(), &c.updates, TOLD.with(|t| t.get()), update::parse(env!("CARGO_PKG_VERSION"))) else { return };
    if c.dnd || super::fullscreen() || update::untouched_for() >= THERE {
        return;
    }
    match n {
        News::Out(v) => mark(Told::Out, v),
        News::In(v) => mark(Told::In, v),
        News::Back(v) => mark(Told::Back, v),
    }
    update_card::show(n);
}

/// Whether this Hull can update itself, and so whether there is anything to choose (pictures show it always).
pub fn can() -> bool {
    update::installed() || super::shots::active()
}

/// Opens what is new in a version, in the browser.
pub fn notes(v: Version) {
    super::opening::uri(update::notes(v));
}

/// What Settings says about updates: the title, the explanation and the button.
pub fn row() -> (String, String, &'static str) {
    let me = env!("CARGO_PKG_VERSION");
    let restarts = "Hull downloads it from GitHub, checks it and starts again: the dock and the bar are gone for a few seconds.";
    match state() {
        State::Unknown => (format!("Hull {me}"), "Asks GitHub whether there is a newer version.".into(), "Check"),
        State::Checking => ("Checking for updates…".into(), String::new(), "Check"),
        State::Latest => (format!("Hull {me} is the latest"), "Asks GitHub again.".into(), "Check"),
        State::Available(v) => (format!("Hull {} is out", update::name(v)), format!("This is Hull {me}. {restarts}"), "Update"),
        State::Installing(v) => (format!("Updating to Hull {}…", update::name(v)), restarts.into(), "Update"),
        State::Back(v) => (format!("Hull {} did not start", update::name(v)), format!("So Hull went back to the version before, and this is Hull {me}. {restarts}"), "Try again"),
        State::Failed(why, None) => ("Could not check for updates".into(), format!("{}.", capital(&why)), "Check"),
        State::Failed(why, Some(v)) => (format!("Could not update to Hull {}", update::name(v)), format!("{}. This is still Hull {me}.", capital(&why)), "Try again"),
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The button: asks, or updates when there is something to update to.
pub fn press() {
    match state() {
        State::Checking | State::Installing(_) => {}
        State::Available(v) | State::Back(v) | State::Failed(_, Some(v)) => install(v, false),
        _ => check(true),
    }
}

/// `by_hand`: somebody pressed Check, and sees the answer there.
fn check(by_hand: bool) {
    if ASKING.with(|a| a.replace(true)) {
        return;
    }
    // What is known already stays while Hull asks whether there is something newer still.
    let known = state();
    if !matches!(known, State::Available(_) | State::Back(_)) {
        set(State::Checking);
    }
    spawn("hull-update", move || {
        update::clean();
        let found = update::newer();
        if let Ok(f) = &found {
            update::mark_checked(*f);
        }
        ui_call(move || {
            ASKING.with(|a| a.set(false));
            let next = match found {
                Ok(Some(v)) if rollback::failed() == Some(v) => State::Back(v),
                Ok(Some(v)) => State::Available(v),
                Ok(None) => State::Latest,
                Err(why) => {
                    wait_an_hour();
                    match known {
                        State::Available(_) | State::Back(_) => {
                            crate::log!("update: {why}");
                            known
                        }
                        _ => State::Failed(why, None),
                    }
                }
            };
            // Meanwhile somebody pressed Update.
            if matches!(state(), State::Installing(_)) {
                return;
            }
            if let (true, State::Available(v)) = (by_hand, &next) {
                mark(Told::Out, *v);
            }
            if state() != next {
                set(next);
            }
            tell();
        });
    });
}

fn wait_an_hour() {
    NOT_BEFORE.with(|n| n.set(Some(Instant::now() + Duration::from_secs(60 * 60))));
}

/// `quietly`: only if still nobody is there once it is downloaded.
fn install(v: Version, quietly: bool) {
    set(State::Installing(v));
    spawn("hull-update", move || {
        let next = match update::fetch(v) {
            Ok(_) if quietly && update::untouched_for() < AWAY => State::Available(v),
            // Returns only when it did not work: the installer ends this Hull.
            Ok(setup) => {
                if let Err(e) = rollback::prepare(v) {
                    crate::log!("update: no way back: {e}");
                }
                update::mark_told(Told::Putting, v);
                ui_call(move || TOLD.with(|t| t.set(Some((Told::Putting, v)))));
                State::Failed(update::install(&setup, crate::sys::sign_in::enabled()), Some(v))
            }
            Err(why) if quietly => {
                crate::log!("update: {why}; again in an hour");
                ui_call(wait_an_hour);
                State::Available(v)
            }
            Err(why) => State::Failed(why, Some(v)),
        };
        ui_call(move || set(next));
    });
}

/// Hull has started: what the one before it knew, and what it did.
pub fn start() {
    if !update::installed() {
        return;
    }
    ON.with(|o| o.set(true));
    TOLD.with(|t| t.set(update::told()));
    let me = update::parse(env!("CARGO_PKG_VERSION"));
    let back = rollback::failed().filter(|v| Some(*v) > me);
    // One newer than that which did not start is worth another try.
    match (update::remembered(), back) {
        (Some(v), b) if b.is_none_or(|b| v > b) => set(State::Available(v)),
        (_, Some(b)) => set(State::Back(b)),
        _ => {}
    }
    tell();
}

/// Once a minute.
pub fn tick() {
    if !ON.with(|o| o.get()) {
        return;
    }
    tell();
    let c = super::config::get();
    if c.updates == "off" || NOT_BEFORE.with(|n| n.get()).is_some_and(|t| Instant::now() < t) {
        return;
    }
    match state() {
        State::Checking | State::Installing(_) => {}
        State::Available(v) if c.updates == "install" && update::untouched_for() >= AWAY && !super::fullscreen() => install(v, true),
        // Also while one waits: the next may be out. An installer that failed is tried again after that too.
        _ => {
            if !update::checked_within(DAY) {
                check(false);
            }
        }
    }
}

/// Screenshot mode: an update that is out, on its way or went wrong (or none), as the control centre and Settings show it.
pub fn shot(stage: Option<Stage>) {
    let v = (9, 0, 0);
    set(match stage {
        None => State::Unknown,
        Some(Stage::Out) => State::Available(v),
        Some(Stage::Installing) => State::Installing(v),
        Some(Stage::Failed(why)) => State::Failed(why, Some(v)),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: Option<Version> = Some((3, 1, 0));
    const NEW: Version = (3, 2, 0);

    #[test]
    fn what_is_out_is_said_once_and_only_when_asked_to() {
        let out = State::Available(NEW);
        assert_eq!(news(&out, "tell", None, ME), Some(News::Out(NEW)));
        assert_eq!(news(&out, "tell", Some((Told::In, (3, 1, 0))), ME), Some(News::Out(NEW)), "that was the one before");
        for t in [Told::Out, Told::Putting, Told::Back] {
            assert_eq!(news(&out, "tell", Some((t, NEW)), ME), None, "{t:?}");
        }
        for how in ["off", "install"] {
            assert_eq!(news(&out, how, None, ME), None, "{how}");
        }
        assert_eq!(news(&State::Latest, "tell", None, ME), None);
    }

    #[test]
    fn the_new_hull_says_that_it_is_in() {
        for how in ["off", "tell", "install"] {
            assert_eq!(news(&State::Unknown, how, Some((Told::Putting, NEW)), Some(NEW)), Some(News::In(NEW)), "{how}");
            assert_eq!(news(&State::Unknown, how, Some((Told::In, NEW)), Some(NEW)), None, "once");
        }
        assert_eq!(news(&State::Unknown, "tell", Some((Told::Putting, NEW)), ME), None, "the installer was stopped: still the old one");
    }

    #[test]
    fn one_that_did_not_start_is_said_whatever_it_said_itself() {
        let back = State::Back(NEW);
        for t in [None, Some((Told::Out, NEW)), Some((Told::Putting, NEW)), Some((Told::In, NEW))] {
            assert_eq!(news(&back, "off", t, ME), Some(News::Back(NEW)), "{t:?}");
        }
        assert_eq!(news(&back, "tell", Some((Told::Back, NEW)), ME), None, "once");
    }
}
