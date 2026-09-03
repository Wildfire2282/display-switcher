# Implementation Plan: display-switcher（Windows 显示器快捷切换工具）

## Overview

用 Rust 构建单文件 Windows exe，常驻后台、无主窗口、仅托盘图标。提供三组全局快捷键：Ctrl+Shift+Z 只启用 4K 显示器、Ctrl+Shift+X 只启用 2K 显示器、Ctrl+Shift+C 扩展双屏全开。托盘右键菜单镜像三个动作，外加“开机自启”勾选项和“退出”。显示切换走 Win32 CCD DisplayConfig API（Query/SetDisplayConfig），快捷键走 RegisterHotKey 消息循环，开机自启走 HKCU Run 注册表项。

前提假设（均已于 2026-09-04 确认，见 Decided）：「切换到 4K/2K」指 single-display 拓扑（仅点亮那一台）；显示器身份按分辨率匹配（3840×2160 ≈ 4K，2560×1440 ≈ 2K）；成功切换静默、仅失败报错。

## Architecture Decisions

- **单二进制、无主窗口**：`#![windows_subsystem = "windows"]` 去掉控制台窗口；`cargo build --release` 产出单 exe，不带安装程序，图标用 embed-resource 打入。
- **显示切换用 CCD API，不用 displayswitch.exe**：`displayswitch.exe /internal|/external|/extend` 无法指定“哪一台是 4K”，只能切 internal/external。必须用 `QueryDisplayConfig` 枚举路径、`SetDisplayConfig` 定制拓扑：扩展用 `SDC_TOPOLOGY_EXTEND`，单屏用自定义 path（仅目标路径 ACTIVE）或经 spike 验证的 topology 映射。Rationale：这是唯一能按分辨率选中指定显示器的系统级做法。
- **快捷键直调 Win32 RegisterHotKey**：不引入 global-hotkey/winit 事件循环，复用同一 GetMessage 消息泵同时处理热键与托盘菜单事件，减少线程与依赖。Rationale：托盘 crate（tray-icon）的菜单事件可用 channel  poll，与 GetMessage 循环同线程共存，依赖面最小。
- **托盘与热键共享同一 `switch_to(mode)` 入口**：`DisplayMode::{Only4K, Only2K, Extend}` 是唯一分发点，热键 ID 与菜单 ID 都映射到它。Rationale：保证“按热键”和“点菜单”行为一致，测试只需覆盖该入口。
- **开机自启走 HKCU Run 键**：`HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run\DisplaySwitcher = "<exe路径>"`，无需管理员权限。Rationale：单文件绿色工具最简单的自启方式；托盘菜单勾选状态启动时读注册表回显。
- **失败反馈用托盘气球/MessageBox**：显示切换失败时弹气球或 MessageBox，而不是静默失败。Rationale：SetDisplayConfig 在不同显卡/坞站上行为有差异，用户必须可见。

## Dependency Graph

```
工程脚手架 (Cargo + windows_subsystem + windows/tray-icon 依赖)
    │
    ├── 显示核心 display.rs（枚举 + Extend 切换）── spike 验证 CCD 行为
    │       │
    │       ├── 单屏切换（4K-only / 2K-only，分辨率匹配选中目标路径）
    │       │
    │       ├── 快捷键 hotkey.rs（RegisterHotKey + GetMessage 分发 → switch_to）
    │       │
    │       └── 托盘 tray.rs（菜单 → 同一 switch_to）
    │               │
    │               └── 自启 autostart.rs（HKCU Run 读写 + 菜单勾选回显）
    │                       │
    │                       └── 打包（图标 + release 单 exe + 自测）
```

实现顺序沿依赖自底向上，但按垂直切片交付：每个切片都是一条完整可用路径（触发 → switch_to → 显示生效）。

## Task List

### Phase 1: 地基 + 第一条可用路径（热键切扩展）

- [ ] Task 1: 工程脚手架与后台常驻
- [ ] Task 2: 显示枚举 + 扩展双屏切换（CCD spike 含在内）

### Checkpoint: 地基

- [ ] `cargo build` 通过，无控制台窗口弹出，后台进程可驻留
- [ ] 在双屏真机上能切到扩展模式（手动触发验证）
- [ ] 人工确认继续（CCD 行为是否符合预期）

### Phase 2: 核心切换能力

- [ ] Task 3: 全局快捷键注册与分发（三组热键 → switch_to）
- [ ] Task 4: 单屏切换 4K-only / 2K-only（分辨率匹配 + 自定义拓扑）

### Checkpoint: 核心能力

- [ ] 三组热键在真机上逐一验证通过（含冲突失败时的可见报错）
- [ ] 仅 4K / 仅 2K / 扩展 三态互相切换无残留黑屏超过 ~3 秒
- [ ] 人工确认继续

### Phase 3: 托盘与系统集成

- [ ] Task 5: 托盘图标 + 右键菜单（镜像三个动作）
- [ ] Task 6: 开机自启勾选 + 退出
- [ ] Task 7: 单文件 release 打包 + 图标 + 自测收尾

### Checkpoint: 完成

- [ ] `cargo build --release` 单 exe，在干净 Windows 上双击即驻托盘
- [ ] 菜单点击与热键行为一致；自启勾选重启后生效；退出彻底结束进程
- [ ] 所有验收标准达成，送人终审

## Risks and Mitigations

| Risk | Impact | Mitigation |
|------|--------|------------|
| SetDisplayConfig 自定义单屏拓扑在不同显卡/扩展坞上行为不一致 | High | Task 2 先做 spike：在目标机器上枚举打印所有 path/mode，确认目标路径选择逻辑；失败路径弹可见报错，不静默 |
| Ctrl+Shift+Z/X/C 与其他软件（IDE 重做、输入法等）冲突，RegisterHotKey 返回失败 | Med | 注册失败时托盘气球 + MessageBox 明示哪个热键被占用；V1 不做自定义热键，记为后续项 |
| 托盘消息循环与热键 GetMessage 循环抢线程 | Med | 单线程单 GetMessage 泵，菜单事件用 channel 非阻塞 poll；Task 3/5 联调验证 |
| 按分辨率识别显示器脆弱（缩放/DPI、两台同分辨率、显示器更换） | Med | 匹配函数做纯函数可单测；找不到目标时报错不切屏；V1 写死 3840×2160/2560×1440，可后续加配置文件 |
| 无真机 CI 覆盖不了显示切换 | Low | 显示切换只做真机手动验收；单测只覆盖纯逻辑（分辨率匹配、自启路径拼接） |

## Decided（2026-09-04 用户已确认）

- 「切换到 4K/2K」= 仅点亮对应那一台（single 拓扑）。已确认。
- 按分辨率写死匹配（4K=3840×2160，2K=2560×1440）。已确认。
- 单文件 exe + 图标即可，不需要安装程序/数字签名。已确认。
- 切换成功静默无通知；仅失败时弹可见报错。已确认。
- 快捷键冲突处理已确认：V1 只报错不改键——启动时弹框明示哪个组合被占用，不提供改键界面。

## Open Questions

（2026-09-04 已全部确认，无遗留。详见 SPEC.md。）

## Parallelization Opportunities

- 本计划基本串行（同一单文件 Rust 进程，共享 display.rs 入口）。唯一可并行的是 Task 7 的图标/文档准备与 Task 5/6 联调，但收益小，建议单人串行做完。
