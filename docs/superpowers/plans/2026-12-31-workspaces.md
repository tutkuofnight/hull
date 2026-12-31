# Workspaces of komorebi and GlazeWM Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The bar's `desktops` item shows and switches komorebi's or GlazeWM's workspaces while one of them runs, and Windows' desktops otherwise.

**Architecture:** `sys::workspaces` holds one plain model (screens, each with its workspaces) that Windows' desktops, komorebi and GlazeWM are all turned into; the bar draws only that model, in the look it has now. One thread per running program waits for its messages (komorebi: a named pipe of Hull's; GlazeWM: its WebSocket) and tells the UI thread when the model changed. A window that opens or comes to the front is what makes Hull look for a program that is not connected yet.

**Tech Stack:** Rust 2024, the `windows` crate 0.101 already used (named pipes, Winsock `AF_UNIX`, WinHTTP's WebSocket), Direct2D through `ui::draw`.

**Spec:** `docs/superpowers/specs/2026-12-31-workspaces-design.md`

## Global Constraints

- No new dependency. New features of the `windows` crate are fine (`Win32_Networking_WinSock` is needed).
- No second program that stays open, and nothing that runs on a timer while nothing happens.
- Nothing waits for another program on the UI thread.
- Workspace and window names never go to the log.
- No colour, font or style is read from the tiling program. Only `theme::*`, `Text` and the existing pill are used.
- With Windows' desktops the item looks and works exactly as before.
- `[workspaces]`: `from` = `auto` (default), `windows`, `komorebi`, `glazewm`; `empty` = `false` (default).
- Automatic, both running: komorebi. Chosen one not running: Windows' desktops.
- GlazeWM is GPL-3.0 and komorebi has its own licence: follow the protocols, copy no code.
- Words on screen and in comments follow CONTRIBUTING.md (plain words). Commits go to branch `workspaces`; nothing is pushed.

## Review Focus

1. komorebi is **paused** when Hull connects: it ignores the request to subscribe. Hull gives up after 2 s and shows Windows' desktops, with no thread left waiting (Task 4).
2. A message arrives **in pieces**, cut inside a letter such as "ş", or several at once: the last whole one counts (Task 4).
3. A workspace has **no name, an empty one or a very long one**: its number, or a cell of at most 96 DIPs (Tasks 2, 3).
4. A **screen the program does not know**: the item takes no room there and never shows another screen's workspaces (Task 2).
5. The list **changes between drawing and clicking**: a click on what is gone does nothing (Task 2).

## Files

| File | For |
|---|---|
| `src/sys/workspaces.rs` (new) | The model, what is shown, following, switching |
| `src/sys/workspaces/komorebi.rs` (new) | komorebi's messages, socket and pipe |
| `src/sys/workspaces/glazewm.rs` (new) | GlazeWM's messages and WebSocket |
| `src/ui/config.rs`, `src/ui/settings/model.rs` | The two settings |
| `src/ui/topbar.rs`, `src/ui/taskbar.rs`, `src/ui/mod.rs` | Drawing, clicking, when to look |
| `src/cli/json.rs` | A limit on how deep JSON may go |
| `Cargo.toml` | `Win32_Networking_WinSock` |
| `docs/GUIDE.md`, `docs/RESEARCH.md` | What it does, how it works |

---

### Task 0: Tools

Needs the partner's yes: it installs programs on their PC.

- [ ] **Step 1:** Install Rust (`winget install Rustlang.Rustup`, stable, MSVC) and Visual Studio Build Tools with the C++ workload.
- [ ] **Step 2:** Clone the repository to `C:\Users\tutku\hull-build` (Windows' tools are slow and unreliable on WSL's disk). Before each build, copy the changed files of the WSL clone there; the WSL clone stays the only place that is edited.
- [ ] **Step 3:** Run `cargo test --locked --bins` on the untouched branch. Expected: all pass. Write down any that fail before our change.

### Task 1: The two settings

**Files:** Modify `src/ui/config.rs`, `src/ui/settings/model.rs`; tests in both.

**Interfaces:**
- Produces: `Config.spaces_from: String`, `Config.spaces_empty: bool`, `config::SPACES_FROM: [(&str, &str); 4]` = `("auto","Automatic"), ("windows","Windows"), ("komorebi","komorebi"), ("glazewm","GlazeWM")`; setting ids `"spaces_from"` (choices) and `"spaces_empty"` (switch).

- [ ] **Step 1: Failing tests**

```rust
// config.rs: add to round_trip
(c.spaces_from, c.spaces_empty) = ("glazewm".into(), true);
// config.rs
#[test]
fn workspaces_come_from_a_known_place() {
    let d = Config::parse("");
    assert_eq!((d.spaces_from.as_str(), d.spaces_empty), ("auto", false));
    assert_eq!(Config::parse("[workspaces]\nfrom = \"i3\"\n").spaces_from, "auto", "an unknown one is ignored");
    let mut c = Config::parse("[workspaces]\nfrom = \"komorebi\"\nempty = true\n");
    assert_eq!((c.spaces_from.as_str(), c.spaces_empty), ("komorebi", true));
    reset_page(&mut c, "items");
    assert_eq!(c, d);
}
// model.rs: SETTINGS gets "spaces_from", "spaces_empty" (79)
#[test]
fn workspaces_are_asked_for_where_the_item_is() {
    let has = |c: &Config, dock: bool, id: &str| spaces_rows(c, dock).iter().any(|r| matches!(r, Row::Set(s) if s.key == id));
    let mut c = Config::default();
    assert!(has(&c, false, "spaces_from") && has(&c, false, "spaces_empty") && !has(&c, true, "spaces_from"));
    c.spaces_from = "windows".into();
    assert!(has(&c, false, "spaces_from") && !has(&c, false, "spaces_empty"), "it does nothing there");
    c.set_zone("desktops", Some(4));
    assert!(!has(&c, false, "spaces_from") && has(&c, true, "spaces_from"));
    c.set_zone("desktops", None);
    assert!(!has(&c, false, "spaces_from") && !has(&c, true, "spaces_from"));
}
```

- [ ] **Step 2:** `cargo test --bins workspaces` → does not compile: no field `spaces_from`.
- [ ] **Step 3:** Add the fields, defaults, the `[workspaces]` lines in `to_toml` with the comments of the spec, the parser arms (`from` only when in `SPACES_FROM`), and both to the `"items"` arm of `reset_page`.
- [ ] **Step 4:** Add `fn spaces_rows(c: &Config, dock: bool) -> Vec<Row>`, empty unless the `desktops` item is there (`zone_of` above 2 is the dock). `bar_rows` and `dock_rows` end with it, beside `tray_rows`:
  - `Row::Head("Workspaces")`
  - `seg("spaces_from", "Workspaces from", "Automatic: komorebi's or GlazeWM's while one of them runs, else Windows' desktops.", "komorebi glazewm tiling window manager virtual desktops")`
  - `toggle("spaces_empty", "Show empty workspaces", "Off: only those with a window, and the one you are on.", "komorebi glazewm tiling hide")`, left out when `spaces_from` is `windows`.
- [ ] **Step 5:** `cargo test --bins` → all pass, `each_setting_goes_back_on_its_own` and `full_key`'s tests too.
- [ ] **Step 6:** Commit `Settings: where workspaces come from, and whether empty ones show`.

### Task 2: The model

**Files:** Create `src/sys/workspaces.rs`; modify `src/sys/mod.rs`.

**Interfaces:**
- Produces:

```rust
#[derive(Clone, Debug, PartialEq)]
pub enum Go { Desktop(usize), Komorebi(usize, usize), Glaze(Vec<String>) } // Glaze: the messages to send, in order
#[derive(Clone, Debug, PartialEq)]
pub struct Space { pub name: String, pub here: bool, pub filled: bool, pub go: Go }
/// `at`: its top left corner in pixels. None: on every screen (Windows' desktops).
#[derive(Clone, Debug, PartialEq)]
pub struct Screen { pub at: Option<(i32, i32)>, pub spaces: Vec<Space> }
pub fn windows(count: usize, current: usize) -> Vec<Screen>;          // 1 to 9, all filled
pub fn choose<T>(from: &str, komorebi: Option<T>, glaze: Option<T>) -> Option<T>;
pub fn on_screen(v: &[Screen], at: (i32, i32)) -> Option<usize>;
pub fn shown(spaces: &[Space], empty: bool, squeeze: u8) -> Vec<usize>; // at most 20, the one in view always among them
pub fn go_of(v: &[Screen], screen: usize, space: usize) -> Option<Go>;
pub fn called(name: Option<&str>, index: usize) -> String;            // blank: index + 1
```

- [ ] **Step 1: Failing tests**, one per rule, with a helper `sp(name, here, filled)` whose `go` is `Go::Komorebi(0, 0)`:

```rust
assert_eq!(windows(0, 0)[0].spaces.len(), 1);
assert_eq!(windows(12, 3)[0].spaces.len(), 9);
assert!(windows(3, 1)[0].spaces[1].here && windows(3, 1)[0].at.is_none());

assert_eq!(choose("auto", Some(1), Some(2)), Some(1));
assert_eq!(choose("auto", None, Some(2)), Some(2));
assert_eq!(choose("glazewm", Some(1), None), None);
assert_eq!(choose("windows", Some(1), Some(2)), None);

let two = vec![Screen { at: Some((0, 0)), spaces: vec![] }, Screen { at: Some((-1920, 0)), spaces: vec![] }];
assert_eq!(on_screen(&two, (-1920, 0)), Some(1));
assert_eq!(on_screen(&two, (1920, 0)), None, "a screen it does not know");
assert_eq!(on_screen(&windows(2, 0), (1920, 0)), Some(0));

let v = [sp("1", false, true), sp("2", true, false), sp("3", false, false)];
assert_eq!(shown(&v, false, 0), [0, 1]);
assert_eq!(shown(&v, true, 1), [0, 1, 2]);
assert_eq!(shown(&v, true, 2), [1], "no room: only the one in view");
assert_eq!(shown(&windows(4, 0)[0].spaces, false, 2), [0, 1, 2, 3], "Windows' stay as they were");
// 30 of them, the 26th in view
let many: Vec<Space> = (0..30).map(|i| sp("x", i == 25, true)).collect();
assert!(shown(&many, true, 0).len() == 20 && shown(&many, true, 0).contains(&25));

assert_eq!(go_of(&two, 0, 4), None);
assert_eq!(go_of(&two, 7, 0), None);
assert_eq!([called(None, 2), called(Some("  "), 0), called(Some("web"), 5)], ["3", "1", "web"]);
```

- [ ] **Step 2:** `cargo test --bins workspaces` → fails to compile.
- [ ] **Step 3:** Implement. Everything here is pure: no Windows calls.
- [ ] **Step 4:** Run again → pass. **Step 5:** Commit `Workspaces: one model for Windows' desktops and tiling programs`.

### Task 3: The bar draws the model

**Files:** Modify `src/ui/topbar.rs`, `src/ui/taskbar.rs` (its call of `item_ctx`, its redraw).

**Interfaces:**
- Consumes: Task 2; `Config.spaces_empty`.
- Produces: `Topbar.spaces: Vec<Screen>`, `Topbar.desk_x: Vec<Tween>` (one per screen, over the places of what is shown), `Hit::Desk(usize, usize)` (screen, space), `item_ctx(a, hover, pressed, on_dock, monitor: &RECT)`. `Topbar.desks` stays: what Windows says.

- [ ] **Step 1: Failing test** for the only new geometry, `fn cells(names: &[String], vertical: bool, measure: impl Fn(&str) -> f32) -> Vec<(f32, f32)>` (start and length of each, in DIPs) and `fn between(cells: &[(f32, f32)], at: f32) -> (f32, f32)` (the highlight on its way):

```rust
let wide = |s: &str| s.chars().count() as f32 * 7.0;
let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
assert_eq!(cells(&s(&["1", "2"]), false, wide), [(0.0, 24.0), (24.0, 24.0)], "as before");
assert_eq!(cells(&s(&["10", "scratchpad", &"x".repeat(80)]), false, wide), [(0.0, 26.0), (26.0, 82.0), (108.0, 96.0)]);
assert_eq!(cells(&s(&["web"]), true, wide), [(0.0, 24.0)], "a side edge has no room for words");
assert_eq!(between(&[(0.0, 24.0), (24.0, 82.0)], 0.5), (12.0, 53.0));
assert_eq!(between(&[(0.0, 24.0)], 3.0), (0.0, 24.0), "the list became shorter");
assert_eq!(between(&[], 0.0), (0.0, 0.0));
```

- [ ] **Step 2:** Run → fails to compile.
- [ ] **Step 3:** Implement both. One character: `CELL`; else `measure + 12`, from `CELL` to 96.
- [ ] **Step 4:** Use them in `width_of` (cells + 4; 0 when the screen has none) and `draw_item`, in place of `CELL * n`. Pill, highlight, weights and colours stay as they are. A long name is cut with "…" by `Canvas::text`. On a side edge a name of more than two characters shows its first one.
- [ ] **Step 5:** `refresh()` sets `spaces` to `windows(desks.0, desks.1)` for now, moves each screen's `desk_x` over 260 ms `Curve::InOut` as today, and redraws the bar, and the dock when the item is on it. The dock counts a moving `desk_x` as moving.
- [ ] **Step 6:** A click takes `go_of`; `Go::Desktop(i)` does what a click does now, anything else is left for Task 5. `say`: "Desktop N" for Windows' desktops, "Workspace N" for a name that is a number, else the whole name.
- [ ] **Step 7:** `cargo test --bins` → pass. Save pictures with `hull --shots <folder> layout` before and after: the bar's item is pixel for pixel the same.
- [ ] **Step 8:** Commit `The desktops item draws from the workspaces model`.

### Task 4: komorebi

**Files:** Create `src/sys/workspaces/komorebi.rs`; modify `src/cli/json.rs`, `Cargo.toml`.

**Interfaces:**
- Produces: `fn read(state: &J) -> Option<Vec<Screen>>`; `pub fn follow(told: impl FnMut(Vec<Screen>)) -> bool` (blocks while connected; false: could not connect); `pub fn go(monitor: usize, workspace: usize)`; `struct Lines` with `fn push(&mut self, part: &[u8]) -> Result<Option<String>, TooLong>` (the last whole line; more than 4 MB without an end is `TooLong`).

Protocol (checked in komorebi v0.1.41 and on this PC):
- Requests: one line of JSON on the Unix socket `%LOCALAPPDATA%\komorebi\komorebi.sock`, a new connection each. `{"type":"State"}` answers with the state as JSON and is complete when Hull has shut down its writing side and komorebi closes. `{"type":"AddSubscriberPipe","content":"<name>"}`, `{"type":"RemoveSubscriberPipe","content":"<name>"}`, `{"type":"FocusMonitorWorkspaceNumber","content":[<monitor>,<workspace>]}`.
- komorebi connects to `\\.\pipe\<name>` for reading **and** writing, so the pipe is `PIPE_ACCESS_DUPLEX`, and must exist first. Each notification is `{"event":…,"state":<state>}` and a line end.
- komorebi writes while it holds its own lock: a pipe nobody reads **freezes the partner's window manager**. Read without a pause and do nothing slow between reads.
- It forgets a subscriber only on error 2 or 232, so close the pipe without `DisconnectNamedPipe`.
- Screens: `monitors.elements[]`, `size.left` / `size.top` (its `right` and `bottom` are a width and a height). Workspaces: `workspaces.elements[]` and `workspaces.focused`; `name` may be null. Filled: `containers.elements` or `floating_windows.elements` not empty, or `monocle_container` or `maximized_window` not null.

- [ ] **Step 1: Failing tests**
  - `read` on a cut-down state written by hand (no real titles): screen 0 at (0, 0) with "1" empty, "2" with a window and focused, one with `"name": null` and a floating window; screen 1 at (-1920, 0) with "Laptop" and a monocle. Asserts names `["1","2","3"]`, `here` only on "2", `filled` `[false, true, true]`, `at` of both, `go` of the third is `Go::Komorebi(0, 2)`.
  - `read(&J::parse("{}").unwrap()) == None`; monitors with no `workspaces` are left out.
  - `Lines`: `"{\"a\":\"ş\"}\n"` pushed one byte at a time gives one line, at the last byte; `"1\n2\n3"` gives `Some("2")` and then `"\n"` gives `Some("3")`; 5 MB without an end is `TooLong`.
  - `a_pipe_nobody_joins_is_given_up`: waiting on a new pipe returns in under 3 s.
  - `a_pipe_is_read_to_its_end`: a thread opens the pipe with `OpenOptions` read + write, writes two notifications and closes; both arrive and the reader returns.
  - `json.rs`: `J::parse(&"[".repeat(10_000)).is_none()`, and 100 levels closed properly still parse.
- [ ] **Step 2:** Run → fails to compile.
- [ ] **Step 3:** Implement. Pipe name `hull-workspaces-<pid>`, `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`, overlapped so that waiting for komorebi ends after 2 s. Socket: Winsock `AF_UNIX`, 2 s for sending and receiving. `follow`: pipe, subscribe, wait, ask `State` once, then read until the pipe breaks. `J::parse` refuses more than 128 levels.
- [ ] **Step 4:** Run → pass. **Step 5:** Commit `komorebi: its workspaces, and going to one`.

### Task 5: Following what runs

**Files:** Modify `src/sys/workspaces.rs`, `src/ui/taskbar.rs` (`on_shell_hook`), `src/ui/topbar.rs`, `src/ui/mod.rs` (start, `apply_config`).

**Interfaces:**
- Consumes: `komorebi::{follow, go}`.
- Produces: `pub fn read(from: &str) -> Option<Vec<Screen>>` (None: Windows' desktops; always None while filming); `pub fn nudge()`; `pub fn go(to: Go)` (on a worker thread).

Rules:
- `nudge()` returns at once when `from` is `windows` or everything it allows is connected. Else, unless one waits already, a thread sleeps 1 s and then looks once for `komorebi.exe` / `glazewm.exe` with `WTSEnumerateProcessesW` (its feature is in use already).
- Found: one following thread per program. It tries at once, then after 0.5, 1, 2 and 4 s, and stops trying when the process is gone. When a connection ends: forget its screens, tell the UI, look once more.
- The UI is told (`ui_call(topbar::refresh)`) only when the screens differ from the last ones.
- Called from: start, `apply_config`, and a window created or activated in `on_shell_hook`. Not from `on_tick`.

- [ ] **Step 1: Failing test** for the part with choices, `fn wanted(from: &str, connected: [bool; 2]) -> [bool; 2]` (komorebi, GlazeWM): `("auto", [false, false])` → both; `("auto", [true, false])` → `[false, true]`; `("komorebi", [false, false])` → `[true, false]`; `("windows", …)` → none.
- [ ] **Step 2:** Run → fails. **Step 3:** Implement, and let `refresh()` use `read(&cfg.spaces_from)` before `windows(..)`. Clicks go to `go`.
- [ ] **Step 4:** `cargo test --bins` → pass.
- [ ] **Step 5: By hand, on the partner's PC** (installed Hull stopped with `hull stop`, `hull.toml` copied first). Check each and write down what happened:
  - Hull started before komorebi, and after it: workspaces show in both cases.
  - Switching by key and by click, on both screens; a window moved to an empty workspace makes it show.
  - komorebi stopped: Windows' desktops within a second. Started again: workspaces are back. If they stay away until a window is touched, also watch `%LOCALAPPDATA%\komorebi` with `sys::watch`.
  - komorebi paused, then Hull restarted: Windows' desktops, no hang; after resuming, workspaces.
  - Hull killed: komorebi goes on switching without a delay.
  - Both settings, from Settings and from the file.
  - After 5 minutes untouched, Hull's processor time has not grown more than the version before the change.
- [ ] **Step 6:** Commit `The bar follows komorebi while it runs`.

### Task 6: GlazeWM

**Files:** Create `src/sys/workspaces/glazewm.rs`; modify `src/sys/workspaces.rs`.

**Interfaces:**
- Produces: `fn read(answer: &J) -> Option<Vec<Screen>>`; `pub fn follow(port: u16, told: impl FnMut(Vec<Screen>)) -> bool`; `pub fn go(port: u16, messages: &[String])`; `pub const PORT: u16 = 6123`.

Protocol (read in GlazeWM's source, not tried against the real program):
- WebSocket on `127.0.0.1:6123`, text messages. `query monitors` answers `{"messageType":"client_response","clientMessage":"query monitors","data":{"monitors":[…]},"error":null,"success":true}`. Events come as `{"messageType":"event_subscription",…}`.
- Subscribe: `sub --events focus_changed focused_container_moved workspace_activated workspace_deactivated workspace_updated window_managed window_unmanaged monitor_added monitor_updated monitor_removed user_config_changed`. After any event ask `query monitors` again; events that came meanwhile cost one more question, not one each.
- Monitor: `x`, `y`, `children` (those with `"type":"workspace"`). Workspace: `name`, `displayName`, `isDisplayed` (that is `here`), `children` (not empty: filled).
- Go: `command focus --workspace=<name>`. GlazeWM splits messages at white space, so a name with one is gone to by its `id`, in two messages: `command focus --container-id=<id>`, then `command wm-redraw`. The first makes it the workspace in view but leaves the windows as they are; the second shows and hides them. (GlazeWM's own shortcuts split the same way, so such names are rare: its `display_name` is meant for words.)

- [ ] **Step 1: Failing tests**
  - `read` on a hand-written answer: two monitors, a workspace with `displayName` "My web" and `name` "1" → name "My web", `Go::Glaze` of `["command focus --workspace=1"]`; one named "my space" with `id` "ab-1" → `["command focus --container-id=ab-1", "command wm-redraw"]`; a non-workspace child is skipped; `"success":false` → None.
  - Against a stand-in in the test (`TcpListener` on port 0; SHA-1 for the handshake through `Win32_Security_Cryptography`): `follow` tells the first screens, then new ones after an event, and returns when the stand-in closes; an answer split over two frames is put together; `go` sends its messages in order, each after the answer to the one before, and stops at one that fails.
  - Something else on the port (answers `HTTP/1.1 200 OK`): `follow` returns false in under 5 s.
  - 40 s of silence does not end the connection (`#[ignore]`, run once by hand).
- [ ] **Step 2:** Run → fails to compile.
- [ ] **Step 3:** Implement with WinHTTP's WebSocket (`WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET`, no proxy), as `sys/web.rs` uses WinHTTP. 3 s for the handshake, then no limit on receiving. 4 MB a message at most. `go` uses a connection of its own.
- [ ] **Step 4:** Let Task 5's looking start it too. `cargo test --bins`, and the ignored one → pass.
- [ ] **Step 5:** Commit `The bar follows GlazeWM while it runs`.

### Task 7: Words, pictures, last look

- [ ] **Step 1:** `docs/GUIDE.md`: the top bar row (line 14), the `[workspaces]` block of the settings file, the Items paragraph. `docs/RESEARCH.md`: both protocols, beside "Virtual desktops", saying that GlazeWM's was tried only against a stand-in.
- [ ] **Step 2:** `cargo build --release --locked` and `cargo test --locked --bins` → no new warnings, all pass.
- [ ] **Step 3:** Pictures of the bar with komorebi's workspaces and of the settings rows, with no private titles in view. Compare with the rest of Hull: same pill, font, colours and rows.
- [ ] **Step 4:** Show the partner. Ask before putting the new build in place of the installed Hull, before pushing, and before a pull request to vyeos/hull.
