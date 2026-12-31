//! The taskbar's place on the screen, and Explorer's taskbar.
//!
//! Beside Explorer our taskbar is an appbar: `SHAppBarMessage` asks Explorer for a strip of the screen and Explorer shrinks the
//! work area around it. In Shell mode nobody answers those messages, so the work area is set directly (`mode::set_work_area`).
//!
//! Hiding Explorer's taskbar is optional and always undone: on exit, on Ctrl+C, from the panic hook, and by `hull --restore`
//! when Hull was killed. Explorer sometimes shows its taskbar again by itself (RustyFiles' `taskbar-hide.md`): `shown` hears
//! it on a thread of its own and hides it at once, and `keep_hidden` is called on a timer for what the hook missed.

use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, LPARAM, RECT};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Shell::{ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, SHAppBarMessage};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

/// Whether Hull hid Explorer's taskbar and still owes showing it.
static HIDDEN: AtomicBool = AtomicBool::new(false);

/// Whether Hull has hidden Explorer's taskbar.
pub fn is_hidden() -> bool {
    HIDDEN.load(Ordering::SeqCst)
}

pub use crate::ui::config::Edge;

/// The strip of `size` pixels along one edge of a screen. Pure.
pub fn strip(m: RECT, edge: Edge, size: i32) -> RECT {
    let mut r = m;
    match edge {
        Edge::Top => r.bottom = m.top + size,
        Edge::Bottom => r.top = m.bottom - size,
        Edge::Left => r.right = m.left + size,
        Edge::Right => r.left = m.right - size,
    }
    r
}

/// A screen less the strips along its edges. Pure.
pub fn left_over(screen: RECT, strips: &[(Edge, RECT)]) -> RECT {
    let mut r = screen;
    for (edge, strip) in strips {
        match edge {
            Edge::Top => r.top = strip.bottom,
            Edge::Bottom => r.bottom = strip.top,
            Edge::Left => r.left = strip.right,
            Edge::Right => r.right = strip.left,
        }
    }
    r
}

fn appbar_data(hwnd: HWND, rc: RECT, callback: u32, edge: Edge) -> APPBARDATA {
    APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        uCallbackMessage: callback,
        uEdge: match edge {
            Edge::Top => ABE_TOP,
            Edge::Bottom => ABE_BOTTOM,
            Edge::Left => ABE_LEFT,
            Edge::Right => ABE_RIGHT,
        },
        rc,
        lParam: LPARAM(0),
    }
}

/// Says something to Explorer about appbars, and waits for its answer. The log tells of slow ones: Hull stands still meanwhile.
unsafe fn say(message: u32, abd: &mut APPBARDATA) -> usize {
    let asked = std::time::Instant::now();
    let answer = unsafe { SHAppBarMessage(message, abd) };
    let ms = asked.elapsed().as_millis();
    if ms >= 100 {
        crate::log!("appbar: Explorer took {ms} ms to answer message {message}");
    }
    answer
}

/// Registers `hwnd` as an appbar of `size` on an edge of one screen (`monitor`, pixels) and returns its rectangle.
pub fn register_on(hwnd: HWND, edge: Edge, size: i32, callback: u32, monitor: RECT) -> RECT {
    // Registered afresh: its strip is set again, and Explorer's own is looked at whenever that was last.
    GIVEN.with(|g| g.borrow_mut().remove(&(hwnd.0 as isize)));
    LOOKED.with(|l| l.set(None));
    unsafe {
        let mut abd = appbar_data(hwnd, RECT::default(), callback, edge);
        say(ABM_NEW, &mut abd);
    }
    place_on(hwnd, edge, size, callback, monitor)
}

