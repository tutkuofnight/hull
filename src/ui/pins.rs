//! Pinned apps on the dock, and which tile an unread notification belongs to.
//!
//! A pin is a program's path, or a Store app's ID (`Microsoft.WindowsCalculator_8wekyb3d8bbwe!App`), kept in order in
//! `[dock] pinned`. On the dock an app has one tile, whatever the number of its windows. Each pin keeps its place: it
//! holds its open windows, and with none its tile starts the app. Apps that are not pinned follow, in the order they were
//! opened (or dragged to).

use crate::sys::apps::{self, Entry, Target};
use crate::sys::tasks::{self, Picture, Task, in_package};
use crate::util;

/// Where a tile on the dock comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slot {
    /// A pinned app with no window open (index into the pins).
    Pin(usize),
    /// An app's windows (indices into the windows), never none.
    Windows(Vec<usize>),
}

/// The dock's tiles in order, from the number of pins and, for each window in its order, the pin it belongs to and the app
/// it is of (None: not known, so a tile of its own). Pure.
pub fn arrange(pins: usize, windows: &[(Option<usize>, Option<String>)]) -> Vec<Slot> {
    let mut out: Vec<Slot> = (0..pins)
        .map(|p| {
            let w: Vec<usize> = windows.iter().enumerate().filter(|(_, w)| w.0 == Some(p)).map(|(i, _)| i).collect();
            if w.is_empty() { Slot::Pin(p) } else { Slot::Windows(w) }
        })
        .collect();
    let mut apps: Vec<(&Option<String>, Vec<usize>)> = Vec::new();
    for (i, (_, app)) in windows.iter().enumerate().filter(|(_, w)| w.0.is_none_or(|p| p >= pins)) {
        match apps.iter_mut().find(|(a, _)| app.is_some() && *a == app) {
            Some((_, w)) => w.push(i),
            None => apps.push((app, vec![i])),
        }
    }
    out.extend(apps.into_iter().map(|(_, w)| Slot::Windows(w)));
    out
}

/// A site installed as an app by a browser, which has the browser's program and an ID of its own. Pure.
fn is_web_app(app_id: Option<&str>) -> bool {
    app_id.is_some_and(|a| a.contains("_crx_"))
}

/// What windows of the same app have in common: the Store app or the program (None: not known). Pure.
pub fn app_of(exe: Option<&str>, app_id: Option<&str>) -> Option<String> {
    match exe {
        Some(e) if !in_package(e) && !is_web_app(app_id) => Some(e.to_lowercase()),
        _ => app_id.map(str::to_lowercase),
    }
}

/// A Store app's ID (else a program's path, or another name of "All apps"). Pure.
pub fn is_store(pin: &str) -> bool {
    matches!(apps::classify(pin), Target::Packaged(_))
}

/// A file's path: a program, mostly. What is neither this nor a Store app is something else of "All apps", kept by the
/// name the shell has for it: a game's shortcut from Steam (`steam://rungameid/1`), a console, a help file. Such a pin
/// starts its app; the app's windows have a program of their own and stand beside it. A program on another PC
/// (`\\nas\tools\app.exe`) is a program too. Pure.
pub fn is_program(pin: &str) -> bool {
    pin.starts_with(r"\\") || matches!(apps::classify(pin), Target::Path(_))
}

/// What pinning a window keeps: its Store app's ID for a Store app, else its program's path. None for Hull's own windows
/// and windows whose program is not known. Pure.
pub fn key_of(exe: Option<&str>, app_id: Option<&str>, own_exe: &str) -> Option<String> {
    let store_id = app_id.filter(|a| is_store(a)).map(str::to_string);
    match exe {
        Some(e) if e.eq_ignore_ascii_case(own_exe) => None,
        Some(e) if in_package(e) => store_id,
        Some(e) => Some(e.to_string()),
        None => store_id,
    }
}

/// Whether a window (its program, its app ID) belongs to a pin. Pure.
pub fn matches(pin: &str, exe: Option<&str>, app_id: Option<&str>) -> bool {
    if is_store(pin) {
        app_id.is_some_and(|a| a.eq_ignore_ascii_case(pin))
    } else {
        exe.is_some_and(|e| e.eq_ignore_ascii_case(pin)) && !is_web_app(app_id)
    }
}

/// Of the pins found elsewhere (on Windows' own taskbar), those the dock does not have yet, in their order. Pure.
pub fn not_yet(have: &[String], found: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in found {
        if !have.iter().chain(&out).any(|h| h.eq_ignore_ascii_case(&p)) {
            out.push(p);
        }
    }
    out
}

