# Spec: display-switcher（Windows 显示器快捷切换工具）

## Objective

为 Windows 多显示器用户提供一个 Rust 单文件后台工具，自动枚举接入的所有物理显示器，通过全局快捷键或托盘右键菜单在一键单屏点亮与扩展多屏之间快速切换，无主窗口、支持高分屏原生清晰度、开机可自启。

目标用户：日常在单屏专注 / 扩展多屏之间高频切换的 Windows 桌面用户。

用户故事：

- 作为用户，我按 Ctrl+Shift+Z，仅第 1 台显示器点亮，其余屏幕熄灭，以便专注工作；若已在该屏幕则 0ms 静默返回，不重复闪屏黑屏。
- 作为用户，我按 Ctrl+Shift+X，仅第 2 台显示器点亮，其余屏幕熄灭。
- 作为用户，我按 Ctrl+Shift+C，所有显示器进入扩展多屏模式。
- 作为用户，我右键托盘图标，能看到当前接入的所有物理显示器（带设备型号名、原生分辨率与刷新率），并能互斥单选切换。
- 作为用户，我在 4K/2K 等不同 DPI 缩放屏幕下使用，托盘图标与菜单点对点清晰锐利。
- 作为用户，我可在托盘菜单勾选开机自启，重启后工具自动驻留；点退出则彻底结束进程。

成功外观：双击 exe 即驻托盘、无窗口弹出；快捷键与菜单项行为一致且物理绑定恒定；切换成功静默无打扰，失败才置顶弹窗报错。
## Tech Stack

- 语言：Rust（stable，单二进制 crate）
- Windows API：`windows` crate（RegisterHotKey / GetMessage 消息循环 / QueryDisplayConfig + SetDisplayConfig CCD 显示拓扑）
- 托盘：`tray-icon` crate（图标 + 右键菜单，菜单事件经 channel 在 GetMessage 循环中 poll）
- 开机自启：`winreg` crate，读写 `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run\DisplaySwitcher`
- 图标打包：`embed-resource`（build.rs 打入 exe 图标）
- 无安装程序、无数字签名、无其他运行时依赖，`cargo build --release` 产出单 exe。

关键技术决策：不用 `displayswitch.exe`（只能切 internal/external/extend，选不出“哪一台是 4K”），必须用 CCD API 按分辨率选中目标路径；热键与托盘共享同一 `switch_to(DisplayMode)` 入口。

## Commands

```powershell
cargo build              # 调试构建
cargo build --release    # 单文件 release exe（交付物）
cargo test               # 全部单测（分辨率匹配、自启路径拼接等纯逻辑）
cargo clippy -- -D warnings  # 裁剪检查，合入前必须干净
cargo fmt --check        # 格式检查
```

开发验证需在 Windows 双屏真机上进行（CCD 显示切换无法用 CI 覆盖）。

## Project Structure

```
display-switcher/
  SPEC.md            → 本规格（架构与设计真相源）
  Cargo.toml         → 依赖与 release profile 优化
  build.rs           → embed-resource 打入多尺寸高清图标与 DPI Manifest
  assets/
    icon.ico         → 16/24/32/48 四级 Multi-DPI 图标
    app.manifest     → PerMonitorV2 高分屏感知清单
    app.rc           → 资源脚本
  src/
    main.rs          → PerMonitorV2 初始化 + 单实例 Mutex + GetMessage 消息泵 + 硬件事件监听
    display.rs       → 物理显示器枚举 + 稳定硬件排序 + switch_to_single/extend CCD 调用
    hotkey.rs        → RegisterHotKey 注册与热键 ID 分发
    tray.rs          → 托盘图标 + 动态互斥菜单（自适应显示器列表 + 实时 Tooltip）
    autostart.rs     → HKCU Run 读写 + 勾选状态回显
    dialog.rs        → 置顶前台 Win32 MessageBoxW 封装
  tools/
    gen_icon.rs      → Multi-DPI ICO 生成脚本
  README.md          → 功能特性 + 快捷键表 + 自启说明 + 冲突排查
```
## Code Style

