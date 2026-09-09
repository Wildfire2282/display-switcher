# DisplaySwitcher SPEC

> Tool behavior and acceptance for `display-switcher`. Engineering standards
> come from `docs/unified-scheme.md` and win on conflict.

## 1. Behavior

### 1.1 What it does

Resident tray tool that switches monitor topology on Windows 11:

- **Single display**: light up one connected monitor by its stable hardware id,
  all others go dark. No-op when it is already the sole active target (avoids
  a modeset flash).
- **Display modes** (own menu group after the device list): **复制**
  (`SDC_TOPOLOGY_CLONE`, same image on every monitor) and **拓展** (desktop
  spanned across monitors). Exactly one of single-entry/复制/拓展 is checked;
  both modes need ≥2 monitors (grayed otherwise). No-op when the mode is
  already live (avoids a modeset flash); on a single lit target 复制 stays
  put (nothing to clone onto).
- **Language**: session mode on the scheme-v8 fixed tail (Follow System /
  中文 / English, audio-switcher reference; default Follow System:
  Simplified-Chinese locales → 中文, everything else → English;
  Traditional-Chinese locales fall back to English, untranslated). A runtime
  locale switch (`intl`) rebuilds the menu live in Follow-System mode. The
  choice is session-scoped — the tool keeps no config; error details stay
  English.
- **Refresh Devices**: manual re-enumeration from the fixed tail; fallback for
  sleep-resume and notification-callback loss. Automatic `WM_DISPLAYCHANGE` /
  `WM_DEVICECHANGE` handling stays (100ms debounce, one update per burst).
- **Left-click refreshes**: a left-click re-reads monitors/topology and
  refreshes the tooltip (same as **Refresh Devices**, without changing any
  state); the menu opens on right-click only
  (`with_menu_on_left_click(false)`). Neither button leaves a dead zone.

### 1.2 Inputs / outputs

| Input | Mapping | Output |
|---|---|---|
| Menu `single:{adapter_low}:{target_id}` | `app::Action::Single` | `domain::switch_to_single` |
| Menu `extend` | `app::Action::Extend` | `domain::switch_to_extend` |
| Menu `duplicate` | `app::Action::Duplicate` | `domain::switch_to_duplicate` |
| Menu `refresh` | `app::Action::Refresh` | full `refresh_ui` (uncached re-enumeration) |
| Menu `autostart` | `app::Action::AutostartToggle` | `set_autostart` flip, never on `Unknown` |
| Menu `about` | `app::Action::About` | `open_url(ABOUT_URL)` |
| Menu `exit` | `app::Action::Exit` | clean exit, no tray residue |
| Ctrl+Shift+Z / X | hotkey slots 0 / 1 | `switch_to_monitor_index` |
| Ctrl+Shift+C | hotkey extend | `switch_to_extend` |

Failures: user-actionable errors pop a dialog (`show_msgbox` /
`show_autostart_error`); success is silent. Hotkey conflicts report every
taken combination with its Win32 code and keep the tray running.

### 1.3 Stable hardware id

A monitor is keyed by `(adapterId.LowPart, targetId)` from CCD, sorted
ascending. Enumeration order, menu order, and hotkey slots all follow this
sort, so slot bindings never flip between refreshes. CCD target ids are
driver-assigned: after replug or driver update the same physical monitor may
reappear under a new id; use Refresh Devices, and re-pick the entry if the
single-target choice looks stale.

### 1.4 Real-machine acceptance

Minimum ship-blocking subset (record build numbers, never "latest"):

- Single screen 100% + mixed-DPI dual screen smoke (menu, tooltip, title).
- Reboot with autostart on: entry present, single instance, no error dialog.
- Unplug/replug second monitor: burst coalesces to one update; Refresh
  re-enumerates; stale single-target choice reports `TargetNotFound` without
  changing state.
- Duplicate on dual screen: same image on both monitors; back to 拓展
  restores the span (no-op clicks never flash).
- Sleep-resume: Refresh restores a correct menu when callbacks were lost.
- Second launch exits silently (exit 0); broken mutex ACL dialogs + exit 1.

## 2. 1.0-contract registry

- Menu ids `title single:* devices_header refresh duplicate extend autostart language lang_system lang_zh lang_en about exit`: never rename,
  never reuse deleted ids. Adding items is minor.
- Autostart location: `HKCU\...\Run` value `DisplaySwitcher` via `auto-launch`
  `CurrentUser`. Moving it is major.
- Default hotkeys (Ctrl+Shift+Z/X/C) are part of the contract; changing them
  is major.
- Config format: none (no persistence; nothing to freeze).

## 3. Exemptions (§8 registry)

| Item | Rationale | Review-by | Owner | On user request |
|---|---|---|---|---|
| Theme following (`platform/theme.rs` + `ui/icon.rs`) | Tray reuses the exe-embedded icon; monochrome glyph is legible on light and dark taskbars | 2027-06 | DisplayRefactor | implement following |
| DPI module (`platform/dpi.rs`) | Menus/text are system-rendered; single 64px icon + software fallback stay sharp per screenshot evidence below | 2027-06 | DisplayRefactor | add `tray_icon_size`/`pick_size` |
| Bitmap sizes (`icons/*_<size>.rgba` set) | No per-size RGBA set; tray icon reuses the exe-embedded `icons/app.ico` (slim 16/24/32/48/256 set) + runtime fallback renderer until the third-occurrence sharing trigger (§8) pulls the workspace renderer | 2027-06 | DisplayRefactor | generate full set |
| Per-tool icon note (ex `tools/gen_icon.rs`) | Renderer stays per-tool (logic folded into `ui/tray.rs` fallback) until a third tool needs it, then it moves to workspace `tools/` per §8 | 2027-06 | DisplayRefactor | extract shared renderer |
| `tracing-subscriber` without `env-filter` | Baseline `env-filter` pulls the regex engine (~300KB tables) for a verbosity this tray never varies; static `Level::DEBUG` gate instead (see `lib.rs::init_logging`) | 2027-06 | DisplayRefactor | restore on request |

## 4. Autostart migration note

Pre-`auto-launch` builds wrote `HKCU\...\Run\DisplaySwitcher` directly. The
current build manages the same value through `auto-launch`; `ensure_migrated`
deletes it only when it points at a stale location (current-exe entries are
left alone, unreadable keys are never written). Key names locked by
`run_key_constants_are_stable`.
