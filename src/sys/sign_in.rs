//! Starting Hull when the user signs in.
//!
//! A task in Windows' Task Scheduler does it: it starts Hull as soon as the user signs in, where the programs of the `Run`
//! key wait until Explorer gets to them, many seconds later (docs/RESEARCH.md has the measurement). It is the user's own
//! task, made without administrator rights, and it runs without them. Where Windows refuses it, the `Run` entry does it.
//!
//! Only one of the two is ever there. Older Hulls know the `Run` entry alone: it is moved to the task once this Hull has run for
//! a while, so an update that is taken back (`rollback`) finds the entry it had. The task calls Hull by a word those Hulls do
//! not know: put back by hand, an older Hull is not started twice.

use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, LookupAccountSidW, SID_NAME_USE, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW};
use windows::Win32::System::TaskScheduler::{IExecAction, ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN, TaskScheduler};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, HSTRING, Interface, PWSTR, w};

use super::startup;
use crate::util;

/// What the task starts Hull with.
pub const WORD: &str = "sign-in";
/// An update that does not work is taken back well within this time (`rollback`).
const PROVEN: Duration = Duration::from_secs(120);

/// One of the two ways to start: not there, there, or there and switched off (in Task Manager, or in Task Scheduler).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    None,
    On,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    Nothing,
    /// The task takes the place of the `Run` entry.
    Move,
    DropRun,
    DropTask,
}

/// What makes one of the two. Pure.
fn settling(run: Entry, task: Entry) -> Do {
    match (run, task) {
        (Entry::On, Entry::None) => Do::Move,
        (Entry::On, Entry::On) => Do::DropRun,
        // Switched off in Task Manager, which shows the entry alone: off is off.
        (Entry::Off, Entry::On) => Do::DropTask,
        _ => Do::Nothing,
    }
}

/// Whether Hull starts when the user signs in. Asks the Task Scheduler: not on the UI thread.
pub fn enabled() -> bool {
    run_entry().0 == Entry::On || task().0 == Entry::On
}

/// Has Hull, this copy of it, start at sign-in, or not. Not on the UI thread.
pub fn set(on: bool) -> Result<(), String> {
    if !on {
        remove_run();
        return remove_task();
    }
    match register() {
        Ok(()) => remove_run(),
        Err(e) => {
            crate::log!("sign-in: no task ({e}): the Run entry does it");
            // One that is there but does not work, or is switched off, is not left beside the entry.
            remove_task()?;
            write_run()?;
        }
    }
    crate::log!("sign-in: Hull starts at sign-in");
    Ok(())
}

/// Hull runs: an older one's `Run` entry is moved to a task, once this Hull has shown that it works.
pub fn start() {
    // Only the installed Hull: a build being tried out leaves what starts the user's alone.
    if !super::update::installed() || own_run() == Entry::None {
        return;
    }
    crate::ui::spawn("hull-sign-in", || {
        std::thread::sleep(PROVEN);
        settle();
    });
}

fn settle() {
    let what = settling(own_run(), task().0);
    match what {
        Do::Nothing => return,
        Do::Move => match register() {
            Ok(()) => remove_run(),
            Err(e) => return crate::log!("sign-in: still the Run entry ({e})"),
        },
        Do::DropRun => remove_run(),
        Do::DropTask => drop(remove_task()),
    }
    crate::log!("sign-in: {what:?}");
}

/// The task has started this Hull: a `Run` entry that is there too must not start a second one in a moment.
pub fn started_by_task() {
    if own_run() == Entry::On && task().0 == Entry::On {
        remove_run();
    }
}

/// Whether the task is there (the installer then writes no `Run` entry).
pub fn has_task() -> bool {
    task().0 != Entry::None
}

/// Hull is being uninstalled: nothing starts this copy any more. Another copy's stay.
pub fn forget() {
    if own_run() != Entry::None {
        remove_run();
    }
    if task().1.is_some_and(|p| starts(&p, &me())) {
        let _ = remove_task();
    }
}

/// For `hull probe sign-in`.
pub fn said() -> String {
    let (run, task) = (run_entry(), task());
    format!("Run entry: {:?} {}\ntask {}: {:?} {}", run.0, run.1.unwrap_or_default(), task_name().unwrap_or_else(|e| e), task.0, task.1.unwrap_or_default())
}

fn me() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Whether a command starts the program at `exe`. Pure.
fn starts(command: &str, exe: &str) -> bool {
    !exe.is_empty() && startup::split_command(command, |p| p.eq_ignore_ascii_case(exe)).0.eq_ignore_ascii_case(exe)
}

// ------------------------------------------------------------------------------------------------------- the Run entry