thread_local! {
    /// The strip each appbar of ours was last given.
    static GIVEN: std::cell::RefCell<std::collections::HashMap<isize, RECT>> = std::cell::RefCell::new(std::collections::HashMap::new());
    /// When `place_on` last looked whether Explorer's taskbar still gives its strip up.
    static LOOKED: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// Asks again for the strip on one screen.
pub fn place_on(hwnd: HWND, edge: Edge, size: i32, callback: u32, m: RECT) -> RECT {
    // Explorer's hidden taskbar gives its strip up first: asked while it holds it, the bar would be put beside it. Once a
    // second at most: giving it up moves the bars, which ask again, and would go on if Explorer did not keep to it.
    if LOOKED.with(|l| l.get()).is_none_or(|t| t.elapsed().as_millis() >= 1000) {
        LOOKED.with(|l| l.set(Some(std::time::Instant::now())));
        hold_strip();
    }
    let key = hwnd.0 as isize;
    let last = GIVEN.with(|g| g.borrow().get(&key).copied());
    let (rc, given) = settle(edge, size, m, last, |message, rc| unsafe {
        let mut abd = appbar_data(hwnd, *rc, callback, edge);
        let done = say(message, &mut abd) != 0;
        *rc = abd.rc;
        done
    });
    GIVEN.with(|g| match given {
        true => g.borrow_mut().insert(key, rc),
        false => g.borrow_mut().remove(&key),
    });
    rc
}

/// The conversation for one strip: `ask` sends a message with a rectangle, takes the answer into it and says whether it was
/// answered. Returns the strip, and whether Explorer has it. Setting a strip tells every appbar that one moved, and each asks
/// again: so a strip that is still as `last` given is not set again (else two appbars answer each other forever).
pub(super) fn settle(edge: Edge, size: i32, m: RECT, last: Option<RECT>, mut ask: impl FnMut(u32, &mut RECT) -> bool) -> (RECT, bool) {
    let mut rc = strip(m, edge, size);
    ask(ABM_QUERYPOS, &mut rc);
    // Windows may have moved the outer side past another appbar; ours stays as thick as asked.
    rc = strip(rc, edge, size);
    if last == Some(rc) {
        return (rc, true);
    }
    let given = ask(ABM_SETPOS, &mut rc);
    (rc, given)
}

pub fn unregister(hwnd: HWND) {
    GIVEN.with(|g| g.borrow_mut().remove(&(hwnd.0 as isize)));
    unsafe {
        let mut abd = appbar_data(hwnd, RECT::default(), 0, Edge::Bottom);
        say(ABM_REMOVE, &mut abd);
    }
}

/// Whether a window of this class is a taskbar, if it is Explorer's: the main one's or an extra monitor's. Pure.
fn is_taskbar_class(class: &str) -> bool {
    matches!(class, "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// Explorer's taskbar windows: the main one and one per extra monitor. Other `Shell_TrayWnd`s (Hull's own, RustyFiles' tray
/// host) are mailboxes, not taskbars, and are left out.
pub fn explorer_taskbars() -> Vec<HWND> {
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let v = unsafe { &mut *(lparam.0 as *mut Vec<HWND>) };
        if is_taskbar_class(&crate::util::class_name(hwnd)) && crate::util::is_explorer_window(hwnd) {
            v.push(hwnd);
        }
        BOOL(1)
    }
    let mut v = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// Explorer's taskbar keeps its strip of the screen while hidden: maximized windows would stop above the empty space.
/// Switching it to auto-hide (what Settings' "Automatically hide the taskbar" does) gives the strip back. The user's own
/// setting is written to a marker file first, so every exit path (and `hull --restore` after a crash) puts it back.
const ABS_AUTOHIDE: isize = 1;

fn marker() -> std::path::PathBuf {
    std::env::temp_dir().join("hull").join("explorer-taskbar-state")
}

fn explorer_state(set: Option<isize>) -> Option<isize> {
    use windows::Win32::UI::Shell::{ABM_GETSTATE, ABM_SETSTATE};
    // Explorer's own taskbar: other `Shell_TrayWnd`s (Hull's tray host, another dock's) may be first in line.
    let tray = explorer_taskbars().into_iter().find(|h| crate::util::class_name(*h) == "Shell_TrayWnd")?;
    let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: tray, ..Default::default() };
    unsafe {
        match set {
            Some(v) => {
                abd.lParam = LPARAM(v);
                say(ABM_SETSTATE, &mut abd);
                Some(v)
            }
            None => Some(say(ABM_GETSTATE, &mut abd) as isize),
        }
    }
}

fn release_strip() {
    let Some(state) = explorer_state(None) else { return };
    if state & ABS_AUTOHIDE != 0 {
        return;
    }
    let m = marker();
    if let Some(d) = m.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if std::fs::write(&m, state.to_string()).is_ok() {
        explorer_state(Some(state | ABS_AUTOHIDE));
        crate::log!("appbar: Explorer's taskbar set to auto-hide while Hull runs (was {state})");
    }
}

fn restore_strip() {
    let m = marker();
    let Ok(text) = std::fs::read_to_string(&m) else { return };
    if let Ok(state) = text.trim().parse::<isize>() {
        explorer_state(Some(state));
        crate::log!("appbar: Explorer's taskbar setting put back ({state})");
    }
    let _ = std::fs::remove_file(&m);
}

/// Hides Explorer's taskbars. Remembered, so every exit path shows them again.
pub fn hide_explorer_taskbar() {
    HIDDEN.store(true, Ordering::SeqCst);
    watch();
    install_panic_restore();
    // Before Explorer is asked anything: right after sign-in it can be slow to answer.
    for h in explorer_taskbars() {
        hide(h);
    }
    release_strip();
    // Its new setting may have shown it again.
    keep_hidden();
    crate::log!("appbar: Explorer's taskbar hidden");
}

/// Explorer can drop the auto-hide state (when told a tray was created): the strip is given back again. Nothing to do while
/// Explorer's taskbar is not hidden by Hull, or was auto-hide by the user's own choice.
fn hold_strip() {
    if !HIDDEN.load(Ordering::SeqCst) || !marker().exists() {
        return;
    }
    if let Some(s) = explorer_state(None).filter(|s| s & ABS_AUTOHIDE == 0) {
        explorer_state(Some(s | ABS_AUTOHIDE));
        crate::log!("appbar: Explorer's taskbar was set back from auto-hide; set again");
    }
}

/// Hides them again if Explorer brought one back. Call on a timer while hidden.
pub fn keep_hidden() {
    if !HIDDEN.load(Ordering::SeqCst) {
        return;
    }
    // Run every second, so it stays cheap: Explorer's taskbars are looked up again only when one has gone (Explorer
    // restarted) or every 30 seconds (a screen was added), and Explorer is asked for its auto-hide state every 15.
    thread_local! {
        static BARS: std::cell::RefCell<(Vec<HWND>, u32)> = const { std::cell::RefCell::new((Vec::new(), 0)) };
    }
    let (bars, n) = BARS.with(|b| {
        let mut b = b.borrow_mut();
        b.1 = b.1.wrapping_add(1);
        if b.0.is_empty() || b.1 % 30 == 0 || b.0.iter().any(|h| !unsafe { IsWindow(Some(*h)) }.as_bool()) {
            b.0 = explorer_taskbars();
        }
        (b.0.clone(), b.1)
    });
    if n % 15 == 1 {
        hold_strip();
    }
    for h in bars {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                hide(h);
            }
        }
    }
}

