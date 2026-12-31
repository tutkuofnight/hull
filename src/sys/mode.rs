//! Which mode Hull runs in, and the calls only a real shell makes.
//!
//! Beside: Explorer owns the shell window. Shell: nobody does (Hull was started by Winlogon, or Explorer was closed).
//! At sign-in Explorer may not be there yet: `explorer_came` waits for it.
//! Everything here that CHANGES the system runs only in Shell mode, and checks the mode again right before it acts.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    ARW_HIDE, GetShellWindow, IsWindowVisible, MINIMIZEDMETRICS, SPI_GETMINIMIZEDMETRICS, SPI_SETMINIMIZEDMETRICS, SPI_SETWORKAREA,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::w;

use crate::util;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Explorer is the shell; Hull runs beside it and changes as little as it can.
    Beside,
    /// No other shell: Hull is the shell.
    Shell,
}

/// Who owns the shell window now (read-only).
pub fn detect() -> Mode {
    let hwnd = unsafe { GetShellWindow() };
    if hwnd.is_invalid() {
        return Mode::Shell;
    }
    let pid = util::window_pid(hwnd);
    if pid == std::process::id() {
        return Mode::Shell;
    }
    Mode::Beside
}

// ------------------------------------------------------------------------------------------------ before Explorer is there

/// What there is of Explorer yet.
#[derive(Clone, Copy, Default)]
struct Seen {
    /// Somebody owns the shell window: the desktop is there.
    desktop: bool,
    /// Explorer's taskbar shows.
    taskbar: bool,
}

/// Explorer's taskbar comes with its desktop. One that does not (another program hides it) is not waited for longer.
const TASKBAR: Duration = Duration::from_secs(10);
/// After an update of Windows, signing in can take minutes before Explorer is started.
const EXPLORER: Duration = Duration::from_secs(10 * 60);
/// Hull started by hand while Explorer starts again.
const AGAIN: Duration = Duration::from_secs(5);

/// Whether the wait is over: Explorer is there (true), or does not come (false). `since`: how long its desktop has been
/// there. Pure.
fn came(seen: Seen, since: Duration, waited: Duration) -> Option<bool> {
    if seen.desktop && (seen.taskbar || since >= TASKBAR) {
        return Some(true);
    }
    (!seen.desktop && waited >= EXPLORER).then_some(false)
}

/// How long until the next look. Windows says nothing when the shell window gets its owner, so it is looked at: a look costs
/// next to nothing, and it is over in a second or two. Seldom once it is not. Pure.
fn pace(waited: Duration) -> Duration {
    Duration::from_millis(if waited < Duration::from_secs(30) { 20 } else { 500 })
}

/// Hull was started as the user signed in, perhaps before Explorer has made its desktop. Without this wait it would find no
/// shell and take itself for it. Waits for the taskbar too: a tray window of Hull's, or a strip asked for, before Explorer
/// has its own would be in its way. False: this Hull has nothing to do here.
pub fn explorer_came() -> bool {
    // Windows starts Hull itself as the shell: a second one is not wanted.
    if starts_hull(&configured()) {
        return false;
    }
    let start = Instant::now();
    let mut desktop_at = None;
    loop {
        let desktop = !unsafe { GetShellWindow() }.is_invalid();
        desktop_at = if desktop { desktop_at.or_else(|| Some(Instant::now())) } else { None };
        let taskbar = desktop && super::tray::explorer_tray(None).is_some_and(|h| unsafe { IsWindowVisible(h) }.as_bool());
        let waited = start.elapsed();
        if let Some(there) = came(Seen { desktop, taskbar }, desktop_at.map_or(Duration::ZERO, |t| t.elapsed()), waited) {
            crate::log!("sign-in: Explorer {} after {} ms", if there { "is there" } else { "did not come" }, waited.as_millis());
            return there;
        }
        std::thread::sleep(pace(waited));
    }
}

/// Any other start: when Explorer is the shell of this PC and runs, but has no desktop at the moment, it is about to have
/// one. Hull as the shell (Winlogon starts it, or Explorer was ended) does not wait.
pub fn let_explorer_come() {
    let none = || unsafe { GetShellWindow() }.is_invalid();
    if !none() || !is_explorer(&configured()) || !explorer_runs() {
        return;
    }
    let start = Instant::now();
    while none() && start.elapsed() < AGAIN {
        std::thread::sleep(pace(Duration::ZERO));
    }
}

