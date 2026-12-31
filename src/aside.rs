//! The user's own Hull and its files, while a self-test runs.
//!
//! - **Files**: a self-test (and `--for`, which is for tests too) works in a folder of its own, with a copy of the settings,
//!   so nothing it changes reaches `hull.toml` or what Hull keeps. The folder goes when the test ends.
//! - **The Hull that runs**: a part that takes the keys, the tray or the taskbar cannot share them, so the Hull that runs is
//!   asked to stop first. A process beside the test waits for it to end, however it ends, gives Windows back what a test that
//!   was cut off had taken, and starts that Hull again: Windows' taskbar and search are hidden again as before.
//!
//! Both that process and Hull are started by Explorer. Started by the test they would belong to the terminal or the agent it
//! was run from, and some of those end everything they started when they close, which took the user's Hull with it.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateMutexW, INFINITE, ReleaseMutex, WaitForSingleObject};
use windows::core::w;

use crate::{cli, sys, util};

/// The parts that take what only one Hull can have. The others leave the one that runs alone.
const TAKES: [&str; 6] = ["tray", "keys", "takeover", "panels", "banner", "notes"];

/// The self-test's folder, once it has one.
static FOLDER: OnceLock<PathBuf> = OnceLock::new();

fn base(variable: &str) -> PathBuf {
    std::env::var_os(variable).map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Hull")
}

/// A test's own folder: a self-test's, or one of the unit tests', which have nothing to look for in the user's.
fn of_a_test() -> Option<PathBuf> {
    if cfg!(test) { Some(std::env::temp_dir().join(format!("hull-unit-tests-{}", std::process::id()))) } else { FOLDER.get().cloned() }
}

/// Where `hull.toml` is: `%APPDATA%\Hull`.
pub fn settings_folder() -> PathBuf {
    of_a_test().unwrap_or_else(|| base("APPDATA"))
}

/// Where Hull keeps everything else: `%LOCALAPPDATA%\Hull`.
pub fn data_folder() -> PathBuf {
    of_a_test().unwrap_or_else(|| base("LOCALAPPDATA"))
}

/// From here on this process works on a copy of the settings, and keeps what it keeps beside it.
pub fn use_a_copy() {
    let real = settings_folder().join("hull.toml");
    let folder = std::env::temp_dir().join(format!("hull-selftest-{}", std::process::id()));
    let made = std::fs::create_dir_all(&folder);
    if real.exists() {
        // Without its settings a test would check something else than it says.
        if let Err(e) = made.and_then(|_| std::fs::copy(&real, folder.join("hull.toml"))) {
            println!("not run: the settings could not be copied ({e})");
            std::process::exit(1);
        }
    }
    let _ = FOLDER.set(folder);
}

/// Takes the test's folder away again.
pub fn tidy() {
    if let Some(folder) = FOLDER.get() {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// Held from before a Hull is stopped until it runs again, so that the next test does not begin in between.
fn turn(ms: u32) -> Option<HANDLE> {
    unsafe {
        let m = CreateMutexW(None, false, w!("Local\\HullSetAside")).ok()?;
        let got = WaitForSingleObject(m, ms);
        if got == WAIT_OBJECT_0 || got == WAIT_ABANDONED {
            return Some(m);
        }
        let _ = CloseHandle(m);
        None
    }
}

fn done(m: HANDLE) {
    unsafe {
        let _ = ReleaseMutex(m);
        let _ = CloseHandle(m);
    }
}

/// Makes room for a part of the self-test: stops the Hull that runs where the part needs what it has, once the process that
/// starts it again is there. Without that process nothing is stopped and the test does not run.
pub fn make_room(part: &str) {
    // The Hull a test before this one stopped may still be on its way back.
    match turn(60_000) {
        Some(m) => done(m),
        None => refuse("another self-test is running"),
    }
    let Some(hull) = cli::hull_window().filter(|_| TAKES.contains(&part)) else { return };
    let Some(exe) = util::process_path(util::window_pid(hull)) else { refuse("the Hull that runs could not be read") };
    if sys::mode::detect() == sys::mode::Mode::Shell {
        refuse("Hull is this PC's shell, so it cannot be stopped for a test");
    }
    let me = std::env::current_exe().unwrap_or_default();
    let args = format!("selftest give-back {} \"{exe}\"", std::process::id());
    if let Err(e) = start_apart(&me.to_string_lossy(), &args) {
        refuse(&format!("nobody would start Hull again ({e})"));
    }
    // It has the turn once it is there.
    let there = (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(100));
        match turn(0) {
            Some(m) => {
                done(m);
                false
            }
            None => true,
        }
    });
    if !there {
        refuse("nobody would start Hull again");
    }
    println!("Your Hull ({exe}) stops for this test, and starts again after it.");
    if let Err(e) = cli::stop_running() {
        refuse(&e);
    }
}

fn refuse(why: &str) -> ! {
    println!("not run: {why}");
    tidy();
    std::process::exit(1)
}

/// `hull selftest give-back <the test's process> <the Hull that ran>`: waits for the test to end, then puts everything back.
pub fn give_back(args: &[String]) {
    let (Some(pid), Some(exe)) = (args.first().and_then(|a| a.parse::<u32>().ok()), args.get(1)) else { return };
    let Some(m) = turn(10_000) else { return };
    util::wait_for_exit(pid, INFINITE);
    // The test was cut off: its folder is still there, and Windows may lack what it had taken.
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("hull-selftest-{pid}")));
    if cli::hull_window().is_none() {
        sys::guard::give_back();
        // The user may have started it meanwhile.
        for _ in 0..3 {
            if cli::hull_window().is_some() || start_apart(exe, "").is_ok() && came(15) {
                break;
            }
        }
    }
    done(m);
}

/// Waits for a Hull to be there, some seconds at most.
fn came(seconds: u32) -> bool {
    (0..seconds * 10).any(|_| {
        std::thread::sleep(Duration::from_millis(100));
        cli::hull_window().is_some()
    })
}

/// Starts a program as if it had been double-clicked on the desktop: Explorer starts it, so it does not end with this process
/// or the terminal it runs in, and gets none of their environment. An error where there is no Explorer.
pub fn start_apart(program: &str, args: &str) -> Result<(), String> {
    util::with_mta(|| unsafe { ask_explorer(program, args) }).map_err(|e| e.to_string())
}

unsafe fn ask_explorer(program: &str, args: &str) -> windows::core::Result<()> {
    use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance, IDispatch, IServiceProvider};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::{
        IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows, SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
    };
    use windows::core::{BSTR, Interface};
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let mut h = 0;
        let desktop = windows.FindWindowSW(&VARIANT::from(0i32), &VARIANT::default(), SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        let background: IDispatch = browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
        let shell: IShellDispatch2 = background.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
        let folder = std::path::Path::new(program).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        shell.ShellExecute(&BSTR::from(program), &VARIANT::from(args), &VARIANT::from(folder.as_str()), &VARIANT::default(), &VARIANT::from(1i32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_have_folders_of_their_own() {
        for folder in [settings_folder(), data_folder()] {
            assert!(folder.starts_with(std::env::temp_dir()), "{folder:?}");
        }
        assert!(crate::ui::config::path().starts_with(settings_folder()));
        assert!(crate::sys::plans::path().starts_with(data_folder()));
    }
}