/// Hears every window being shown, to hide Explorer's taskbars at once. On a thread of its own: the UI thread hears nothing
/// while it is busy, and it is for seconds as Hull starts, and for a moment as Settings opens.
fn watch() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("hull-taskbar".into()).spawn(|| unsafe {
            if SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_shown), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS).is_invalid() {
                return crate::log!("appbar: could not listen for Explorer's taskbar; looked at once a second");
            }
            // Shown before it was listened for.
            for h in explorer_taskbars() {
                shown(h);
                clear(h);
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                DispatchMessageW(&msg);
            }
        });
    });
}

unsafe extern "system" fn on_shown(_: HWINEVENTHOOK, _event: u32, hwnd: HWND, id_object: i32, id_child: i32, _: u32, _: u32) {
    if id_object == OBJID_WINDOW.0 && id_child == 0 && !hwnd.is_invalid() {
        shown(hwnd);
    }
}

/// A window was shown somewhere: hides it if it is a taskbar of Explorer's and they are to be hidden. Called for every
/// window shown anywhere, so whose it is (which opens its process) is asked last.
fn shown(hwnd: HWND) {
    if !HIDDEN.load(Ordering::SeqCst) || !is_taskbar_class(&crate::util::class_name(hwnd)) {
        return;
    }
    if unsafe { IsWindowVisible(hwnd) }.as_bool() && crate::util::is_explorer_window(hwnd) && hide(hwnd) {
        crate::log!("appbar: Explorer showed its taskbar; hidden again");
        // A new Explorer's, or a new screen's.
        clear(hwnd);
    }
}

/// What a taskbar that Hull made transparent carries, so that whoever gives it back (the guard, `hull --restore`) knows.
const CLEAR: PCWSTR = w!("HullClear");

/// Makes a taskbar of Explorer's see-through as well. Explorer hides it only when it gets to it, and it can be busy for
/// seconds; Windows itself draws nothing of a window as transparent as this, whatever Explorer does meanwhile. Setting the
/// style waits for Explorer: only on the thread that listens.
fn clear(h: HWND) {
    unsafe {
        if GetPropW(h, CLEAR).is_invalid() {
            let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
            // Another program's doing: it is left as it is.
            if style & WS_EX_LAYERED.0 as isize != 0 {
                return;
            }
            // Marked first: a window with the style alone is not drawn, and whoever gives it back has to know.
            let _ = SetPropW(h, CLEAR, Some(HANDLE(1 as *mut _)));
            SetWindowLongPtrW(h, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
        }
        {
            let _held = HIDING.lock().unwrap_or_else(|e| e.into_inner());
            if HIDDEN.load(Ordering::SeqCst) {
                if let Err(e) = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA) {
                    crate::log!("appbar: Explorer's taskbar could not be made transparent: {}", e.message());
                }
                return;
            }
        }
        // Given back while Explorer was waited for.
        solid(h);
    }
}

/// Takes the transparency off: at once, then the style, which waits for Explorer.
fn solid(h: HWND) {
    unsafe {
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) & !(WS_EX_LAYERED.0 as isize));
        let _ = RemovePropW(h, CLEAR);
    }
}

