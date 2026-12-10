# DisplaySwitcher SPEC

Tool behavior and acceptance for `display-switcher`.

## 1. Behavior

### 1.1 What it does

Resident tray tool that switches monitor topology on Windows 11:

- **Single display**: light up one connected monitor by its stable hardware
  id, all others go dark. No-op when it is already the sole active target
  (avoids a modeset flash).
- **Display modes** (own menu group after the device list): **复制**
  (`SDC_TOPOLOGY_CLONE`, same image on every monitor) and **扩展**
  (desktop spanned across monitors). Exactly one of single-entry/复制/扩展
  is checked; both modes need ≥2 monitors (grayed otherwise). No-op when
  the mode is already live (avoids a modeset flash); on a single lit
  target 复制 stays put (nothing to clone onto).
- **Tooltip** names the live topology: the lone active monitor's name in
  single mode, `Extended (N)` / `扩展 (N)` or `Duplicate (N)` / `复制 (N)`
  with several active monitors, bare tool name with none.
- **Language**: session mode (Follow System / 中文 / English submenu;
  default Follow System: Simplified-Chinese locales → 中文, everything
  else → English; Traditional-Chinese locales fall back to English,
  untranslated). A runtime locale switch (`intl`) rebuilds the menu live
  in Follow-System mode. The choice is session-scoped — the tool keeps no
  config; error details stay English.
- **Refresh Devices**: manual re-enumeration from the fixed tail; fallback
  for sleep-resume and notification-callback loss. Automatic
  `WM_DISPLAYCHANGE` / `WM_DEVICECHANGE`Handling stays (100ms debounce,
  one update per burst).
- **Left-click refreshes**: a left-click re-reads monitors/topology and
  refreshes the tooltip (same as **Refresh Devices**, without changing
  any state); the menu opens on right-click only
  (`with_menu_on_left_click(false)`). Neither button leaves a dead zone.

### 1.2 Inputs / outputs

| Input | Mapping | Output |
|---|---|---|
| Menu `single:{adapter_low}:{target_id}` | `app::Action::Single` | `domain::switch_to_single` |
| Menu `extend` | `app::Action::Extend` | `domain::switch_to_extend` |
| Menu `duplicate` | `app::Action::Duplicate` | `domain::switch_to_duplicate` |
| Menu `refresh` | `app::Action::Refresh` | full `refresh_ui` (uncached re-enumeration) |
| Menu `autostart` | `app::Action::AutostartToggle` | autostart flip, never on `Unknown` |
| Menu `about` | `app::Action::About` | `open_url(ABOUT_URL)` |
| Menu `exit` | `app::Action::Exit` | clean exit, no tray residue |
| Ctrl+Shift+Z / X | hotkey slots 0 / 1 | `switch_to_monitor_index` |
| Ctrl+Shift+C | hotkey extend | `switch_to_extend` |

Failures: user-actionable errors pop a dialog; success is silent. Hotkey
conflicts report every taken combination with its plain Win32 code and
keep the tray running (without hotkeys).

### 1.3 Stable hardware id

A monitor is keyed by `(adapterId.LowPart, targetId)` from CCD, sorted
ascending. Enumeration order, menu order, and hotkey slots all follow
this sort, so slot bindings never flip between refreshes. CCD target ids
are driver-assigned: after replug or driver update the same physical
monitor may reappear under a new id; use Refresh Devices, and re-pick
the entry if the single-target choice looks stale.

### 1.4 Autostart

Per-user `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run` value
`DisplaySwitcher` holding the quoted current-exe path, written directly
via the Win32 registry API. At startup an existing entry that is stale,
unquoted, or carries arguments is rewritten to the canonical quoted
current-exe form (an exe move keeps autostart working); a Task Manager
disable (`StartupApproved`) is preserved by that rewrite and honored by
state reads. Toggling on in the menu clears the Task Manager disable.
The toggle is grayed and inert while the state cannot be read.

### 1.5 Logging

Debug-level log at `%LOCALAPPDATA%\DisplaySwitcher\logs\display-switcher.log`;
at each launch a log over 1 MiB is discarded and restarted. Without a
writable log directory, warnings fall back to stderr.

### 1.6 Real-machine acceptance

Minimum ship-blocking subset (record build numbers, never "latest"):

- Single screen 100% + mixed-DPI dual screen smoke (menu, tooltip, title).
- Reboot with autostart on: entry present, single instance, no error dialog.
- Unplug/replug second monitor: burst coalesces to one update; Refresh
  re-enumerates; stale single-target choice reports `TargetNotFound`
  without changing state.
- Duplicate on dual screen: same image on both monitors and the tooltip
  says Duplicate; back to 扩展 restores the span (no-op clicks never flash).
- Sleep-resume: Refresh restores a correct menu when callbacks were lost.
- Second launch exits silently (exit 0); broken mutex ACL dialogs + exit 1.