/// What is said when the taskbar's pins were added: how many were. Pure.
pub fn said_of_added(n: usize) -> String {
    match n {
        0 => "Nothing new to pin".into(),
        1 => "Pinned 1 app".into(),
        n => format!("Pinned {n} apps"),
    }
}

/// Hull's own program, as windows report it.
pub fn own_exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// An app's name: from "All apps" when it is listed there, else from its program's file name or its Store ID.
pub fn name(pin: &str, index: &[Entry]) -> String {
    let listed = index.iter().find(|e| {
        e.is_app
            && match &e.target {
                Target::Packaged(id) => id.eq_ignore_ascii_case(pin),
                Target::Path(p) => p.eq_ignore_ascii_case(pin),
                Target::Shell(s) => s.eq_ignore_ascii_case(pin) || e.link.as_ref().is_some_and(|(prog, _)| prog.eq_ignore_ascii_case(pin)),
            }
    });
    if let Some(e) = listed {
        return e.name.clone();
    }
    fallback_name(pin)
}

/// A readable name without "All apps": `notepad.exe` → Notepad, `Microsoft.WindowsCalculator_8wekyb3d8bbwe!App` →
/// WindowsCalculator. Pure.
pub fn fallback_name(pin: &str) -> String {
    let base = if is_store(pin) {
        let family = pin.split('!').next().unwrap_or(pin);
        let family = family.split('_').next().unwrap_or(family);
        family.rsplit('.').next().unwrap_or(family).to_string()
    } else {
        let f = util::file_name(pin);
        f.rsplit_once('.').map_or(f, |(s, _)| s).to_string()
    };
    let mut c = base.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => base,
    }
}

/// The app's logo, from the shell.
pub fn picture(pin: &str) -> Option<Picture> {
    if is_program(pin) { tasks::file_picture(pin, 96) } else { tasks::file_picture(&format!("shell:AppsFolder\\{pin}"), 96) }
}

/// Starts the app, with files to open when given (a program only: Store apps start without them).
pub fn launch(pin: &str, files: &[String]) {
    if !is_program(pin) {
        super::opening::target(apps::classify(pin));
    } else {
        super::opening::program(pin.to_string(), files.iter().map(|f| format!("\"{f}\"")).collect::<Vec<_>>().join(" "));
    }
}

/// Opens the program's folder with it selected (programs only).
pub fn show_in_folder(pin: &str) {
    if !is_program(pin) {
        return;
    }
    let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{pin}")).spawn();
}

/// The pin a window belongs to, if any.
pub fn pin_of(pins: &[String], t: &Task, app_id: Option<&str>) -> Option<usize> {
    pins.iter().position(|p| matches(p, t.exe.as_deref(), app_id))
}

