//! Everything Hull can be told to do, in one list: an id, a name, the keys it comes with and what runs. The search
//! palette (`>`), the shortcuts in Settings, the trackpad's clicks and `hull run <id>` all read it, so a command added
//! here is everywhere.
//!
//! Keys are written "Win+Shift+C". "Win" alone is a tap of the Windows key. The user's own are in the settings file
//! (`[keys]`), only where they differ from the ones here.

use windows::Win32::Foundation::HWND;

use super::config::Config;
use super::draw::icon;
use super::{launcher, notif, quick, with_app};
use crate::sys;
use crate::sys::power::Leave;

#[derive(Clone, Copy, Debug)]
pub struct Command {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub icon: &'static str,
    /// The shortcuts it comes with.
    pub keys: &'static [&'static str],
}

const fn cmd(group: &'static str, id: &'static str, label: &'static str, icon: &'static str, keys: &'static [&'static str]) -> Command {
    Command { id, label, group, icon, keys }
}

const OPEN: &str = "Open";
const WIN: &str = "Windows";
const DOCK: &str = "Dock apps";
const SWITCH: &str = "Switches";
const SOUND: &str = "Sound and media";
const CAPTURE: &str = "Capture";
const HULL: &str = "Hull";
const POWER: &str = "Power";

pub const COMMANDS: [Command; 85] = [
    cmd(OPEN, "search", "Search", icon::SEARCH, &["Win", "Win+S"]),
    cmd(OPEN, "commands", "Search commands", icon::SEARCH, &[]),
    cmd(OPEN, "control", "Control centre", icon::CONTROLS, &["Win+A"]),
    cmd(OPEN, "notifications", "Notifications", icon::BELL, &["Win+N"]),
    cmd(OPEN, "calendar", "Calendar", icon::CLOCK, &[]),
    cmd(OPEN, "clipboard", "Clipboard history", icon::CLIPBOARD, &["Win+V"]),
    cmd(OPEN, "shelf", "Shelf", icon::SHELF, &[]),
    cmd(OPEN, "overview", "Task View", icon::GRID, &["Win+Tab"]),
    cmd(OPEN, "files", "File manager", icon::FOLDER, &["Win+E"]),
    cmd(OPEN, "wifi-networks", "Wi-Fi networks", icon::WIFI, &[]),
    cmd(OPEN, "bluetooth-devices", "Bluetooth devices", icon::BLUETOOTH, &[]),
    cmd(OPEN, "mixer", "App volumes and output", icon::MIXER, &[]),
    cmd(OPEN, "project", "Project to a screen", icon::PROJECT, &[]),
    cmd(OPEN, "cast", "Cast", icon::CAST, &[]),
    cmd(OPEN, "keyboard", "Keyboard layouts", icon::KEYBOARD, &[]),
    cmd(OPEN, "eject", "Eject a USB drive", icon::USB, &[]),
    cmd(OPEN, "windows-settings", "Windows settings", icon::SETTINGS, &[]),
    cmd(WIN, "desktop", "Show desktop", icon::DESKTOP, &["Win+D"]),
    cmd(WIN, "minimize-all", "Minimize all windows", icon::MINIMIZE, &["Win+M"]),
    cmd(WIN, "restore-all", "Bring minimized windows back", icon::WINDOW, &["Win+Shift+M"]),
    cmd(WIN, "snap", "Snap layouts", icon::WINDOW, &["Win+Z"]),
    cmd(WIN, "snap-left", "Snap left", icon::WINDOW, &["Win+Left"]),
    cmd(WIN, "snap-right", "Snap right", icon::WINDOW, &["Win+Right"]),
    cmd(WIN, "snap-up", "Maximize or snap up", icon::WINDOW, &["Win+Up"]),
    cmd(WIN, "snap-down", "Restore or snap down", icon::WINDOW, &["Win+Down"]),
    cmd(WIN, "close-window", "Close the window in front", icon::CLOSE, &[]),
    cmd(WIN, "force-quit", "Force quit the app in front", icon::WARN, &[]),
    cmd(WIN, "switch-windows", "Switch to the last window", icon::WINDOW, &[]),
    cmd(WIN, "desktop-next", "Next desktop", icon::CHEVRON, &[]),
    cmd(WIN, "desktop-previous", "Previous desktop", icon::CHEVRON_LEFT, &[]),
    cmd(WIN, "window-to-desktop-1", "Move the window to desktop 1", icon::DESKTOP, &["Win+Ctrl+1"]),
    cmd(WIN, "window-to-desktop-2", "Move the window to desktop 2", icon::DESKTOP, &["Win+Ctrl+2"]),
    cmd(WIN, "window-to-desktop-3", "Move the window to desktop 3", icon::DESKTOP, &["Win+Ctrl+3"]),
    cmd(WIN, "window-to-desktop-4", "Move the window to desktop 4", icon::DESKTOP, &["Win+Ctrl+4"]),
    cmd(WIN, "window-to-desktop-5", "Move the window to desktop 5", icon::DESKTOP, &["Win+Ctrl+5"]),
    cmd(WIN, "window-to-desktop-6", "Move the window to desktop 6", icon::DESKTOP, &["Win+Ctrl+6"]),
    cmd(WIN, "window-to-desktop-7", "Move the window to desktop 7", icon::DESKTOP, &["Win+Ctrl+7"]),
    cmd(WIN, "window-to-desktop-8", "Move the window to desktop 8", icon::DESKTOP, &["Win+Ctrl+8"]),
    cmd(WIN, "window-to-desktop-9", "Move the window to desktop 9", icon::DESKTOP, &["Win+Ctrl+9"]),
    cmd(DOCK, "app-1", "App 1 on the dock", icon::DOCK, &["Win+1"]),
    cmd(DOCK, "app-2", "App 2 on the dock", icon::DOCK, &["Win+2"]),
    cmd(DOCK, "app-3", "App 3 on the dock", icon::DOCK, &["Win+3"]),
    cmd(DOCK, "app-4", "App 4 on the dock", icon::DOCK, &["Win+4"]),
    cmd(DOCK, "app-5", "App 5 on the dock", icon::DOCK, &["Win+5"]),
    cmd(DOCK, "app-6", "App 6 on the dock", icon::DOCK, &["Win+6"]),
    cmd(DOCK, "app-7", "App 7 on the dock", icon::DOCK, &["Win+7"]),
    cmd(DOCK, "app-8", "App 8 on the dock", icon::DOCK, &["Win+8"]),
    cmd(DOCK, "app-9", "App 9 on the dock", icon::DOCK, &["Win+9"]),
    cmd(DOCK, "app-10", "App 10 on the dock", icon::DOCK, &["Win+0"]),
    cmd(SWITCH, "wifi", "Wi-Fi on or off", icon::WIFI, &[]),
    cmd(SWITCH, "bluetooth", "Bluetooth on or off", icon::BLUETOOTH, &[]),
    cmd(SWITCH, "airplane", "Airplane mode", icon::PLANE, &[]),
    cmd(SWITCH, "dnd", "Do not disturb", icon::DND, &[]),
    cmd(SWITCH, "dark", "Dark mode", icon::CONTRAST, &[]),
    cmd(SWITCH, "awake", "Keep awake", icon::CUP, &[]),
    cmd(SWITCH, "hotspot", "Mobile hotspot", icon::HOTSPOT, &[]),
    cmd(SWITCH, "nightlight", "Night light settings", icon::SUNSET, &[]),
    cmd(SOUND, "mic", "Mute the microphone", icon::MIC, &[]),
    cmd(SOUND, "mute", "Mute", icon::SPEAKER, &[]),
    cmd(SOUND, "next-output", "Switch sound output", icon::HEADPHONES, &[]),
    cmd(SOUND, "volume-up", "Volume up", icon::VOLUME, &[]),
    cmd(SOUND, "volume-down", "Volume down", icon::VOLUME, &[]),
    cmd(SOUND, "play", "Play or pause", icon::PLAY, &[]),
    cmd(SOUND, "next", "Next track", icon::NEXT, &[]),
    cmd(SOUND, "previous", "Previous track", icon::PREV, &[]),
    cmd(CAPTURE, "screenshot", "Screenshot", icon::CROP, &[]),
    cmd(CAPTURE, "text", "Screenshot to text", icon::TEXT, &[]),
    cmd(CAPTURE, "record", "Record the screen", icon::RECORD, &[]),
    cmd(CAPTURE, "color-picker", "Colour picker", icon::DROPPER, &["Win+Shift+C"]),
    cmd(HULL, "settings", "Hull settings", icon::SLIDERS, &["Win+Ctrl+I"]),
    cmd(HULL, "shortcuts", "Hull's shortcuts", icon::KEYBOARD, &[]),
    cmd(HULL, "next-theme", "Next theme", icon::CONTRAST, &[]),
    cmd(HULL, "edit-controls", "Edit the control centre", icon::PENCIL, &[]),
    cmd(HULL, "welcome", "Show the welcome", icon::INFO, &[]),
    cmd(HULL, "restart-hull", "Restart Hull", icon::RESET, &[]),
    cmd(HULL, "quit", "Quit Hull", icon::CLOSE, &[]),
    cmd(POWER, "power-menu", "Power menu", icon::POWER, &["Win+X"]),
    cmd(POWER, "lock", "Lock screen", icon::LOCK, &[]),
    cmd(POWER, "sleep", "Sleep", icon::SLEEP, &[]),
    cmd(POWER, "hibernate", "Hibernate", icon::SLEEP, &[]),
    cmd(POWER, "sign-out", "Sign out", icon::PERSON, &[]),
    cmd(POWER, "restart", "Restart the PC", icon::REFRESH, &[]),
    cmd(POWER, "shut-down", "Shut down", icon::POWER, &[]),
    cmd(POWER, "brightness-up", "Brightness up", icon::SUN, &[]),
    cmd(POWER, "brightness-down", "Brightness down", icon::SUN, &[]),
];