/// The entry and the command in it.
fn run_entry() -> (Entry, Option<String>) {
    let mut buf = [0u16; 1024];
    let mut n = size_of_val(&buf) as u32;
    if unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(startup::RUN), w!("Hull"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut n)) }.is_err() {
        return (Entry::None, None);
    }
    let on = startup::approved(HKEY_CURRENT_USER, "Run", "Hull");
    (if on { Entry::On } else { Entry::Off }, Some(util::from_wide(&buf)))
}

/// The entry, when it starts this copy of Hull.
fn own_run() -> Entry {
    match run_entry() {
        (e, Some(c)) if starts(&c, &me()) => e,
        _ => Entry::None,
    }
}

fn write_run() -> Result<(), String> {
    let v = util::wide(&format!("\"{}\"", me()));
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(startup::RUN), w!("Hull"), REG_SZ.0, Some(v.as_ptr() as *const _), (v.len() * 2) as u32).ok().map_err(|e| e.message())?;
    }
    // Switched on here after it was switched off in Task Manager: on.
    forget_approval();
    Ok(())
}

fn remove_run() {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(startup::RUN), w!("Hull"));
    }
    forget_approval();
}

fn forget_approval() {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(format!(r"{}\Run", startup::APPROVED)), w!("Hull"));
    }
}

// ------------------------------------------------------------------------------------------------------------ the task

/// This user, as (their SID, "PC\name").
fn user() -> Result<(String, String), String> {
    let said = |e: windows::core::Error| e.message();
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).map_err(said)?;
        // Room for the longest SID there is, aligned for the pointer before it.
        let mut buf = [0u64; 32];
        let mut n = 0;
        let got = GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr() as *mut _), size_of_val(&buf) as u32, &mut n);
        let _ = CloseHandle(token);
        got.map_err(said)?;
        let sid = (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid;
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut text).map_err(said)?;
        let id = util::pwstr_to_string(text);
        let _ = LocalFree(Some(HLOCAL(text.0 as *mut _)));
        let (mut name, mut domain) = ([0u16; 257], [0u16; 257]);
        let (mut a, mut b, mut kind) = (name.len() as u32, domain.len() as u32, SID_NAME_USE::default());
        LookupAccountSidW(None, sid, Some(PWSTR(name.as_mut_ptr())), &mut a, Some(PWSTR(domain.as_mut_ptr())), &mut b, &mut kind).map_err(said)?;
        Ok((id, format!("{}\\{}", util::from_wide(&domain), util::from_wide(&name))))
    }
}

/// Tasks are the PC's, not a user's: each user's has a name of its own.
fn task_name() -> Result<String, String> {
    user().map(|(sid, _)| format!("Hull_{sid}"))
}

/// Text inside XML. Pure.
fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The task. What is said here differs from how a task comes: it would not start on battery and stop when the charger is
/// taken out, end after three days, and run Hull and all that is started from it below normal priority (7), with the disk
/// and memory of work in the background. No delay: Hull itself waits for Explorer (`mode::explorer_came`). Ended from Task
/// Scheduler, Hull is asked to close, so that it gives Windows' taskbar back: its guard is in the same job. Pure.
fn task_xml(sid: &str, account: &str, exe: &str) -> String {
    let (sid, account, exe) = (escaped(sid), escaped(account), escaped(exe));
    format!(
        r#"<Task version="1.3" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>Hull</Author>
    <Description>Starts Hull when you sign in. To switch it off: Hull's Settings, System, Start when I sign in.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{account}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>false</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>{WORD}</Arguments>
    </Exec>
  </Actions>
</Task>"#
    )
}

/// The folder every program's tasks are in.
fn folder() -> windows::core::Result<ITaskFolder> {
    let none = VARIANT::default();
    unsafe {
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        s.Connect(&none, &none, &none, &none)?;
        s.GetFolder(&BSTR::from("\\"))
    }
}

/// The task of this name and the program it starts.
fn task_named(name: &str) -> windows::core::Result<(Entry, String)> {
    util::with_mta(|| unsafe {
        let t = folder()?.GetTask(&BSTR::from(name))?;
        let mut program = BSTR::new();
        t.Definition()?.Actions()?.get_Item(1)?.cast::<IExecAction>()?.Path(&mut program)?;
        Ok((if t.Enabled()?.as_bool() { Entry::On } else { Entry::Off }, util::from_wide(&program)))
    })
}

fn register_named(name: &str, xml: &str) -> windows::core::Result<()> {
    let none = VARIANT::default();
    util::with_mta(|| unsafe { folder()?.RegisterTask(&BSTR::from(name), &BSTR::from(xml), TASK_CREATE_OR_UPDATE.0, &none, &none, TASK_LOGON_INTERACTIVE_TOKEN, &none).map(|_| ()) })
}

