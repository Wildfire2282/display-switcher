# display-switcher

Windows 单文件后台工具：在 4K 单屏 / 2K 单屏 / 扩展双屏之间一键切换。无主窗口，只有托盘图标。

## 快捷键

| 快捷键 | 动作 |
|--------|------|
| Ctrl+Shift+Z | 仅点亮 4K 显示器（3840×2160） |
| Ctrl+Shift+X | 仅点亮 2K 显示器（2560×1440） |
| Ctrl+Shift+C | 扩展双屏，两台都亮 |

切换成功静默无打扰；失败才弹框说明原因。

## 托盘菜单

右键托盘图标：三个切换项（含快捷键提示）＋开机自启（勾选）＋退出。左键不弹菜单。

## 使用

1. 双击 `display-switcher.exe` 即驻留托盘（无窗口弹出）。
2. 需要开机自启：右键托盘 → 勾选“开机自启”（写入 `HKCU\...\Run\DisplaySwitcher`，无需管理员权限）。
3. 退出：右键托盘 → 退出（注销热键，进程彻底结束）。

## 热键冲突排查

- 启动时若弹“全局快捷键 Ctrl+Shift+× 注册失败，可能被其他软件占用”：说明该组合已被占用（如 IDE、输入法、截图工具），对应切换不生效，其余热键与托盘菜单照常可用。
- 处理：在占用方软件里改掉或关闭其热键后，重启本工具。V1 不提供自定义热键。

## 自测清单（真机）

- [ ] 双击 exe：无窗口、托盘出现显示器图标、任务管理器有进程
- [ ] Ctrl+Shift+Z：仅 4K 亮；Ctrl+Shift+X：仅 2K 亮；Ctrl+Shift+C：扩展双亮
- [ ] 三态互切：单次黑屏恢复约 3 秒内，无残留黑屏
- [ ] 托盘三个切换项：与热键效果一致
- [ ] 开机自启：勾选 → 注册表 `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run\DisplaySwitcher` 存在 → 重启电脑后自启；取消勾选 → 键删除
- [ ] 退出：进程消失、热键失效
- [ ] 找不到对应分辨率显示器：弹错且当前显示不变

## 开发

```powershell
cargo test                 # 单测（纯逻辑：分辨率匹配、自启命令、热键/菜单映射）
cargo build                # 调试构建
cargo build --release      # 交付物：单文件 exe（约 400KB）
cargo clippy -- -D warnings
cargo fmt --check
```

技术说明：显示切换走 Win32 CCD API（`QueryDisplayConfig` 枚举 + `SetDisplayConfig` 下发拓扑），不用 `displayswitch.exe`（它选不出“哪一台是 4K”）。单屏切换按分辨率匹配目标显示器（4K=3840×2160，2K=2560×1440）。