/// Takes it off where Hull put it on: this one, or one that crashed.
fn unclear(h: HWND) {
    if !unsafe { GetPropW(h, CLEAR) }.is_invalid() {
        solid(h);
    }
}

/// Whether anything of a taskbar can be seen (for the self-test).
pub fn can_be_seen(h: HWND) -> bool {
    let mut alpha = 255u8;
    let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
    let given = unsafe { GetLayeredWindowAttributes(h, None, Some(&mut alpha), Some(&mut flags)) }.is_ok();
    unsafe { IsWindowVisible(h) }.as_bool() && !(given && flags.contains(LWA_ALPHA) && alpha == 0)
}

/// Held while one of the taskbars is hidden, and while it is decided that they are given back: else the thread that listens
/// could hide one just after it was shown for good.
static HIDING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Hides one of Explorer's taskbars, unless they were given back meanwhile.
fn hide(h: HWND) -> bool {
    let _held = HIDING.lock().unwrap_or_else(|e| e.into_inner());
    let on = HIDDEN.load(Ordering::SeqCst);
    if on {
        set_visible(h, false);
    }
    on
}

/// Hides or shows one of Explorer's taskbar windows, queued in Explorer's own thread (`SWP_ASYNCWINDOWPOS`): a plain call
/// waits for Explorer, which may be hung or restarting, and would hang Hull's thread with it (RustyFiles' `tbwin.rs`).
fn set_visible(h: HWND, on: bool) {
    let show = if on { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
    unsafe {
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, show | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS);
    }
}

/// Shows Explorer's taskbars again (also safe to call when Hull never hid them).
pub fn show_explorer_taskbar() {
    {
        let _held = HIDING.lock().unwrap_or_else(|e| e.into_inner());
        HIDDEN.store(false, Ordering::SeqCst);
    }
    restore_strip();
    for h in explorer_taskbars() {
        set_visible(h, true);
        unclear(h);
    }
    // Explorer re-applies its work area when told the taskbar was (re)created.
    unsafe {
        let msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        if let Ok(tray) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
            let _ = SendNotifyMessageW(tray, WM_SETTINGCHANGE, windows::Win32::Foundation::WPARAM(SPI_SETWORKAREA.0 as usize), LPARAM(0));
        }
        let _ = msg;
    }
}

/// Restores on panic, before the process ends (the release profile aborts on panic, which still runs the hook).
fn install_panic_restore() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if HIDDEN.load(Ordering::SeqCst) {
                show_explorer_taskbar();
            }
            prev(info);
        }));
    });
}

pub fn owes_restore() -> bool {
    HIDDEN.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: RECT = RECT { left: -1920, top: -200, right: 0, bottom: 880 };

    #[test]
    fn strips_and_what_they_leave() {
        let (top, bottom) = (strip(SCREEN, Edge::Top, 40), strip(SCREEN, Edge::Bottom, 70));
        assert_eq!(top, RECT { bottom: -160, ..SCREEN });
        assert_eq!(bottom, RECT { top: 810, ..SCREEN });
        assert_eq!(left_over(SCREEN, &[(Edge::Top, top), (Edge::Bottom, bottom)]), RECT { top: -160, bottom: 810, ..SCREEN });
        let (left, right) = (strip(SCREEN, Edge::Left, 40), strip(SCREEN, Edge::Right, 70));
        assert_eq!(left_over(SCREEN, &[(Edge::Left, left), (Edge::Right, right)]), RECT { left: -1880, right: -70, ..SCREEN });
        assert_eq!(left_over(SCREEN, &[]), SCREEN);
    }

    #[test]
    fn taskbars_are_the_main_one_and_every_other_screens() {
        assert!(is_taskbar_class("Shell_TrayWnd") && is_taskbar_class("Shell_SecondaryTrayWnd"));
        // What else is shown there: Hull's dock, and the parts and pop-ups of Explorer's own.
        for other in ["HullTaskbar", "TrayNotifyWnd", "XamlExplorerHostIslandWindow", "CabinetWClass", "shell_traywnd", ""] {
            assert!(!is_taskbar_class(other), "{other}");
        }
    }

    #[test]
    fn a_strip_is_set_once_and_again_only_when_it_changes_or_was_not_answered() {
        let run = |last, answered| {
            let mut set = 0;
            let got = settle(Edge::Bottom, 70, SCREEN, last, |m, _| {
                set += (m == ABM_SETPOS) as i32;
                answered
            });
            (got.1, set)
        };
        let there = strip(SCREEN, Edge::Bottom, 70);
        assert_eq!(run(None, true), (true, 1));
        assert_eq!(run(Some(there), true), (true, 0));
        assert_eq!(run(Some(strip(SCREEN, Edge::Bottom, 50)), true), (true, 1));
        // Explorer did not hear it: not taken for given, so it is asked again the next time.
        assert_eq!(run(None, false), (false, 1));
    }
}
