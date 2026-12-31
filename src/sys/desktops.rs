//! Virtual desktops: how many there are and which one is shown (read from Explorer's registry key), moving between
//! them (the same Ctrl+Win+Left/Right Windows answers; Hull's keyboard layer lets injected keys through), and taking a
//! window along to another one.
//!
//! The documented interface (`IVirtualDesktopManager`) only says which desktop a window is on; the count and the current one
//! are kept by Explorer under `HKCU\...\Explorer\VirtualDesktops` as GUID lists, which every Windows 10 and 11 build writes.
//! Without Explorer (Shell mode) there are no virtual desktops: the switcher then shows one.

use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetPropW, IsWindowVisible, RemovePropW, SW_HIDE, SW_SHOW, SetPropW, ShowOwnedPopups, ShowWindowAsync};
use windows::core::{BOOL, GUID, PCWSTR, w};

const KEY: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops");

fn binary(name: windows::core::PCWSTR) -> Vec<u8> {
    let mut len: u32 = 0;
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, KEY, name, RRF_RT_REG_BINARY, None, None, Some(&mut len)).is_err() || len == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u8; len as usize];
        if RegGetValueW(HKEY_CURRENT_USER, KEY, name, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)).is_err() {
            return Vec::new();
        }
        buf.truncate(len as usize);
        buf
    }
}

/// Where Windows keeps the desktops, in the user's registry: it says when that changes.
pub const WHERE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

/// (count, current index). At least one desktop.
pub fn read() -> (usize, usize) {
    if let Some(d) = crate::ui::film::desks() {
        return d;
    }
    let ids = binary(w!("VirtualDesktopIDs"));
    let cur = binary(w!("CurrentVirtualDesktop"));
    position(&ids, &cur)
}

/// Where `cur` (16 bytes) is in `ids` (16 bytes each). Pure.
pub fn position(ids: &[u8], cur: &[u8]) -> (usize, usize) {
    let n = (ids.len() / 16).max(1);
    let i = if cur.len() == 16 { ids.chunks(16).position(|c| c == cur).unwrap_or(0) } else { 0 };
    (n, i)
}

/// Moves `delta` desktops to the right (negative: left), on a worker.
pub fn switch(delta: i32) {
    if delta != 0 {
        std::thread::spawn(move || {
            hands_off();
            steps(delta);
        });
    }
}

fn held(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

/// Windows changes desktops with Ctrl and Win and nothing else: a Shift or an Alt of the shortcut is waited for, a second at
/// most. Whether they were let go of.
fn hands_off() -> bool {
    wait_until(1000, || !held(VK_SHIFT) && !held(VK_MENU))
}

/// Ctrl+Win+Arrow, as keys and whether they come up. What the user still holds of the shortcut is left to them: were it let
/// go of here, the next key they press under it would be typed into the app in front. Pure.
fn presses(arrow: VIRTUAL_KEY, ctrl: bool, win: bool) -> Vec<(VIRTUAL_KEY, bool)> {
    let mods: Vec<VIRTUAL_KEY> = [(VK_LCONTROL, ctrl), (VK_LWIN, win)].into_iter().filter(|m| !m.1).map(|m| m.0).collect();
    let down = mods.iter().map(|m| (*m, false));
    down.chain([(arrow, false), (arrow, true)]).chain(mods.iter().rev().map(|m| (*m, true))).collect()
}

/// Each step is Ctrl+Win+Arrow, then a short pause. Waits: not for the UI thread.
fn steps(delta: i32) {
    let arrow = if delta > 0 { VK_RIGHT } else { VK_LEFT };
    let key = |(vk, up): (VIRTUAL_KEY, bool)| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) } | if vk == arrow { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) },
                ..Default::default()
            },
        },
    };
    for _ in 0..delta.unsigned_abs() {
        let seq: Vec<INPUT> = presses(arrow, held(VK_CONTROL), held(VK_LWIN) || held(VK_RWIN)).into_iter().map(key).collect();
        unsafe {
            SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
        }
        std::thread::sleep(std::time::Duration::from_millis(180));
    }
}

/// Asks `f` until it says yes, for at most `ms`.
fn wait_until(ms: u64, f: impl Fn() -> bool) -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    f()
}

/// Written on a window while Hull hides it, so that it is found and shown again if Hull ends meanwhile.
const TAKEN: PCWSTR = w!("HullTakenAlong");

/// One window at a time: two would press their keys into each other's.
static ONE: Mutex<()> = Mutex::new(());
static UNDER_WAY: AtomicIsize = AtomicIsize::new(0);

/// The window being taken to another desktop now. It is hidden, and another has the front.
pub fn under_way() -> Option<HWND> {
    Some(UNDER_WAY.load(Ordering::SeqCst)).filter(|h| *h != 0).map(|h| HWND(h as *mut _))
}

fn hide(hwnd: HWND) {
    unsafe {
        let _ = SetPropW(hwnd, TAKEN, Some(HANDLE(1 as *mut _)));
        let _ = ShowWindowAsync(hwnd, SW_HIDE);
    }
}

fn show(hwnd: HWND) {
    unsafe {
        let _ = ShowWindowAsync(hwnd, SW_SHOW);
        let _ = RemovePropW(hwnd, TAKEN);
    }
}

/// Hides a window's dialogs, or shows those it hid, as Windows does when their window is minimized: some programs take a
/// dialog hidden any other way for closed. They have to go too, or they stay on the desktop they were shown on. Waits for the
/// program to answer.
fn dialogs(hwnd: HWND, on: bool) {
    unsafe {
        let _ = ShowOwnedPopups(hwnd, on);
    }
}