/// The program Winlogon starts as the shell: the user's own choice, else the PC's.
fn configured() -> String {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let winlogon = w!(r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon");
    let policy = w!(r"Software\Microsoft\Windows\CurrentVersion\Policies\System");
    for (root, key) in [(HKEY_CURRENT_USER, policy), (HKEY_CURRENT_USER, winlogon), (HKEY_LOCAL_MACHINE, winlogon)] {
        let mut buf = [0u16; 1024];
        let mut n = std::mem::size_of_val(&buf) as u32;
        if unsafe { RegGetValueW(root, key, w!("Shell"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut n)) }.is_ok() {
            let s = util::from_wide(&buf);
            if !s.trim().is_empty() {
                return s;
            }
        }
    }
    "explorer.exe".into()
}

/// The file a shell setting names: "C:\Windows\explorer.exe," is explorer.exe. Pure, but for looking whether a file is there.
fn shell_file(setting: &str) -> String {
    let (program, _) = super::startup::split_command(setting, |p| std::path::Path::new(p).is_file());
    util::file_name(program.trim_end_matches(',')).to_lowercase()
}

fn is_explorer(setting: &str) -> bool {
    shell_file(setting) == "explorer.exe"
}

fn starts_hull(setting: &str) -> bool {
    shell_file(setting) == "hull.exe"
}

/// Whether an explorer.exe runs for this user session.
fn explorer_runs() -> bool {
    use windows::Win32::System::ProcessStatus::EnumProcesses;
    use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    let session = |pid: u32| {
        let mut s = 0;
        unsafe { ProcessIdToSessionId(pid, &mut s) }.is_ok().then_some(s)
    };
    let mine = session(std::process::id());
    let mut ids = [0u32; 4096];
    let mut n = 0;
    unsafe { EnumProcesses(ids.as_mut_ptr(), std::mem::size_of_val(&ids) as u32, &mut n) }.is_ok()
        && ids.iter().take(n as usize / 4).any(|p| session(*p) == mine && util::process_path(*p).is_some_and(|x| util::file_name(&x).eq_ignore_ascii_case("explorer.exe")))
}

/// The program that owns the shell window, for the probe.
pub fn shell_owner() -> String {
    let hwnd = unsafe { GetShellWindow() };
    if hwnd.is_invalid() {
        return "(nobody)".into();
    }
    let pid = util::window_pid(hwnd);
    let path = util::process_path(pid).unwrap_or_else(|| format!("pid {pid}"));
    format!("{} [{}]", util::file_name(&path), util::class_name(hwnd))
}

/// Undocumented but stable user32 exports every shell replacement uses (ManagedShell, Cairo, bbLean, ReactOS). They are
/// not in the SDK's import library, so they are looked up at run time.
fn user32_fn(name: &[u8]) -> Option<unsafe extern "system" fn(HWND) -> i32> {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    unsafe {
        let m = GetModuleHandleW(w!("user32.dll")).ok()?;
        let f = GetProcAddress(m, windows::core::PCSTR(name.as_ptr()))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(HWND) -> i32>(f))
    }
}

/// Makes `desktop` the shell window and `taskman` the task manager window (Shell mode only).
pub fn become_shell(desktop: HWND, taskman: HWND) -> bool {
    if detect() != Mode::Shell {
        return false;
    }
    let a = user32_fn(b"SetShellWindow\0").map(|f| unsafe { f(desktop) }).unwrap_or(0);
    let b = user32_fn(b"SetTaskmanWindow\0").map(|f| unsafe { f(taskman) }).unwrap_or(0);
    crate::log!("shell: SetShellWindow={a} SetTaskmanWindow={b}");
    signal_shell_ready();
    a != 0
}

/// Tells programs that wait for the shell (some installers, Windows' own components) that it is ready.
/// The event exists only in a session where Winlogon started a shell; beside Explorer it was signalled long ago.
pub fn signal_shell_ready() {
    unsafe {
        if let Ok(h) = OpenEventW(EVENT_MODIFY_STATE, false, w!("ShellDesktopSwitchEvent")) {
            let _ = SetEvent(h);
            let _ = CloseHandle(h);
            crate::log!("shell: ShellDesktopSwitchEvent signalled");
        }
    }
}

/// Without a shell Windows draws minimized windows as small title bars at the bottom left. A shell hides them off-screen
/// (`ARW_HIDE`), as Explorer does. Not written to the profile and not broadcast. Shell mode only.
pub fn hide_minimized_bars() {
    if detect() != Mode::Shell {
        return;
    }
    unsafe {
        let mut m = MINIMIZEDMETRICS { cbSize: std::mem::size_of::<MINIMIZEDMETRICS>() as u32, ..Default::default() };
        let size = m.cbSize;
        if SystemParametersInfoW(SPI_GETMINIMIZEDMETRICS, size, Some(&mut m as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok() {
            m.iArrange.0 |= ARW_HIDE;
            let _ = SystemParametersInfoW(SPI_SETMINIMIZEDMETRICS, size, Some(&mut m as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        }
    }
}

/// Sets the primary monitor's work area (the part maximized windows fill). Shell mode only: beside Explorer the work area is
/// Explorer's to manage, and Hull asks for its strip through `SHAppBarMessage` instead.
pub fn set_work_area(rc: RECT) -> bool {
    if detect() != Mode::Shell {
        return false;
    }
    let mut rc = rc;
    unsafe { SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut rc as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hull_waits_for_explorer_and_not_for_ever() {
        let (none, desktop, all) = (Seen::default(), Seen { desktop: true, taskbar: false }, Seen { desktop: true, taskbar: true });
        let s = Duration::from_secs;
        assert_eq!(came(none, s(0), s(0)), None, "not the shell because nobody is yet");
        assert_eq!(came(none, s(0), s(60)), None);
        assert_eq!(came(none, s(0), EXPLORER), Some(false), "and not the shell after it either");
        assert_eq!(came(desktop, s(1), s(3)), None, "its taskbar is about to come");
        assert_eq!(came(desktop, TASKBAR, s(12)), Some(true));
        assert_eq!(came(desktop, s(1), EXPLORER), None, "it came late");
        assert_eq!(came(all, s(0), s(1)), Some(true));
        assert!(pace(s(1)) < pace(s(60)));
    }

    #[test]
    fn whose_shell_it_is() {
        for s in ["explorer.exe", "Explorer.exe", r"C:\Windows\explorer.exe", "explorer.exe,", "\"C:\\Windows\\explorer.exe\" /x"] {
            assert!(is_explorer(s) && !starts_hull(s), "{s}");
        }
        assert!(starts_hull(r#""C:\Users\A B\Programs\Hull\hull.exe" --all"#));
        assert!(!is_explorer("cmd.exe /c start explorer.exe"));
    }
}