pub fn find(id: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// What else a command is looked for as.
pub fn words(id: &str) -> &'static str {
    match id {
        "sleep" => "suspend standby",
        "force-quit" => "kill end-task terminate not-responding",
        id if id.starts_with(TO_DESKTOP) => "send virtual-desktop workspace",
        "next-output" => "speakers headphones audio device",
        "text" => "ocr copy-text extract-text ss-to-text read",
        "eject" => "safely remove unplug pendrive flash",
        "sign-out" => "signout logout log-out logoff log-off",
        "restart" => "reboot",
        "welcome" => "tour intro tips help guide getting-started first-run",
        "shut-down" => "shutdown power-off poweroff turn-off",
        _ => "",
    }
}

/// Whether this PC can do it (it is not offered where it cannot).
pub fn usable(c: &Command) -> bool {
    match c.id.strip_prefix(TO_DESKTOP) {
        Some(n) => n.parse().is_ok_and(|n: usize| n <= sys::desktops::read().0),
        None => c.id != "hibernate" || sys::power::can_hibernate(),
    }
}

/// What a command that loses what is not saved asks first, so that one press too many does not do it. `on`: the window it is
/// for.
pub fn asks_first(id: &str, on: HWND) -> Option<String> {
    Some(match id {
        "sign-out" => "Again to sign out".into(),
        "restart" => "Again to restart the PC".into(),
        "shut-down" => "Again to shut down".into(),
        "force-quit" => format!("Again to force quit {}", app_name(on)?),
        _ => return None,
    })
}

