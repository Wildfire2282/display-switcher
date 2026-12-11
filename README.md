# DisplaySwitcher

Lightweight Windows tray tool to switch between connected monitors and an extended desktop. Single-file executable, no installer, no runtime dependencies (Windows 10/11, 64-bit).

## English

### Getting started

Download `display-switcher-v<version>-x64.exe` from Releases and run it. A tray icon appears in the notification area; right-click it to open the menu. Only one instance runs at a time.

### Switching modes

- Pick a monitor entry (under the devices group) for single-display mode — only that screen stays lit.
- **Duplicate** shows the same image on every connected monitor.
- **Extend** spans the desktop across all connected monitors.
- The checked entry is the current mode. Selecting the mode that is already live is a no-op (no screen flash). Duplicate/Extend need at least two monitors and are greyed out otherwise.

### Refresh Devices

Re-reads the connected monitors and the live topology without changing the mode. Use it after sleep/resume or replugging a monitor if the list looks stale. Left-clicking the tray icon does the same refresh. Display changes are also picked up automatically (bursts are coalesced into one refresh).

### Hotkeys

- `Ctrl+Shift+Z` — first monitor (single-display)
- `Ctrl+Shift+X` — second monitor (single-display)
- `Ctrl+Shift+C` — Extend

If a combination is already taken, startup reports which ones are unavailable and the tray keeps running without hotkeys.

### Language

The Language submenu locks **Follow System** (default), **中文**, or **English** for the current session. The choice is not saved; on restart the system language is followed again. Simplified-Chinese locales use Chinese; everything else (including Traditional-Chinese locales) uses English.

### Run at startup

The **Run at startup** toggle registers the current executable under the per-user Run key. If you move the exe, the next launch rewrites the entry to the new path. A disable set in Task Manager's Startup tab is preserved and shown as off.

### Files

- Logs: `%LOCALAPPDATA%\DisplaySwitcher\logs\display-switcher.log` (rotated when the previous log exceeds 1 MiB).
- Exit from the tray menu (**Exit**).

## 中文

### 开始使用

从 Releases 下载 `display-switcher-v<版本>-x64.exe` 并运行。通知区域出现托盘图标，右键点击打开菜单。同一时间只运行一个实例。

### 切换模式

- 点击设备组下的某个显示器条目进入单显示器模式——只有该屏幕亮起。
- **复制**：所有已连接显示器显示相同画面。
- **扩展**：桌面跨所有已连接显示器展开。
- 当前模式有勾选标记。重复选择已生效的模式不会有任何动作（不会闪屏）。复制/扩展需要至少两台显示器，否则置灰。

### 刷新设备列表

重新读取已连接的显示器与当前拓扑，不改变模式。睡眠唤醒或重新插拔显示器后列表不对劲时使用；左键点击托盘图标效果相同。显示器变化也会自动感知（同一批变化只刷新一次）。

### 快捷键

- `Ctrl+Shift+Z`——第一台显示器（单显示）
- `Ctrl+Shift+X`——第二台显示器（单显示）
- `Ctrl+Shift+C`——扩展

组合键被占用时，启动会报告哪些不可用，托盘仍会运行（不带快捷键）。

### 语言

语言子菜单可为本次运行锁定**跟随系统**（默认）、**中文**或 **English**。选择不保存，重启后重新跟随系统。简体中文系统显示中文；其余系统（包括繁体中文）显示 English。

### 开机自启

**开机自启**开关把当前 exe 路径注册到当前用户的 Run 项。移动 exe 后下次启动会自动改写新路径。在任务管理器启动选项卡中禁用后，状态显示为关且不被覆盖。

### 文件

- 日志：`%LOCALAPPDATA%\DisplaySwitcher\logs\display-switcher.log`（上次日志超过 1 MiB 时启动轮转）。
- 从托盘菜单 **退出** 结束程序。

## License

MIT
