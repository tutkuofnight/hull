//! An appbar message on its way through Hull's tray window to Explorer's.
//!
//! `SHAppBarMessage` finds the first `Shell_TrayWnd` and sends it a `WM_COPYDATA` block (`dwData` 0). The questions that are
//! answered with a rectangle (`ABM_QUERYPOS`, `ABM_SETPOS`, `ABM_GETTASKBARPOS`) keep it in shared memory made for the process
//! of that window, and the block only names the memory and the process. With Hull's window in front, that process is Hull.
//! Sent on as it came, Explorer could not open the memory, did nothing, and still answered "done": it never learned where a
//! dock or bar was, and worked out the area for windows from old places or none (issue 13). So the memory is made again for
//! Explorer, and its answer is copied back.

use windows::Win32::Foundation::HANDLE;
use windows::Win32::UI::Shell::{SHAllocShared, SHFreeShared, SHLockShared, SHUnlockShared};

/// The block: the message's data (`DATA` bytes), the message, padding, then the shared memory and its process.
const BLOCK: usize = 0x40;
const DATA: usize = 0x28;
const SHARED: usize = 0x30;
const PROCESS: usize = 0x38;

/// The shared memory an appbar block names, and the process it was made for. `None`: it names none, or is no such block. Pure.
fn shared_of(b: &[u8]) -> Option<(u64, u32)> {
    if b.len() != BLOCK || u32::from_le_bytes(b[..4].try_into().ok()?) as usize != DATA {
        return None;
    }
    let shared = u64::from_le_bytes(b[SHARED..SHARED + 8].try_into().ok()?);
    (shared != 0).then_some((shared, u32::from_le_bytes(b[PROCESS..PROCESS + 4].try_into().ok()?)))
}

/// The same block, naming other shared memory. Pure.
fn renamed(b: &[u8], shared: u64, process: u32) -> Vec<u8> {
    let mut v = b.to_vec();
    v[SHARED..SHARED + 8].copy_from_slice(&shared.to_le_bytes());
    v[PROCESS..PROCESS + 4].copy_from_slice(&process.to_le_bytes());
    v
}

fn read(shared: u64, process: u32) -> Option<[u8; DATA]> {
    unsafe {
        let p = SHLockShared(HANDLE(shared as usize as *mut _), process);
        if p.is_null() {
            return None;
        }
        let data = *(p as *const [u8; DATA]);
        let _ = SHUnlockShared(p);
        Some(data)
    }
}

fn write(shared: u64, process: u32, data: &[u8; DATA]) {
    unsafe {
        let p = SHLockShared(HANDLE(shared as usize as *mut _), process);
        if !p.is_null() {
            *(p as *mut [u8; DATA]) = *data;
            let _ = SHUnlockShared(p);
        }
    }
}