Rust 2024，`cargo fmt` 默认风格，`clippy -D warnings` 干净。错误一律显式传播、可展示给用户，CCD/热键失败禁止静默吞错。

```rust
/// 物理接入的显示器信息
pub struct ConnectedMonitor {
    pub adapter_low: u32,
    pub target_id: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub is_active: bool,
}

pub fn enumerate_monitors() -> Result<Vec<ConnectedMonitor>>;
pub fn switch_to_single(target_id: u32) -> Result<()>;
pub fn switch_to_extend() -> Result<()>;
```

命名：模块全小写（display/hotkey/tray/autostart），类型 UpperCamelCase，函数 snake_case，常量 SCREAMING_SNAKE_CASE。中文注释仅解释“为什么”（如 CCD 选路原因），不复述代码行为。

## Testing Strategy

- 框架：`cargo test` 内置单测，无额外框架。
- 单测覆盖纯逻辑：分辨率匹配函数（命中 4K/命中 2K/找不到/多候选）、自启注册表路径拼接、热键 ID→DisplayMode 映射。目标：纯函数 100%。
- 显示切换（SetDisplayConfig）与热键注册只做真机手动验收：三态互切、单次黑屏恢复约 3 秒内、菜单与热键一致性、自启重启生效、退出无残留。
- 合入前门槛：`cargo test` 全过 + `cargo clippy -- -D warnings` 干净 + `cargo fmt --check` 通过。

## Boundaries

- Always（总是做）：失败必须可见报错（MessageBox/气球），禁止静默切屏失败；找不到目标分辨率显示器时报错且不改变当前显示状态；热键注册失败时明示哪个组合被占用；`switch_to` 是唯一切换入口，新增触发方式必须复用它。
- Ask first（先问再做）：新增依赖 crate；改动热键组合或显示器匹配规则（当前写死三组热键 + 两个分辨率）；触碰安装程序/签名/管理员权限相关方案；改动 HKCU 之外的注册表位置。
- Never（绝不做）：提交 secrets 或签名私钥；静默吞掉 CCD/RegisterHotKey 错误；为单屏切换调用 `displayswitch.exe`（选不出目标显示器）；添加主窗口或常驻通知（成功路径必须静默）；覆盖 `tasks/plan.md` / `tasks/todo.md` 中未完成的他人任务。

## Success Criteria

- [ ] `cargo build --release` 产出单 exe，体积 ≤ 400KB，无控制台窗口，双击即驻托盘。
- [ ] Ctrl+Shift+Z → 仅第 1 台屏幕亮；Ctrl+Shift+X → 仅第 2 台屏幕亮；Ctrl+Shift+C → 扩展多屏亮。
- [ ] 托盘右键菜单自动枚举接入屏幕，当前激活状态唯一互斥勾选。
- [ ] 自启勾选写入 HKCU Run 并在重启后生效；取消则删除；启动时勾选状态与注册表一致。
- [ ] 退出后进程彻底结束，热键失效，任务管理器无残留。
- [ ] 成功切换静默；任何失败（找不到显示器/热键被占/CCD 失败）都有明确可见报错。
- [ ] `cargo test` 全过，`clippy -D warnings` 干净。

## Open Questions

（2026-09-04 已全部确认，无遗留。）

1. “切换到 4K/2K”= 仅点亮对应单屏（single 拓扑）→ 已确认是。
2. 按分辨率写死匹配（3840×2160 / 2560×1440）→ 已确认是。
3. 热键冲突 V1 只报错不改键（启动时明示哪个组合被占用，不提供改键界面）→ 已确认接受。
4. 单文件 exe + 图标，无安装程序/签名 → 已确认是。
5. 切换成功静默，仅失败报错 → 已确认。