/// The app a window belongs to, by name (None: it is no app's window).
fn app_name(h: HWND) -> Option<String> {
    sys::tasks::is_task(h).then(|| sys::tasks::program_of(h)).flatten().map(|p| sys::mixer::program_name(&p.1))
}

thread_local! {
    /// Asked for once, for which window, and until when a second time does it.
    static ASKED: std::cell::Cell<Option<(&'static str, HWND, std::time::Instant)>> = const { std::cell::Cell::new(None) };
}

/// Said yes to already (the search palette asks on its own row).
pub fn agreed(id: &'static str, on: HWND) {
    ASKED.set(Some((id, on, std::time::Instant::now() + std::time::Duration::from_secs(4))));
}

/// Whether the panel a command opens is open (None: it has none of its own).
pub fn is_open(id: &str) -> Option<bool> {
    with_app(|a| {
        Some(match id {
            "search" | "commands" => a.launcher.open,
            "control" | "wifi-networks" | "bluetooth-devices" | "mixer" | "project" | "keyboard" => a.quick.pres.open,
            "notifications" => a.notif.pres.open,
            "calendar" => a.calendar.open,
            "shelf" => a.shelf.open,
            "color-picker" => a.picker.open || a.picker.picking(),
            "overview" => a.overview.open,
            "power-menu" => a.power.open,
            _ => return None,
        })
    })
    .flatten()
}

pub fn run(id: &str) -> bool {
    run_on(id, unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() })
}