fn delete_named(name: &str) -> windows::core::Result<()> {
    util::with_mta(|| unsafe { folder()?.DeleteTask(&BSTR::from(name), 0) })
}

/// This user's task, and the program it starts.
fn task() -> (Entry, Option<String>) {
    match task_name().map(|n| task_named(&n)) {
        Ok(Ok((e, program))) => (e, Some(program)),
        _ => (Entry::None, None),
    }
}

fn register() -> Result<(), String> {
    let ((sid, account), exe) = (user()?, me());
    register_named(&task_name()?, &task_xml(&sid, &account, &exe)).map_err(|e| e.message())?;
    // Read back: what is there now has to be what starts Hull.
    match task() {
        (Entry::On, Some(p)) if p.eq_ignore_ascii_case(&exe) => Ok(()),
        t => {
            let _ = remove_task();
            Err(format!("it was made, but is {t:?}"))
        }
    }
}

fn remove_task() -> Result<(), String> {
    let name = task_name()?;
    match delete_named(&name) {
        Err(e) if task_named(&name).is_ok() => Err(format!("Windows kept the task that starts Hull: {}", e.message())),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_way_to_start_at_most() {
        use Entry::*;
        assert_eq!(settling(On, None), Do::Move);
        assert_eq!(settling(On, On), Do::DropRun);
        assert_eq!(settling(Off, None), Do::Nothing, "switched off in Task Manager: stays off");
        assert_eq!(settling(Off, On), Do::DropTask);
        for task in [None, On, Off] {
            assert_eq!(settling(None, task), Do::Nothing);
        }
        assert_eq!(settling(On, Off), Do::Nothing, "the entry alone starts it");
    }

    #[test]
    fn whose_entry_it_is() {
        let exe = r"C:\Users\A B\AppData\Local\Programs\Hull\hull.exe";
        assert!(starts(&format!("\"{}\"", exe.to_uppercase()), exe));
        assert!(starts(&format!("\"{exe}\" --all"), exe));
        assert!(starts(exe, exe), "without quotes");
        assert!(!starts("\"C:\\src\\hull\\target\\release\\hull.exe\"", exe));
        assert!(!starts("", exe) && !starts("", ""));
    }

    #[test]
    fn the_task_says_what_differs_from_the_usual() {
        let x = task_xml("S-1-5-21-1", r"PC\Tom & <Co>", r"C:\a&b\hull.exe");
        for has in [
            r"<UserId>PC\Tom &amp; &lt;Co&gt;</UserId>",
            "<UserId>S-1-5-21-1</UserId>",
            r"<Command>C:\a&amp;b\hull.exe</Command>",
            "<Arguments>sign-in</Arguments>",
            "<RunLevel>LeastPrivilege</RunLevel>",
            "<DisallowStartIfOnBatteries>false<",
            "<StopIfGoingOnBatteries>false<",
            "<ExecutionTimeLimit>PT0S<",
            "<Priority>4<",
        ] {
            assert!(x.contains(has), "{has}");
        }
        assert!(!x.contains("<Delay>"));
    }

    /// Makes a real task, for a moment: under a name of its own, switched off, and gone again when the test ends. By hand:
    /// `cargo test a_task_can_be_made -- --ignored --nocapture`.
    #[test]
    #[ignore = "makes a task in Windows' Task Scheduler for a moment"]
    fn a_task_can_be_made_without_administrator_rights() {
        let name = format!("Hull-dev-test-{}-{:x}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos());
        let (sid, account) = user().unwrap();
        let exe = r"C:\Windows\System32\whoami.exe";
        let xml = task_xml(&sid, &account, exe).replace("<Enabled>true<", "<Enabled>false<");
        assert!(task_named(&name).is_err());
        let made = register_named(&name, &xml);
        let there = task_named(&name);
        let again = register_named(&name, &xml);
        let kept = util::with_mta(|| unsafe { folder()?.GetTask(&BSTR::from(name.as_str()))?.Xml() });
        let gone = delete_named(&name);
        let after = task_named(&name);
        println!("{name}, as administrator: {}", super::super::tasks::elevated(std::process::id()));
        println!("made {made:?}, there {there:?}, made again {again:?}, deleted {gone:?}, afterwards {after:?}\n{}", kept.map(|x| util::from_wide(&x)).unwrap_or_default());
        assert!(made.is_ok() && again.is_ok() && gone.is_ok() && after.is_err());
        assert_eq!(there.unwrap(), (Entry::Off, exe.to_string()));
    }
}
