//! Hull: our own Windows shell. See docs/RESEARCH.md for what each part does and how.
//!
//! hull                     take over what the settings say (everything, until switched off there)
//! hull <command>           the command line (`cli`): `hull help` lists it
//! hull --hide-taskbar ...  take over only the parts named:
//!   --hide-taskbar         hide Explorer's taskbar while Hull runs (shown again on exit)
//!   --tray-host            receive tray icons (everything is relayed to Explorer's tray too)
//!   --alt-tab --win-keys   take Alt+Tab, the Windows key and its shortcuts
//!   --keys-dry-run         decide and log key chords, but take nothing
//!   --osd --banners        show Hull's volume and brightness pop-ups; notification banners
//!   --all                  all of the above
//!   --edge-snap            snap windows dropped at a screen edge (always on in Shell mode)
//!   --for <seconds>        quit by itself after this long (for tests)
//! hull probe <part>        try one system part and print what it found (read-only, except `tray`)
//! hull startup --list      what Hull would start at sign-in in Shell mode
//! hull sign-in             what the task that starts Hull at sign-in runs: waits for Explorer, then takes over
//!   off | by-task          for the installer: nothing starts this Hull any more; whether there is a task (exit code 0)
//! hull --restore           show Explorer's taskbar again (after Hull was killed while it was hidden)

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod aside;
mod cli;
mod ipc;
mod probe;
mod selftest;
mod sys;
mod ui;
mod util;

/// In dev builds, prints the first access violation with a backtrace before Windows ends the process.
#[cfg(debug_assertions)]
fn install_crash_report() {
    use windows::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
    use windows::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, EXCEPTION_POINTERS};
    unsafe extern "system" fn handler(info: *mut EXCEPTION_POINTERS) -> i32 {
        static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let rec = unsafe { &*(*info).ExceptionRecord };
        if rec.ExceptionCode == EXCEPTION_ACCESS_VIOLATION && !ONCE.swap(true, std::sync::atomic::Ordering::SeqCst) {
            eprintln!("CRASH: access violation at {:?}\n{}", rec.ExceptionAddress, std::backtrace::Backtrace::force_capture());
        }
        0 // EXCEPTION_CONTINUE_SEARCH
    }
    unsafe {
        AddVectoredExceptionHandler(1, Some(handler));
    }
}

fn main() {
    util::uptime();
    #[cfg(debug_assertions)]
    install_crash_report();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("probe") => {
            let part = args.get(1).map(String::as_str).unwrap_or("all");
            probe::run(part, &args[2.min(args.len())..]);
        }
        Some("selftest") => {
            let part = args.get(1).map(String::as_str).unwrap_or("");
            selftest::run(part, &args[2.min(args.len())..]);
        }
        Some("startup") => {
            if args.iter().any(|a| a == "--run") {
                match sys::startup::run() {
                    Ok(n) => println!("started {n} programs"),
                    Err(e) => println!("not run: {e}"),
                }
            } else {
                probe::run("startup", &[]);
            }
        }
        // Started by Settings' "Restart Hull": wait for the old Hull to finish first.
        Some(first) if args.iter().any(|a| a == "--wait-pid") => {
            if let Some(pid) = args.iter().position(|a| a == "--wait-pid").and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<u32>().ok()) {
                util::wait_for_exit(pid, 10_000);
            }
            let mut opts = ui::Options::from_args(&[]);
            opts.open_settings = first == "settings";
            sys::guard::spawn(&[]);
            ui::run(opts);
            util::end_process(0);
        }
        Some(sys::sign_in::WORD) => match args.get(1).map(String::as_str) {
            Some("off") => sys::sign_in::forget(),
            Some("by-task") => std::process::exit(!sys::sign_in::has_task() as i32),
            _ => sign_in(),
        },
        Some("--guard-for") => sys::guard::detach(&args[1..]),
        Some("--guard") => sys::guard::run(&args[1..]),
        Some("--mind-update") => sys::rollback::mind(&args[1..]),
        Some("--restore") => {
            sys::appbar::show_explorer_taskbar();
            sys::shell_hide::restore_settings();
            sys::desktops::show_left();
            println!("Explorer's taskbar and snap settings shown again");
        }
        Some(first) if cli::takes(first) => std::process::exit(cli::main(&args)),
        // Started again while it runs (from the Start menu, say): its settings, not a second Hull.
        None if cli::hull_window().is_some() => {
            cli::main(&["settings".into()]);
        }
        _ => {
            // For a test: it leaves the user's settings and what Hull keeps alone.
            if args.iter().any(|a| a == "--for") {
                aside::use_a_copy();
            }
            let opts = ui::Options::from_args(&args);
            if opts.quit_after.is_none() && !args.iter().any(|a| a == "--shots") {
                sys::mode::let_explorer_come();
            }
            // Anything Hull hides comes back even if Hull dies: a guard process waits to put it back.
            if opts.quit_after.is_none() && !args.iter().any(|a| a == "--shots") {
                sys::guard::spawn(&args);
            }
            ui::run(opts);
            aside::tidy();
            util::end_process(0);
        }
    }
}

/// Started by the task, as the user signs in. Never the shell, and never a second Hull.
fn sign_in() {
    if cli::hull_window().is_some() {
        return;
    }
    // A task starts in Windows' own folder; what is started from Hull should not.
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let _ = std::env::set_current_dir(home);
    }
    sys::sign_in::started_by_task();
    // It may have been started by hand meanwhile.
    if !sys::mode::explorer_came() || cli::hull_window().is_some() {
        return;
    }
    sys::guard::spawn(&[]);
    ui::run(ui::Options::from_args(&[]));
    util::end_process(0);
}
