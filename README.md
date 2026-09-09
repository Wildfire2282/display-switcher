# DisplaySwitcher

Lightweight Windows tray tool to switch between connected monitors and an
extended desktop.

## Use

- Pick a monitor entry (under 显示设备) for single-display mode, **复制 /
  Duplicate** for the same image everywhere, or **拓展 / Extend** to span all
  screens. The checked entry shows the current state.
  (On a Chinese system the tail reads 刷新设备列表 / 开机自启 / 语言 /
  关于 / 退出 — the menu follows the OS language; the 语言 / Language submenu locks
  Follow System / 中文 / English for this session.)
 - **Refresh Devices** re-detects monitors (use after sleep/resume or replug if the
   list looks stale). Left-click the tray icon does the same refresh without
   opening the menu.

Hotkeys: Ctrl+Shift+Z (first monitor), Ctrl+Shift+X (second monitor),
Ctrl+Shift+C (extend). A conflict reports which combination is taken.

The tooltip shows the current state on one line. All failures pop an error
dialog; success is silent. Logs live under
`%LOCALAPPDATA%\DisplaySwitcher\logs\`.