/// `fg`: the window that is meant, for the commands that are about one.
pub fn run_on(id: &str, fg: HWND) -> bool {
    let Some(c) = find(id) else { return false };
    crate::log!("command: {id}");
    if let Some(ask) = asks_first(c.id, fg) {
        let yes = ASKED.take().is_some_and(|(id, on, until)| id == c.id && (on == fg || c.id != "force-quit") && std::time::Instant::now() < until);
        if !yes {
            agreed(c.id, fg);
            super::island::hint(c.icon, ask);
            return true;
        }
    }
    super::screens::forget_anchor();
    match c.id {
        "search" => launcher::toggle(),
        "commands" if is_open("commands") == Some(true) => launcher::toggle(),
        "commands" => launcher::open_with(">"),
        "control" => quick::toggle(),
        "notifications" => notif::toggle_panel(),
        "calendar" => super::calendar::toggle(),
        "clipboard" => super::clipboard::toggle(),
        "shelf" => super::shelf::toggle(),
        "color-picker" => super::picker::toggle(),
        "overview" => super::overview::toggle(),
        "files" => super::opening::start("the file manager", Default::default(), || {
            sys::apps::open_file_manager();
            Ok(())
        }),
        "wifi-networks" => quick::toggle_detail("wifi"),
        "bluetooth-devices" => quick::toggle_detail("bluetooth"),
        "mixer" | "project" | "keyboard" => quick::toggle_detail(c.id),
        "windows-settings" => {
            super::opening::uri("ms-settings:");
        }
        "desktop" => super::show_desktop(),
        "minimize-all" => super::minimize_all(),
        "restore-all" => super::restore_all(),
        "snap" => super::snap_picker::open(fg),
        // After Win+D the dock or the desktop is in front: not for the arrows to move.
        id if id.starts_with("snap-") && !sys::snap::moves(fg) => {}
        "snap-left" => sys::snap::arrow(fg, sys::snap::Arrow::Left),
        "snap-right" => sys::snap::arrow(fg, sys::snap::Arrow::Right),
        "snap-up" => sys::snap::arrow(fg, sys::snap::Arrow::Up),
        "snap-down" => sys::snap::arrow(fg, sys::snap::Arrow::Down),
        "close-window" if sys::tasks::is_task(fg) => sys::tasks::close(fg),
        "force-quit" => match app_name(fg).map(|n| (sys::tasks::force_quit(fg), n)) {
            Some((Ok(()), n)) => super::island::hint(icon::CLOSE, format!("{n} was ended")),
            Some((Err(e), _)) => super::island::hint(icon::WARN, e),
            None => super::island::hint(icon::WARN, "No app is in front"),
        },
        "next-output" => super::spawn("hull-output", || {
            let all = sys::mixer::outputs().unwrap_or_default();
            let said = match sys::mixer::after(&all) {
                Some(o) => sys::mixer::set_output(&o.id).map(|_| o.name.clone()).unwrap_or_else(|e| e),
                None => all.first().map_or("No sound output".into(), |o| format!("Only {}", o.name)),
            };
            super::ui_call(move || {
                super::follow_volume();
                quick::refresh_sound();
                super::island::hint(icon::SPEAKER, said);
            });
        }),
        "text" => super::grab::open(),
        "eject" => super::spawn("hull-eject", || {
            let all = sys::eject::drives();
            super::ui_call(move || match &all[..] {
                [] => super::island::hint(icon::USB, "No USB drive is in"),
                [one] => eject(one.clone()),
                // Which one is chosen in the search.
                _ => launcher::open_with("eject"),
            });
        }),
        // Held by the fingers on the trackpad, it is the whole switcher (`ui::on_swipe`).
        "switch-windows" => {
            super::switcher::next(false, false);
            super::switcher::commit();
        }
        "desktop-next" => sys::desktops::switch(1),
        "desktop-previous" => sys::desktops::switch(-1),
        "mute" => {
            sys::audio::toggle_mute();
        }
        "volume-up" => quick::nudge("volume", true),
        "volume-down" => quick::nudge("volume", false),
        "brightness-up" => quick::nudge("brightness", true),
        "brightness-down" => quick::nudge("brightness", false),
        "play" | "next" | "previous" => {
            let what = match c.id {
                "next" => sys::media::Cmd::Next,
                "previous" => sys::media::Cmd::Prev,
                _ => sys::media::Cmd::Toggle,
            };
            super::spawn("hull-media-command", move || {
                sys::media::send(what);
                quick::refresh_media();
            });
        }
        "settings" => super::settings::open(),
        "shortcuts" => super::settings::open_at("shortcuts"),
        "next-theme" => {
            let mut now = super::config::Config::clone(&super::config::get());
            let l = super::looks::next(&now);
            super::looks::apply(&mut now, l);
            super::settings::apply(|c| super::looks::apply(c, l));
            super::island::hint(icon::CONTRAST, l.name);
        }
        "edit-controls" => quick::edit_controls(),
        "welcome" => super::welcome::show(),
        "restart-hull" => super::settings::restart(&[]),
        "quit" => super::quit(),
        "power-menu" => super::power_menu::toggle_at_start(),
        "sleep" => super::power_menu::leave(Leave::Sleep),
        "hibernate" => super::power_menu::leave(Leave::Hibernate),
        "sign-out" => super::power_menu::leave(Leave::SignOut),
        "restart" => super::power_menu::leave(Leave::Restart),
        "shut-down" => super::power_menu::leave(Leave::ShutDown),
        id if id.starts_with(TO_DESKTOP) => to_desktop(fg, id[TO_DESKTOP.len()..].parse::<usize>().unwrap_or(1).saturating_sub(1)),
        id if id.starts_with("app-") => super::taskbar::activate_nth(id[4..].parse::<usize>().unwrap_or(1).saturating_sub(1)),
        // The rest are the control centre's own controls.
        id => quick::run(id),
    }
    true
}

