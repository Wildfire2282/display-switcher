# display-switcher 维护规则

入口：`src/lib.rs`（分层、不变量、行为）。本文件只写过程约束与红线，不复述代码、README 或 crate 文档已有的内容。改本文件：只留稳定约束；会漂移的事实指向源头。

## 红线

- Win32 只许在 `platform/`：`ui`/`domain`/`app` 不得出现 `windows::`（门禁锁定）。CCD 调用只在 `platform/ccd.rs`。
- 不扩大 `windows` crate 的 feature 集合（门禁锁定）；加依赖前跑 `scripts/package.ps1` 看体积，上限 819,200 字节。
- 不新建 `docs/`、SPEC 文档树；新规范写进 crate 文档（`src/lib.rs`）。
- 托盘 tooltip 是本工具的反馈通道（与 audio-switcher 的浮层不同），保留单行预算；状态文本只能来自 `ui::tooltip`。
- 删代码删干净：不留 `_` 变量、兼容 shim、`// removed`。
- crate 是 Windows-only：依赖 target-gate，不加非 Windows stub。
- `master` 禁止 force push 与删除分支。

## 注释

判据：删掉它，读者会不会写出错误的改动？改行为必须在同一次改动里改注释。`// SAFETY:` 对每个 `unsafe` 块必填。

## 验证

| 时机 | 命令 |
|---|---|
| 日常迭代 | `pwsh scripts/smoke.ps1 -Fast`，单测过滤加 `-TestFilter <片段>` |
| 提交 | `.githooks/pre-commit` 自动跑快速档 |
| 宣称完成／推送 | `pwsh scripts/smoke.ps1 -GateOnly` 与 `pwsh scripts/package.ps1` |

- `tests/architecture.rs` 是门禁：分层、feature 集合、内联测试 ≤50 行、源文件 ≤800 生产行、本文件 ≤4096 字节、发布描述格式。违反改代码，不改测试。
- `#[ignore]` 测试动真机（注册表/显示拓扑）：单独显式执行，门禁不跑。
- 排查看日志文件 `%LOCALAPPDATA%\DisplaySwitcher\logs\display-switcher.log`（文件级 DEBUG、超 1MiB 启动轮转）；不要插临时日志。

## 变更流程

- commit 英文、一行一事；版本号单独 commit，`Cargo.toml`/`Cargo.lock` 同步。
- 行为变了同时改 `README.md`（面向终端用户：获取、用法、文件位置；构建/门禁不进 README）。
- 只在明确要求时提交或推送；推送后确认远端同步。

## 打包与发布

- `dist/` 只留当前发布件 `display-switcher-v<版本>-x64.exe` + 同名 `.sha256`；打包前先停残留实例。
- 发布描述放 `.github/release-notes/<tag>.md`：中文小节在前、英文镜像对应，不写哈希（体积可写现状数字）。
- CI 负责打包发布：推 `v*` tag 或手动 dispatch；`release` 依赖 `gate`，门禁不过不发布。
- 本机启用门禁：`git config core.hooksPath .githooks`（每 clone 一次）。
