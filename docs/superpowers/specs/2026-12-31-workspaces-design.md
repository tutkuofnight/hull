# Workspaces of komorebi and GlazeWM on the bar

## Intent

The bar's `desktops` item shows Windows' virtual desktops. Whoever tiles with komorebi or GlazeWM does not use those, so the
item always says "1". Hull should show and switch the tiling program's workspaces instead, with nothing to set up, for anyone
who installs it.

## What it does

- While komorebi or GlazeWM **runs**, the `desktops` item shows its workspaces. Otherwise it shows Windows' desktops, exactly as now.
  Running counts, not installed: a stopped one has no workspaces.
- It changes over live. The tiling program often starts after Hull and may stop or restart at any time.
- Names and which one is shown come from the tiling program. A name longer than a digit gets the room it needs.
- A click goes to that workspace.
- Each screen's bar shows that screen's workspaces.
- Shown: workspaces that hold a window, and the one in view. All of them with `empty = true`.
- **It looks like Hull.** Same pill, sliding highlight, font, colours, corners and text size as now, all from the Look page. No
  colour, font or style is read from the tiling program, and the new settings use Hull's own rows and controls.

## Settings

In Hull Settings, on Layout, where the item is (shown only while the item is on the bar or the dock):

| Row | Choices | Default |
|---|---|---|
| Workspaces from | Automatic, Windows, komorebi, GlazeWM | Automatic |
| Show empty workspaces | on / off | off |

```toml
[workspaces]
from = "auto"    # auto, windows, komorebi, glazewm
empty = false    # true: the ones without a window too
```

`hull get`, `hull set` and `hull reset` know both. A chosen program that does not run: Windows' desktops. Both run, on
Automatic: komorebi. "Show empty workspaces" is left out of the page when the choice is Windows, where it does nothing.

## Not in this change

- Four-finger swipes, `desktop-next` / `desktop-previous` and Task View stay with Windows' desktops.
- Layouts, window titles, moving windows between workspaces.
- GlazeWM only reports workspaces that are active (or kept alive), so `empty = true` can show no others.

## Must not happen

- A second program that stays open. This was tried with komorebi-bar (about 220 MB) and turned down.
- Looking every so often while nothing happens, or waiting for another program on the UI thread.
- A new dependency.
- Workspace or window names in the log.
- A hang, a crash or a wrong item when the other program is missing, slow, closing, or says something unexpected.

## Approaches

1. **Hull talks to each program itself** (chosen). komorebi: its local socket for requests, a named pipe of Hull's for its
   notifications, which carry the whole state. GlazeWM: its WebSocket on 127.0.0.1:6123 (`query monitors`, `sub --events`,
   `command focus --workspace`). No other process, changes arrive at once. Costs a small amount of protocol code.
2. **Run `komorebic` and `glazewm` for each request and keep one open for events.** Less code, but a process stays open and
   Hull has to find both programs.
3. **Ask every second.** Simplest, but late, and against "nothing runs while nothing happens".

The partner approved the behaviour and left how it is built to us; 1 is our pick because memory use was their reason for a
built-in version.

## Left to the builder

- How Hull notices that a tiling program started, without polling.
- What happens past nine workspaces (the item stops at nine desktops now).
- GlazeWM splits messages at spaces, so a workspace whose name has one is gone to by its id (focus, then redraw) instead of its
  name. Read in GlazeWM's source, not tried against the real program.

## Checking it

- Unit tests for reading both programs' messages, for which workspaces show, and for the settings.
- By hand with komorebi 0.1.41 on two screens: start and stop it while Hull runs, switch by key and by click, both settings.
- GlazeWM is not installed on the partner's PC: it is tested against a small stand-in that speaks its protocol, and the pull
  request says so.
- GlazeWM is GPL-3.0 and Hull is MIT: its protocol is followed, none of its code is copied.