const TO_DESKTOP: &str = "window-to-desktop-";

/// Takes a window along to another desktop (`to` counted from 0), goes there with it, and says why when it cannot.
fn to_desktop(fg: HWND, to: usize) {
    use windows::Win32::UI::WindowsAndMessaging::{GA_ROOTOWNER, GetAncestor, GetLastActivePopup, IsWindowVisible};
    // Pressed again before the window has arrived, that one is meant, not the one that has the front meanwhile.
    let again = sys::desktops::under_way();
    // From a dialog, its app's window goes.
    let fg = again.unwrap_or_else(|| if sys::tasks::is_task(fg) { fg } else { unsafe { GetAncestor(fg, GA_ROOTOWNER) } });
    if again.is_none() && !sys::tasks::is_task(fg) {
        return super::island::hint(icon::WARN, "No window is in front");
    }
    if sys::tasks::out_of_reach(fg) {
        return super::island::hint(icon::WARN, "Windows does not let Hull move a window of an administrator's app");
    }
    let h = fg.0 as isize;
    super::spawn("hull-to-desktop", move || {
        let r = sys::desktops::carry(HWND(h as *mut _), to);
        super::ui_call(move || {
            // Hiding it gave the front to another window, also when it then stayed where it was.
            let h = HWND(h as *mut _);
            if sys::desktops::under_way().is_none() && !sys::tasks::in_front(h) {
                let dialog = unsafe { GetLastActivePopup(h) };
                sys::tasks::activate(if unsafe { IsWindowVisible(dialog).as_bool() } { dialog } else { h });
            }
            if let Err(e) = r {
                super::island::hint(icon::WARN, e);
            }
        });
    });
}

/// Lets go of a USB drive and says how it went.
pub fn eject(d: sys::eject::Drive) {
    super::spawn("hull-eject", move || {
        let r = sys::eject::eject(&d);
        super::ui_call(move || match r {
            Ok(()) => super::island::hint(icon::USB, format!("{} can be unplugged", d.label())),
            Err(e) => super::island::hint(icon::WARN, e),
        });
    });
}