/// Hands an appbar block to `send` as one the process `explorer` can read, and puts its answer where the sender looks for it.
/// A block without shared memory, or with memory nobody can open, goes on as it came.
pub fn pass_on(block: &[u8], explorer: u32, send: impl FnOnce(&[u8]) -> isize) -> isize {
    let Some((shared, process)) = shared_of(block).filter(|s| s.1 != explorer) else { return send(block) };
    let Some(data) = read(shared, process) else { return send(block) };
    let copy = unsafe { SHAllocShared(Some(data.as_ptr() as *const _), DATA as u32, explorer) };
    if copy.is_invalid() {
        return send(block);
    }
    let named = copy.0 as usize as u64;
    let answer = send(&renamed(block, named, explorer));
    // No answer (Explorer hangs): what is in there is only the question.
    if answer != 0
        && let Some(data) = read(named, explorer)
    {
        write(shared, process, &data);
    }
    unsafe {
        let _ = SHFreeShared(copy, explorer);
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::appbar::{self, Edge, left_over, strip};
    use std::process::{Child, Command, Stdio};
    use std::sync::OnceLock;
    use windows::Win32::Foundation::RECT;

    const NEW: u32 = 0;
    const REMOVE: u32 = 1;
    const QUERYPOS: u32 = 2;
    const SETPOS: u32 = 3;

    /// Another process, for the shared memory to be made for. It ends when the tests do (its input closes).
    fn other_process() -> u32 {
        static P: OnceLock<Child> = OnceLock::new();
        P.get_or_init(|| Command::new("cmd").args(["/c", "pause"]).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap()).id()
    }

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    fn words(rc: &RECT) -> [u8; 16] {
        let mut b = [0; 16];
        for (i, v) in [rc.left, rc.top, rc.right, rc.bottom].into_iter().enumerate() {
            b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        b
    }

    fn rect(b: &[u8]) -> RECT {
        let n = |i: usize| i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
        r(n(0), n(1), n(2), n(3))
    }

    fn u(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }

    /// The block shell32 sends to a tray window of `process`.
    fn block(message: u32, hwnd: u32, edge: u32, rc: &RECT, process: u32) -> Vec<u8> {
        let mut b = vec![0u8; BLOCK];
        b[..4].copy_from_slice(&(DATA as u32).to_le_bytes());
        b[4..8].copy_from_slice(&hwnd.to_le_bytes());
        b[0xC..0x10].copy_from_slice(&edge.to_le_bytes());
        b[0x10..0x20].copy_from_slice(&words(rc));
        b[DATA..DATA + 4].copy_from_slice(&message.to_le_bytes());
        if message == QUERYPOS || message == SETPOS {
            let shared = unsafe { SHAllocShared(Some(b.as_ptr() as *const _), DATA as u32, process) };
            assert!(!shared.is_invalid());
            return renamed(&b, shared.0 as usize as u64, process);
        }
        renamed(&b, 0, process)
    }

    /// Explorer's list of appbars and the area for windows it works out from it, as in explorer.exe 10.0.26300
    /// (`CTray::_AppBarQueryPos`, `_AppBarSetPos`, `RecomputeWorkArea`), with its own taskbar hidden by itself.
    #[derive(Default)]
    struct Explorer {
        process: u32,
        screens: Vec<RECT>,
        /// Window, edge, place.
        bars: Vec<(u32, u32, RECT)>,
    }

    impl Explorer {
        fn screen_of(&self, rc: &RECT) -> Option<usize> {
            let shared = |s: &RECT| (s.right.min(rc.right) - s.left.max(rc.left)).max(0) as i64 * (s.bottom.min(rc.bottom) - s.top.max(rc.top)).max(0) as i64;
            (0..self.screens.len()).filter(|i| shared(&self.screens[*i]) > 0).max_by_key(|i| shared(&self.screens[*i]))
        }

        fn take(edge: u32, bar: &RECT, from: &mut RECT) {
            match edge {
                0 => from.left = from.left.max(bar.right),
                1 => from.top = from.top.max(bar.bottom),
                2 => from.right = from.right.min(bar.left),
                _ => from.bottom = from.bottom.min(bar.top),
            }
        }

        fn query(&self, hwnd: u32, edge: u32, mut rc: RECT) -> RECT {
            let on = self.screen_of(&rc);
            let Some(me) = self.bars.iter().find(|b| b.0 == hwnd) else { return rc };
            for b in self.bars.iter().filter(|b| b.0 != hwnd) {
                let along = b.1 & 1 == 1 && edge & 1 == 0;
                let outside = match edge {
                    0 => b.2.left <= me.2.left,
                    1 => b.2.top <= me.2.top,
                    2 => b.2.right >= me.2.right,
                    _ => b.2.bottom >= me.2.bottom,
                };
                if (along || (b.1 == edge && (me.1 != edge || outside))) && self.screen_of(&b.2).is_some_and(|s| Some(s) == on) {
                    Self::take(b.1, &b.2, &mut rc);
                }
            }
            rc
        }

        /// The answer to a block: always "done", also when the shared memory could not be opened.
        fn receive(&mut self, b: &[u8]) -> isize {
            let (hwnd, edge, asked) = (u(b, 4), u(b, 0xC), rect(&b[0x10..]));
            let message = u(b, DATA);
            match message {
                NEW if self.bars.iter().all(|x| x.0 != hwnd) => self.bars.push((hwnd, u32::MAX, RECT::default())),
                REMOVE => self.bars.retain(|x| x.0 != hwnd),
                QUERYPOS | SETPOS => {
                    // Memory made for another process does not open here.
                    let Some((shared, process)) = shared_of(b).filter(|s| s.1 == self.process) else { return 1 };
                    let Some(mut data) = read(shared, process) else { return 1 };
                    let rc = self.query(hwnd, edge, asked);
                    data[0x10..0x20].copy_from_slice(&words(&rc));
                    write(shared, process, &data);
                    if message == SETPOS
                        && let Some(x) = self.bars.iter_mut().find(|x| x.0 == hwnd)
                    {
                        (x.1, x.2) = (edge, rc);
                    }
                }
                _ => {}
            }
            1
        }

        /// The area for windows on one screen.
        fn work(&self, screen: usize) -> RECT {
            let mut a = self.screens[screen];
            for b in self.bars.iter().filter(|b| self.screen_of(&b.2) == Some(screen)) {
                Self::take(b.1, &b.2, &mut a);
            }
            a
        }
    }

    /// How a message gets from Hull to Explorer.
    #[derive(Clone, Copy, PartialEq)]
    enum Way {
        /// Before Hull's tray window is there.
        Straight,
        /// Through Hull's tray window.
        Relayed,
        /// As up to 3.0.1: through Hull's tray window, sent on as it came.
        AsItCame,
    }

    /// `SHAppBarMessage`, with `e` at the end of the way.
    fn say(e: &mut Explorer, way: Way, message: u32, hwnd: u32, edge: Edge, rc: &mut RECT) -> bool {
        let process = if way == Way::Straight { e.process } else { std::process::id() };
        let edge = match edge {
            Edge::Left => 0,
            Edge::Top => 1,
            Edge::Right => 2,
            Edge::Bottom => 3,
        };
        let b = block(message, hwnd, edge, rc, process);
        let explorer = e.process;
        let done = match way {
            Way::Relayed => pass_on(&b, explorer, |b| e.receive(b)),
            _ => e.receive(&b),
        };
        if let Some((shared, process)) = shared_of(&b) {
            *rc = rect(&read(shared, process).unwrap()[0x10..]);
            unsafe {
                let _ = SHFreeShared(HANDLE(shared as usize as *mut _), process);
            }
        }
        done != 0
    }

    /// Puts a bar in its place as Hull does (`appbar::register_on`).
    fn put(e: &mut Explorer, way: Way, hwnd: u32, edge: Edge, size: i32, on: RECT) -> RECT {
        say(e, way, NEW, hwnd, edge, &mut RECT::default());
        appbar::settle(edge, size, on, None, |m, rc| say(e, way, m, hwnd, edge, rc)).0
    }

    const DOCK: i32 = 56;
    const BAR: i32 = 32;

    /// A bar along the top and a dock along the bottom, on the main screen or on every one. The windows are 10, 11... and 20, 21...
    fn put_all(e: &mut Explorer, way: Way, scales: &[f32], bar_everywhere: bool, dock_everywhere: bool) {
        for (i, s) in e.screens.clone().into_iter().enumerate() {
            let px = |v: i32| (v as f32 * scales[i]).round() as i32;
            if i == 0 || bar_everywhere {
                put(e, way, 10 + i as u32, Edge::Top, px(BAR), s);
            }
            if i == 0 || dock_everywhere {
                put(e, way, 20 + i as u32, Edge::Bottom, px(DOCK), s);
            }
        }
    }

    fn explorer(screens: &[RECT]) -> Explorer {
        Explorer { process: other_process(), screens: screens.to_vec(), bars: Vec::new() }
    }

    /// The screens of issue 13: the main one, and a smaller one below it.
    const MAIN: RECT = RECT { left: 0, top: 0, right: 3440, bottom: 1440 };
    const BELOW: RECT = RECT { left: 0, top: 1440, right: 1440, bottom: 2340 };

    #[test]
    fn windows_get_all_between_the_bar_and_the_dock() {
        let mut e = explorer(&[MAIN, BELOW]);
        put_all(&mut e, Way::Relayed, &[1.0, 1.0], false, true);
        assert_eq!(e.work(0), r(0, 32, 3440, 1384));
        assert_eq!(e.work(1), r(0, 1440, 1440, 2284));
    }

    /// Signed in while only the small screen was on; the large one, now the main one, came later.
    #[test]
    fn a_larger_main_screen_that_comes_later_is_used_whole() {
        let small = r(0, 0, 1440, 900);
        let mut e = explorer(&[small]);
        put_all(&mut e, Way::Straight, &[1.0], false, true);
        assert_eq!(e.work(0), r(0, 32, 1440, 844));
        e.screens = vec![MAIN, BELOW];
        put_all(&mut e, Way::Relayed, &[1.0, 1.0], false, true);
        assert_eq!(e.work(0), r(0, 32, 3440, 1384));
        assert_eq!(e.work(1), r(0, 1440, 1440, 2284));
    }

    /// What issue 13 describes, when Explorer gets the blocks as they came: windows go behind the bar at the top edge, and end
    /// near the middle of the large screen.
    #[test]
    fn blocks_sent_on_as_they_came_leave_explorer_with_old_places() {
        let mut e = explorer(&[r(0, 0, 1440, 900)]);
        put(&mut e, Way::Straight, 20, Edge::Bottom, DOCK, r(0, 0, 1440, 900));
        e.screens = vec![MAIN, BELOW];
        put_all(&mut e, Way::AsItCame, &[1.0, 1.0], false, true);
        assert_eq!(e.work(0), r(0, 0, 3440, 844));
        assert_eq!(e.work(1), BELOW);
    }

    #[test]
    fn every_side_scale_and_choice_of_screens() {
        let main = r(0, 0, 2560, 1440);
        let seconds = [
            ("left", r(-1920, 200, 0, 1280)),
            ("right", r(2560, -300, 4480, 780)),
            ("above", r(320, -1080, 2240, 0)),
            ("below", r(-400, 1440, 1520, 2520)),
        ];
        for (side, second) in seconds {
            for scales in [[1.0, 1.0], [1.5, 1.0], [1.0, 1.25], [2.0, 1.75]] {
                for (bar_all, dock_all) in [(false, false), (true, false), (false, true), (true, true)] {
                    let mut e = explorer(&[main, second]);
                    // Again and again, as when settings or screens change: it comes to the same.
                    for _ in 0..3 {
                        put_all(&mut e, Way::Relayed, &scales, bar_all, dock_all);
                    }
                    for (i, s) in [main, second].into_iter().enumerate() {
                        let px = |v: i32| (v as f32 * scales[i]).round() as i32;
                        let mut strips = Vec::new();
                        if i == 0 || bar_all {
                            strips.push((Edge::Top, strip(s, Edge::Top, px(BAR))));
                        }
                        if i == 0 || dock_all {
                            strips.push((Edge::Bottom, strip(s, Edge::Bottom, px(DOCK))));
                        }
                        assert_eq!(e.work(i), left_over(s, &strips), "second screen {side}, scales {scales:?}, bar on all {bar_all}, dock on all {dock_all}, screen {i}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_dock_moved_or_taken_away_gives_its_strip_back() {
        let mut e = explorer(&[MAIN, BELOW]);
        put_all(&mut e, Way::Relayed, &[1.0, 1.0], true, true);
        // To the left side, beside the bar.
        say(&mut e, Way::Relayed, REMOVE, 20, Edge::Bottom, &mut RECT::default());
        let rc = put(&mut e, Way::Relayed, 20, Edge::Left, DOCK, r(0, 32, 3440, 1440));
        assert_eq!(rc, r(0, 32, 56, 1440));
        assert_eq!(e.work(0), r(56, 32, 3440, 1440));
        say(&mut e, Way::Relayed, REMOVE, 21, Edge::Bottom, &mut RECT::default());
        assert_eq!(e.work(1), r(0, 1472, 1440, 2340));
    }

    /// Another program's bar on the same edge: Explorer's answer comes back through Hull's window.
    #[test]
    fn explorers_answer_reaches_the_one_who_asked() {
        let mut e = explorer(&[MAIN]);
        assert_eq!(put(&mut e, Way::Straight, 90, Edge::Bottom, 40, MAIN), r(0, 1400, 3440, 1440));
        assert_eq!(put(&mut e, Way::Relayed, 20, Edge::Bottom, DOCK, MAIN), r(0, 1344, 3440, 1400));
        assert_eq!(e.work(0), r(0, 0, 3440, 1344));
    }

    #[test]
    fn a_block_is_read_and_renamed() {
        let mut b = vec![0u8; BLOCK];
        b[0] = DATA as u8;
        assert_eq!(shared_of(&b), None);
        let n = renamed(&b, 0x1_2345_6789, 77);
        assert_eq!(shared_of(&n), Some((0x1_2345_6789, 77)));
        assert_eq!(n[..SHARED], b[..SHARED]);
        // Not an appbar block.
        assert_eq!(shared_of(&n[..BLOCK - 1]), None);
        assert_eq!(shared_of(&[0xFF; BLOCK]), None);
        assert_eq!(shared_of(&[]), None);
    }

    #[test]
    fn a_block_without_shared_memory_goes_on_as_it_came() {
        let b = block(NEW, 5, 3, &RECT::default(), std::process::id());
        assert_eq!(pass_on(&b, other_process(), |s| (s == &b[..]) as isize * 7), 7);
    }

    /// Explorer does not answer in time: the one who asked keeps its own rectangle.
    #[test]
    fn no_answer_changes_nothing() {
        let asked = r(1, 2, 3, 4);
        let b = block(QUERYPOS, 5, 3, &asked, std::process::id());
        assert_eq!(pass_on(&b, other_process(), |_| 0), 0);
        let (shared, process) = shared_of(&b).unwrap();
        assert_eq!(rect(&read(shared, process).unwrap()[0x10..]), asked);
        unsafe {
            let _ = SHFreeShared(HANDLE(shared as usize as *mut _), process);
        }
    }
}