/// Whether an unread notification (its app's ID and name) is from this app (its program, app ID and name). Pure.
pub fn note_is_from(note_id: &str, note_app: &str, exe: Option<&str>, app_id: Option<&str>, name: &str) -> bool {
    if !note_id.is_empty() {
        if app_id.is_some_and(|a| a.eq_ignore_ascii_case(note_id)) {
            return true;
        }
        // Desktop programs without an ID of their own are named by their path (`{known folder}\...\app.exe`).
        if note_id.contains('\\') && exe.is_some_and(|e| util::file_name(e).eq_ignore_ascii_case(util::file_name(note_id))) {
            return true;
        }
    }
    !note_app.is_empty() && note_app.eq_ignore_ascii_case(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_keep_their_place_and_hold_their_windows() {
        // Pins 0 (two windows open) and 1 (none); windows 1, 3 and 4 are not pinned, 1 and 4 of the same app.
        let of = |p: Option<usize>, app: &str| (p, (!app.is_empty()).then(|| app.to_string()));
        let w = [of(Some(0), "a"), of(None, "b"), of(Some(0), "a"), of(None, "c"), of(None, "b")];
        assert_eq!(arrange(2, &w), vec![Slot::Windows(vec![0, 2]), Slot::Pin(1), Slot::Windows(vec![1, 4]), Slot::Windows(vec![3])]);
        assert_eq!(arrange(0, &[of(None, ""), of(None, "")]), vec![Slot::Windows(vec![0]), Slot::Windows(vec![1])], "not known: apart");
        assert_eq!(arrange(1, &[]), vec![Slot::Pin(0)]);
    }

    #[test]
    fn windows_of_one_app() {
        let brave = Some(r"C:\Brave\brave.exe");
        assert_eq!(app_of(brave, Some("Brave")), app_of(Some(r"c:\brave\BRAVE.exe"), Some("Brave.Profile1")), "its profiles too");
        assert_ne!(app_of(brave, Some("Brave._crx_abc")), app_of(brave, None), "a site installed as an app is its own");
        assert!(!matches(r"C:\Brave\brave.exe", brave, Some("Brave._crx_abc")));
        let host = Some(r"C:\Windows\System32\ApplicationFrameHost.exe");
        assert_ne!(app_of(host, Some("Calc_8!App")), app_of(host, Some("Photos_8!App")));
        assert_eq!(app_of(host, None), None);
    }

    #[test]
    fn an_app_without_a_program_is_kept_by_its_name_in_all_apps() {
        let game = "steam://rungameid/1";
        assert!(!is_store(game) && !is_program(game));
        assert!(is_program(r"C:\Windows\notepad.exe") && !is_program("Calc_8!App") && is_store("Calc_8!App"));
        assert!(is_program(r"\\nas\tools\app.exe"), "one on another PC is started by its path");
        assert!(!is_program(r"{6D809377-6AF0-444B-8957-A3773F02200E}\Notes\notes.exe"), "the shell's own name for one");
        let index = vec![
            Entry { name: "A game".into(), target: apps::classify(game), is_app: true, link: None },
            Entry { name: "Notes".into(), target: apps::classify(r"{6D80}\Notes\notes.exe"), is_app: true, link: Some((r"C:\Notes\notes.exe".into(), String::new())) },
        ];
        assert_eq!([name(game, &index), name(r"c:\notes\NOTES.exe", &index)], ["A game", "Notes"]);
        // Its windows have a program of their own: none is taken for the pin's.
        assert!(!matches(game, Some(r"C:\Steam\steamapps\common\Game\game.exe"), None));
    }

    #[test]
    fn what_a_pin_keeps() {
        let own = r"C:\hull\hull.exe";
        assert_eq!(key_of(Some(r"C:\Windows\notepad.exe"), None, own).as_deref(), Some(r"C:\Windows\notepad.exe"));
        assert_eq!(key_of(Some(r"C:\hull\hull.exe"), None, own), None, "Hull's own windows");
        let calc = "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App";
        assert_eq!(key_of(Some(r"C:\Windows\System32\ApplicationFrameHost.exe"), Some(calc), own).as_deref(), Some(calc));
        assert_eq!(key_of(Some(r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.0\wt.exe"), Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"), own).as_deref(), Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"));
        assert_eq!(key_of(Some(r"C:\Program Files\WindowsApps\x\x.exe"), Some("Chrome"), own), None, "no Store ID to start it by");
        assert!(matches(calc, None, Some(calc)));
        assert!(matches(r"c:\windows\NOTEPAD.exe", Some(r"C:\Windows\notepad.exe"), None));
        assert!(!matches(r"C:\Windows\notepad.exe", None, None));
    }

    #[test]
    fn only_what_the_dock_does_not_have_is_added() {
        let v = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let have = v(&[r"C:\notes.exe", "Files_1!App"]);
        assert_eq!(not_yet(&have, v(&[r"c:\NOTES.exe", r"C:\code.exe", "files_1!app", "Paint_1!App", r"C:\CODE.exe"])), v(&[r"C:\code.exe", "Paint_1!App"]));
        assert!(not_yet(&have, have.clone()).is_empty() && not_yet(&have, Vec::new()).is_empty());
        assert_eq!(not_yet(&[], v(&["a", "b"])), v(&["a", "b"]), "in the taskbar's order");
        assert_eq!([said_of_added(0), said_of_added(1), said_of_added(5)], ["Nothing new to pin", "Pinned 1 app", "Pinned 5 apps"]);
    }

    #[test]
    fn names() {
        assert_eq!(fallback_name(r"C:\Windows\notepad.exe"), "Notepad");
        assert_eq!(fallback_name("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), "WindowsCalculator");
    }

    #[test]
    fn whose_notification() {
        assert!(note_is_from("Chrome", "Google Chrome", Some(r"C:\x\chrome.exe"), Some("Chrome"), "Chrome"));
        assert!(note_is_from(r"{6D809377-6AF0-444B-8957-A3773F02200E}\App\app.exe", "", Some(r"C:\Program Files\App\APP.exe"), None, "App"));
        assert!(note_is_from("", "Discord", Some(r"C:\d\Discord.exe"), None, "discord"));
        assert!(!note_is_from("Chrome", "Google Chrome", Some(r"C:\Windows\notepad.exe"), None, "Notepad"));
    }
}