// ----------------------------------------------------------------------------------------------------------------- chords

pub const ALT: u32 = 1 << 16;
pub const CTRL: u32 = 2 << 16;
pub const SHIFT: u32 = 4 << 16;
pub const WINKEY: u32 = 8 << 16;

/// Keys by name. Letters, digits and F1 to F24 are worked out.
const KEYS: [(&str, u32); 32] = [
    ("Tab", 0x09), ("Enter", 0x0D), ("Esc", 0x1B), ("Space", 0x20), ("Backspace", 0x08), ("Delete", 0x2E), ("Insert", 0x2D), ("Home", 0x24), ("End", 0x23), ("PageUp", 0x21), ("PageDown", 0x22),
    ("Left", 0x25), ("Up", 0x26), ("Right", 0x27), ("Down", 0x28), ("Print", 0x2C), ("Pause", 0x13), ("Menu", 0x5D), (",", 0xBC), (".", 0xBE), ("/", 0xBF), (";", 0xBA), ("'", 0xDE), ("[", 0xDB),
    ("]", 0xDD), ("\\", 0xDC), ("-", 0xBD), ("=", 0xBB), ("`", 0xC0), ("NumAdd", 0x6B), ("NumSubtract", 0x6D), ("CapsLock", 0x14),
];

/// "Win+Shift+C" → the modifiers and the key, in one number ("Win" alone: the modifier, with no key). Pure.
pub fn parse_chord(s: &str) -> Option<u32> {
    let mut mods = 0;
    let mut key = None;
    let parts: Vec<&str> = s.split('+').map(str::trim).collect();
    for p in parts {
        match p.to_ascii_lowercase().as_str() {
            "win" | "super" | "meta" => mods |= WINKEY,
            "ctrl" | "control" => mods |= CTRL,
            "alt" => mods |= ALT,
            "shift" => mods |= SHIFT,
            "" => return None,
            k => {
                if key.is_some() {
                    return None;
                }
                key = Some(key_code(k)?);
            }
        }
    }
    match key {
        Some(k) => Some(mods | k),
        None if mods == WINKEY => Some(mods),
        None => None,
    }
}

fn key_code(k: &str) -> Option<u32> {
    let b = k.as_bytes();
    if b.len() == 1 && b[0].is_ascii_alphanumeric() {
        return Some(b[0].to_ascii_uppercase() as u32);
    }
    if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n)) {
        return Some(0x6F + n);
    }
    KEYS.iter().find(|x| x.0.eq_ignore_ascii_case(k)).map(|x| x.1)
}

