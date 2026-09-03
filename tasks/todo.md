# display-switcher — Task List

> 垂直切片：每条任务都是一条完整可用路径。按顺序执行，通过检查点后再进入下一阶段。

## Phase 1: 地基 + 第一条可用路径

## Task 1: 工程脚手架与后台常驻

**Description:** 新建 Rust 二进制工程，配好 Windows 后台常驻基础：`#![windows_subsystem = "windows"]`（无控制台窗口）、`windows` crate（Win32 热键/显示/托盘消息循环）、`tray-icon`（托盘）、`winreg`（自启注册表）；`main.rs` 先跑通最小消息循环常驻，后续任务往里挂能力。

**Acceptance criteria:**
- [x] `cargo build` 在 Windows 上通过
- [ ] 运行 exe 无控制台窗口弹出，进程常驻，后台可结束（需真机手动验证）
- [x] 三个依赖在 Cargo.toml 就绪（windows、tray-icon、winreg）

**Verification:**
- [x] Tests pass: `cargo test`（初始为空，通过即可）
- [x] Build succeeds: `cargo build`
- [ ] Manual check: 双击 exe，无窗口、进程在任务管理器可见、可手动结束

**Dependencies:** None

**Files likely touched:**
- `Cargo.toml`
- `src/main.rs`

**Estimated scope:** Small: 1-2 files

## Task 2: 显示枚举 + 扩展双屏切换（含 CCD spike）

**Description:** 实现 `display.rs`：用 `QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS)` 枚举当前路径并打印（spike 先验证），提供 `switch_to(DisplayMode::Extend)`（`SetDisplayConfig(SDC_TOPOLOGY_EXTEND | SDC_APPLY)`），失败返回可展示的错误。这是第一条端到端路径：触发 → CCD → 双屏扩展生效。

**Acceptance criteria:**
- [x] 能枚举并打印当前活动显示路径（含分辨率信息）（`active_paths` 返回 adapter/target_id/resolution，需真机打印验证）
- [ ] 调用 switch_to(Extend) 后双屏进入扩展模式（需真机手动验证）
- [x] CCD 调用失败时返回结构化错误（调用方能弹给用户看，不静默）（`DisplayError::QueryFailed/ApplyFailed/NoTargetDisplay`）

**Verification:**
- [x] Tests pass: `cargo test`（3 passed：入口可调用、枚举可调用、错误可展示）
- [x] Build succeeds: `cargo build`（clippy 无实质 lint，`cargo fmt --check` 通过）
- [ ] Manual check: 在双屏真机上运行 spike/临时入口，确认能切到扩展模式

**Dependencies:** Task 1

**Files likely touched:**
- `src/display.rs`
- `src/main.rs`

**Estimated scope:** Small: 1-2 files

## Checkpoint: 地基

- [ ] `cargo build` 通过，无控制台窗口，后台可驻留
- [ ] 真机上已验证能切到扩展模式
- [ ] 人工确认继续（CCD 行为符合预期后再做单屏拓扑）

## Phase 2: 核心切换能力

## Task 3: 全局快捷键注册与分发

**Description:** 实现 `hotkey.rs`：`RegisterHotKey` 注册 Ctrl+Shift+Z（ID→Only4K）、Ctrl+Shift+X（ID→Only2K）、Ctrl+Shift+C（ID→Extend），与托盘共用同一 `GetMessage` 循环分发到 `switch_to`；任一注册失败（被占用）立即弹可见报错说明哪个热键失败。

**Acceptance criteria:**
- [ ] 三组热键注册成功（未被占用时）（需真机手动验证）
- [x] 按下热键触发对应 `switch_to`（WM_HOTKEY → mode_for_hotkey → switch_to 分发已接通；Only4K/Only2K 当前返回占位错误并弹框，Task 4 实现真正切换）
- [x] 热键被占用时用户能看到明确报错（哪个组合失败），程序不崩溃（`register_all` 失败回滚 + MessageBox 明示组合，进程继续常驻）

**Verification:**
- [x] Tests pass: `cargo test`（5 passed：热键 ID→DisplayMode 映射、组合文案）
- [x] Build succeeds: `cargo build`（clippy 0 实质 lint，`cargo fmt --check` 通过）
- [ ] Manual check: 真机上逐一按三组热键，观察对应动作/报错（留待最终统一验证）

**Dependencies:** Task 2

**Files likely touched:**
- `src/hotkey.rs`
- `src/main.rs`

**Estimated scope:** Small: 1-2 files

## Task 4: 单屏切换 4K-only / 2K-only（分辨率匹配 + 自定义拓扑）

**Description:** 在 `display.rs` 补全 `switch_to(Only4K/Only2K)`：用 `QDC_ALL_PATHS` 枚举全部路径，按目标分辨率（4K=3840×2160，2K=2560×1440）选中目标路径，以自定义 path 数组（仅目标 ACTIVE）调用 `SetDisplayConfig`；找不到目标时报错不切屏；分辨率匹配抽成纯函数并加单测。

**Acceptance criteria:**
- [ ] Ctrl+Shift+Z 后仅 4K 显示器点亮；Ctrl+Shift+X 后仅 2K 点亮（需真机手动验证，留待最终统一验证）
- [x] 找不到对应分辨率显示器时弹错且不改变当前显示状态（`match_target` 返回 None → `NoTargetDisplay`，`SetDisplayConfig` 不被调用）
- [x] 分辨率匹配纯函数有单测覆盖（含找不到、多个候选场景）（`match_target_picks_path_with_target_resolution` / `match_target_returns_none_when_missing`）