/// Shows the windows a Hull that ended left hidden on their way (the guard, `hull --restore`).
pub fn show_left() {
    unsafe extern "system" fn each(h: HWND, _: LPARAM) -> BOOL {
        if !unsafe { GetPropW(h, TAKEN) }.is_invalid() {
            show(h);
            dialogs(h, true);
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(0));
    }
}

/// Hull ends: a window on its way arrives first, and no other leaves.
pub fn stop() {
    std::mem::forget(ONE.lock());
}

/// Whether a window is shown on every desktop, as Windows' Task View can have it: Windows then names a desktop for it that is
/// none of the list's. COM has to be ready on this thread.
fn on_all(hwnd: HWND) -> bool {
    let id = unsafe { CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_ALL).and_then(|m| m.GetWindowDesktopId(hwnd)) };
    id.is_ok_and(|id| is_none_of(&binary(w!("VirtualDesktopIDs")), &id))
}

/// Whether `id` names a desktop, and none of `ids` (16 bytes each, as Explorer writes them). Pure.
fn is_none_of(ids: &[u8], id: &GUID) -> bool {
    let mut b = [0u8; 16];
    b[..4].copy_from_slice(&id.data1.to_le_bytes());
    b[4..6].copy_from_slice(&id.data2.to_le_bytes());
    b[6..8].copy_from_slice(&id.data3.to_le_bytes());
    b[8..].copy_from_slice(&id.data4);
    b != [0; 16] && !ids.chunks(16).any(|c| c == b)
}

/// Takes a window along to desktop `to` (counted from 0), and goes there with it. Waits: not for the UI thread. COM has to be
/// ready on this thread.
///
/// The documented `IVirtualDesktopManager::MoveWindowToDesktop` only moves the caller's own windows, and the interface
/// that moves any window is undocumented and changes with each Windows release. What holds everywhere: a window belongs
/// to the desktop it is shown on. So it is hidden, the desktop is changed, and it is shown again (tried on Windows 11
/// 26300, over one and two desktops).
pub fn carry(hwnd: HWND, to: usize) -> Result<(), String> {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (n, at) = read();
    if to >= n {
        return Err(format!("There is no desktop {}", to + 1));
    }
    if to == at {
        return Ok(());
    }
    if !hands_off() {
        return Err("Let go of Shift and Alt first".into());
    }
    let arrived = || wait_until(1500, || read().1 == to);
    let there = if on_all(hwnd) {
        steps(to as i32 - at as i32);
        arrived()
    } else {
        UNDER_WAY.store(hwnd.0 as isize, Ordering::SeqCst);
        hide(hwnd);
        let visible = || unsafe { IsWindowVisible(hwnd).as_bool() };
        let hidden = wait_until(500, || !visible());
        let there = hidden && {
            dialogs(hwnd, false);
            steps(to as i32 - at as i32);
            arrived()
        };
        // Whatever happened, it comes back. Behind a hide its app has yet to answer too, which is then undone.
        show(hwnd);
        if hidden {
            wait_until(500, visible);
            dialogs(hwnd, true);
        }
        UNDER_WAY.store(0, Ordering::SeqCst);
        if !hidden {
            return Err("That window does not answer".into());
        }
        there
    };
    if there { Ok(()) } else { Err(format!("Windows did not go to desktop {}", to + 1)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_current() {
        let mut ids = vec![1u8; 16];
        ids.extend([2u8; 16]);
        ids.extend([3u8; 16]);
        assert_eq!(position(&ids, &[3u8; 16]), (3, 2));
        assert_eq!(position(&ids, &[9u8; 16]), (3, 0));
        assert_eq!(position(&[], &[]), (1, 0));
    }

    #[test]
    fn a_desktop_that_is_none_of_the_list() {
        // As Explorer writes {00112233-4455-6677-8899-AABBCCDDEEFF}.
        let ids = [0x33, 0x22, 0x11, 0x00, 0x55, 0x44, 0x77, 0x66, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF];
        assert!(!is_none_of(&ids, &GUID::from_u128(0x00112233_4455_6677_8899_AABBCCDDEEFF)));
        assert!(is_none_of(&ids, &GUID::from_u128(0xC2DDEA68_66F2_4CF9_8264_1BFD00FBBBAC)));
        assert!(!is_none_of(&ids, &GUID::zeroed()), "Windows does not say");
    }

    #[test]
    fn keys_the_user_holds_are_not_let_go_of() {
        let (c, w, r) = (VK_LCONTROL, VK_LWIN, VK_RIGHT);
        assert_eq!(presses(r, false, false), [(c, false), (w, false), (r, false), (r, true), (w, true), (c, true)]);
        assert_eq!(presses(r, true, true), [(r, false), (r, true)]);
        assert_eq!(presses(r, true, false), [(w, false), (r, false), (r, true), (w, true)]);
    }

    /// Hull ended between hiding a window and showing it: whoever tidies up shows it, and no other hidden one.
    #[test]
    fn a_window_left_on_its_way_is_shown_again() {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let window = || unsafe { CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), PCWSTR::null(), WS_POPUP, 0, 0, 0, 0, None, None, None, None) }.unwrap();
        let visible = |h: HWND| {
            let mut m = MSG::default();
            unsafe {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                IsWindowVisible(h).as_bool()
            }
        };
        // It shows such windows whoever hid them, another run of this test too.
        let _turn = crate::util::Turn::wait("desktops");
        let (left, other) = (window(), window());
        show(left);
        assert!(wait_until(1000, || visible(left)));
        hide(left);
        assert!(wait_until(1000, || !visible(left)));
        show_left();
        assert!(wait_until(1000, || visible(left)) && !visible(other));
        assert!(unsafe { GetPropW(left, TAKEN) }.is_invalid());
        unsafe {
            let _ = DestroyWindow(left);
            let _ = DestroyWindow(other);
        }
    }
}