/// The parts of a chord as they are shown: ["Win", "Shift", "C"]. Pure.
pub fn chord_parts(c: u32) -> Vec<String> {
    let mut out: Vec<String> = [(WINKEY, "Win"), (CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift")].iter().filter(|m| c & m.0 != 0).map(|m| m.1.to_string()).collect();
    let vk = c & 0xFFFF;
    if vk != 0 {
        out.push(match vk {
            0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
            0x70..=0x87 => format!("F{}", vk - 0x6F),
            _ => KEYS.iter().find(|k| k.1 == vk).map(|k| k.0.to_string()).unwrap_or_else(|| format!("Key{vk}")),
        });
    }
    out
}

pub fn chord_name(c: u32) -> String {
    chord_parts(c).join("+")
}

/// Why a chord cannot be a shortcut (None: it can). Pure.
pub fn refuse(c: u32) -> Option<&'static str> {
    let (mods, vk) = (c & !0xFFFF, c & 0xFFFF);
    if vk == 0 {
        return (mods != WINKEY).then_some("Add a key");
    }
    if chord_parts(c).last().is_some_and(|k| k.starts_with("Key")) {
        return Some("Hull does not know that key");
    }
    if mods & (WINKEY | CTRL | ALT) == 0 && !(0x70..=0x87).contains(&vk) {
        return Some("Add Win, Ctrl or Alt");
    }
    if c == WINKEY | 0x4C {
        return Some("Windows keeps Win+L for locking");
    }
    if c == CTRL | ALT | 0x2E {
        return Some("Windows keeps Ctrl+Alt+Delete");
    }
    if c == ALT | 0x09 || c == ALT | SHIFT | 0x09 {
        return Some("Alt+Tab is the window switcher");
    }
    None
}

/// A command's shortcuts now: the user's, else the ones it comes with. Pure.
pub fn keys_of(c: &Config, cmd: &Command) -> Vec<u32> {
    match c.keys.iter().find(|k| k.0 == cmd.id) {
        Some((_, v)) => v.iter().filter_map(|s| parse_chord(s)).collect(),
        None => cmd.keys.iter().filter_map(|s| parse_chord(s)).collect(),
    }
}

/// Every shortcut in use: chord and command. One the user gave a command stays with it, also when a new command comes with
/// the same. Win+V is Hull's only while it keeps a clipboard history. Pure.
pub fn bindings(c: &Config) -> Vec<(u32, &'static str)> {
    let mut out: Vec<(u32, &'static str)> = Vec::new();
    let own = |cmd: &&Command| c.keys.iter().any(|k| k.0 == cmd.id);
    for cmd in COMMANDS.iter().filter(own).chain(COMMANDS.iter().filter(|x| !own(x))) {
        if cmd.id == "clipboard" && !c.clipboard_history {
            continue;
        }
        for k in keys_of(c, cmd) {
            if !out.iter().any(|o| o.0 == k) {
                out.push((k, cmd.id));
            }
        }
    }
    out
}

/// The shortcuts Hull takes from Windows: all in use, but Win with an arrow while Explorer is there (`shell`: it is not).
/// Windows' own snapping has quarters, the next screen and what to put beside the window. Given to another command, or other
/// keys given to these, they are Hull's. Pure.
pub fn taken(c: &Config, shell: bool) -> Vec<u32> {
    let windows_own = |(k, id): &(u32, &'static str)| id.starts_with("snap-") && k & !0xFFFF == WINKEY && (0x25..=0x28).contains(&(k & 0xFFFF));
    bindings(c).into_iter().filter(|b| shell || !windows_own(b)).map(|b| b.0).collect()
}

/// Gives a command its shortcuts (as chords). Taken from whichever other commands had them; returns those commands. What
/// matches how a command comes is not written down. Pure.
pub fn set_keys(c: &mut Config, id: &'static str, chords: Vec<u32>) -> Vec<&'static str> {
    let mut lost = Vec::new();
    for cmd in COMMANDS.iter().filter(|x| x.id != id) {
        let now = keys_of(c, cmd);
        let left: Vec<u32> = now.iter().copied().filter(|k| !chords.contains(k)).collect();
        if left.len() != now.len() {
            lost.push(cmd.id);
            store(c, cmd, left);
        }
    }
    if let Some(cmd) = find(id) {
        store(c, cmd, chords);
    }
    lost
}

fn store(c: &mut Config, cmd: &Command, chords: Vec<u32>) {
    c.keys.retain(|k| k.0 != cmd.id);
    let default: Vec<u32> = cmd.keys.iter().filter_map(|s| parse_chord(s)).collect();
    if chords != default {
        c.keys.push((cmd.id.to_string(), chords.into_iter().map(chord_name).collect()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_read_and_write() {
        for s in ["Win+Shift+C", "Win", "Ctrl+Alt+F12", "Win+Tab", "Win+,", "Alt+Space", "Win+1"] {
            assert_eq!(chord_name(parse_chord(s).unwrap()), s, "{s}");
        }
        assert_eq!(parse_chord("shift+win+c"), parse_chord("Win+Shift+C"));
        for s in ["", "Ctrl", "Win+", "Win+A+B", "Win+Nope"] {
            assert_eq!(parse_chord(s), None, "{s}");
        }
        assert!(refuse(parse_chord("C").unwrap()).is_some() && refuse(parse_chord("Win+L").unwrap()).is_some());
        assert!(refuse(parse_chord("F9").unwrap()).is_none() && refuse(WINKEY).is_none());
    }

    #[test]
    fn commands_are_sound() {
        let mut seen = std::collections::HashSet::new();
        let mut keys = std::collections::HashSet::new();
        for c in &COMMANDS {
            assert!(seen.insert(c.id), "{} twice", c.id);
            for k in c.keys {
                assert!(keys.insert(parse_chord(k).expect(k)), "{k} twice");
            }
        }
        for g in super::super::config::GESTURES.iter().filter(|g| g.0 != "none") {
            assert!(find(g.0).is_some(), "gesture {}", g.0);
        }
    }

    #[test]
    fn win_r_is_windows_own_until_it_is_given_to_search() {
        let r = parse_chord("Win+R").unwrap();
        let on = |c: &Config, k: &str| bindings(c).iter().find(|b| b.0 == parse_chord(k).unwrap()).map(|b| b.1);
        let mut c = Config::default();
        assert_eq!((on(&c, "Win"), on(&c, "Win+S"), on(&c, "Win+R")), (Some("search"), Some("search"), None));
        // Keys of one's own from when search came with Win+R: they stay as they are written.
        let old = Config::parse("[keys]\nsearch = [\"Win\", \"Win+S\", \"Win+R\", \"Alt+Space\"]\n");
        assert_eq!((on(&old, "Win+R"), on(&old, "Alt+Space")), (Some("search"), Some("search")));
        // Own keys on another command do not bring it back.
        assert_eq!(on(&Config::parse("[keys]\ncalendar = [\"Win+C\"]\n"), "Win+R"), None);
        // Put on search, it is written down and read again. Search as it comes now is not.
        set_keys(&mut c, "search", vec![WINKEY, parse_chord("Win+S").unwrap(), r]);
        let c = Config::parse(&c.to_toml());
        assert_eq!((on(&c, "Win"), on(&c, "Win+R")), (Some("search"), Some("search")));
        let mut c = c;
        set_keys(&mut c, "search", vec![WINKEY, parse_chord("Win+S").unwrap()]);
        assert!(c.keys.is_empty() && on(&c, "Win+R").is_none());
    }

    #[test]
    fn win_with_an_arrow_is_windows_own_beside_explorer() {
        let takes = |c: &Config, shell, k: &str| taken(c, shell).contains(&parse_chord(k).unwrap());
        let mut c = Config::default();
        for k in ["Win+Left", "Win+Right", "Win+Up", "Win+Down"] {
            assert!(!takes(&c, false, k) && takes(&c, true, k), "{k}");
        }
        assert!(takes(&c, false, "Win+Z") && takes(&c, false, "Win+0"));
        c.keys = vec![("play".into(), vec!["Win+Up".into()]), ("snap-left".into(), vec!["Win+H".into()])];
        assert!(takes(&c, false, "Win+Up") && takes(&c, false, "Win+H") && !takes(&c, false, "Win+Left"));
    }

    #[test]
    fn win_and_a_digit_is_that_app_on_the_dock() {
        for n in 1..=10 {
            let k = parse_chord(&format!("Win+{}", n % 10)).unwrap();
            assert!(bindings(&Config::default()).iter().any(|b| b.0 == k && b.1 == format!("app-{n}")), "{n}");
        }
    }

    #[test]
    fn a_shortcut_moves_to_its_new_command() {
        let mut c = Config::default();
        let n = parse_chord("Win+N").unwrap();
        assert_eq!(set_keys(&mut c, "calendar", vec![n]), ["notifications"]);
        assert_eq!(keys_of(&c, find("calendar").unwrap()), [n]);
        assert!(keys_of(&c, find("notifications").unwrap()).is_empty());
        assert!(bindings(&c).contains(&(n, "calendar")));
        // Back as they came: nothing left to write down.
        set_keys(&mut c, "calendar", vec![]);
        set_keys(&mut c, "notifications", vec![n]);
        assert!(c.keys.is_empty());
        // One a later command comes with.
        let p = parse_chord("Win+Shift+C").unwrap();
        assert!(bindings(&c).contains(&(p, "color-picker")));
        c.keys = vec![("quit".into(), vec!["Win+Shift+C".into()])];
        assert!(bindings(&c).contains(&(p, "quit")));
        c.clipboard_history = false;
        assert!(!bindings(&c).iter().any(|b| b.1 == "clipboard"));
    }
}