**Verification:**
- [x] Tests pass: `cargo test`（7 passed，含新增匹配单测）
- [x] Build succeeds: `cargo build`（clippy 0 实质 lint，`cargo fmt --check` 通过）
- [ ] Manual check: 三态（仅4K / 仅2K / 扩展）互相切换，单次切换黑屏恢复约 3 秒内（留待最终统一验证）

**Dependencies:** Task 3

**Files likely touched:**
- `src/display.rs`
- `src/main.rs`

**Estimated scope:** Medium: 2-3 files（含测试）

## Checkpoint: 核心能力

- [ ] 三组热键真机逐一验证通过
- [ ] 三态互切无长时间黑屏残留
- [ ] 人工确认继续（再进托盘与系统集成）

## Phase 3: 托盘与系统集成

## Task 5: 托盘图标 + 右键菜单

**Description:** 实现 `tray.rs`：托盘图标 + 右键菜单五项——“切换到 4K 显示器 (Ctrl+Shift+Z)”“切换到 2K 显示器 (Ctrl+Shift+X)”“扩展双屏 (Ctrl+Shift+C)”、分隔线、“开机自启（勾选）”（Task 6 接线）、“退出”。菜单点击走与热键同一 `switch_to` 入口；菜单事件用 channel 在 GetMessage 循环中非阻塞 poll。

**Acceptance criteria:**
- [ ] 右键托盘出现五个菜单项，文案含对应快捷键提示（需真机手动验证，留待最终统一验证）
- [x] 点菜单项与按热键效果完全一致（同泵分发到同一 `switch_to` 入口：`mode_for_menu_id` ↔ `mode_for_hotkey`）
- [x] 左键/右键行为正常，无菜单卡死（与热键循环共存）（`with_menu_on_left_click(false)` 左键不弹菜单；菜单事件 `try_recv` 非阻塞 poll，不阻塞 GetMessage）

**Verification:**
- [x] Tests pass: `cargo test`（9 passed：菜单 ID→DisplayMode 映射、文案含快捷键提示）
- [x] Build succeeds: `cargo build`（clippy 0 实质 lint，`cargo fmt --check` 通过）
- [ ] Manual check: 逐项点菜单验证切换效果与热键一致（留待最终统一验证）

**Dependencies:** Task 4

**Files likely touched:**
- `src/tray.rs`
- `src/main.rs`

**Estimated scope:** Small: 1-2 files

## Task 6: 开机自启勾选 + 退出

**Description:** 实现 `autostart.rs`：`winreg` 读写 `HKCU\...\Run\DisplaySwitcher`，启动时读回显勾选状态，点菜单项切换 enable/disable 并即时更新勾选；“退出”项注销热键、移除托盘图标、彻底结束进程。

**Acceptance criteria:**
- [ ] 勾选后注册表 Run 键写入当前 exe 路径；取消后删除（需真机手动验证，留待最终统一验证）
- [ ] 重启程序勾选状态与注册表一致（启动时 `is_enabled` 回显 + 切换后 `set_autostart_checked` 即时更新；需真机验证）
- [ ] 点退出后进程彻底结束（任务管理器无残留），热键失效（`PostQuitMessage` 结束泵 + `unregister_all`；需真机验证）

**Verification:**
- [x] Tests pass: `cargo test`（11 passed：Run 键常量、自启命令引号包裹 exe 路径）
- [x] Build succeeds: `cargo build`（clippy 0 实质 lint，`cargo fmt --check` 通过）
- [ ] Manual check: 勾选→重启电脑→程序自启；退出→进程消失（留待最终统一验证）

**Dependencies:** Task 5

**Files likely touched:**
- `src/autostart.rs`
- `src/tray.rs`
- `src/main.rs`

**Estimated scope:** Medium: 3 files

## Task 7: 单文件 release 打包 + 图标 + 自测收尾

**Description:** 收尾：embed-resource 打入 exe 图标并同步托盘图标，`cargo build --release` 验证单文件体积与无依赖运行（目标机双击即驻托盘），全量跑一遍热键×菜单×自启×退出自测清单，补 README（使用说明 + 冲突排查）。

**Acceptance criteria:**
- [x] release 单 exe 体积合理（390KB，`target/release/display-switcher.exe` 一次构建通过）
- [ ] 在无 Rust 环境的 Windows 上双击即驻托盘（需真机验证，见下方统一自测）
- [x] exe 与托盘图标正确显示（exe 图标经 embed-resource 打入 ID 1；托盘经 `Icon::from_resource(1)` 复用，失败回退纯色位图；图标图案已渲染预览确认）
- [ ] 自测清单全过：3 热键 × 3 菜单项 × 自启开关 × 退出（需真机验证，见下方统一自测）
- [x] README 含快捷键表、开机自启说明、热键冲突排查（含真机自测清单）

**Verification:**
- [x] Tests pass: `cargo test`（11 passed）
- [x] Build succeeds: `cargo build --release`（零告警，clippy 0 实质 lint，`cargo fmt --check` 通过）
- [ ] Manual check: 按自测清单在目标机完整走一遍（留待你最终统一验证）

**Dependencies:** Task 6

**Files likely touched:**
- `build.rs`
- `Cargo.toml`
- `README.md`
- `assets/icon.ico`

**Estimated scope:** Small: 2-4 files（含资源）

## Checkpoint: 完成

- [ ] release 单 exe 在干净 Windows 上双击即驻托盘
- [ ] 菜单与热键行为一致；自启重启生效；退出无残留
- [ ] 所有验收标准达成，送人终审
