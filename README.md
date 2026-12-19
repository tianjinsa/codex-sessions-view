# Codex Session Ledger

用 Rust 和 [CPUI](https://github.com/DEEIX-AI/cpui) 编写的 Windows 桌面用量查看器。离线读取 Codex 会话 JSONL，按本地模型价格估算支出。程序不会上传日志，也不会联网更新价格。

![Rust 版费用总览，使用模拟数据](docs/overview.png)

## 运行

从 [Releases](https://github.com/tianjinsa/codex-sessions-view/releases) 选择带有 `codex-sessions-view-windows-x64.zip` 的版本，解压后双击 `codex-sessions-view.exe`。便携包内已包含价格配置，运行时无需安装 Rust、Python 或 Qt。升级前请备份自己的 `prices.json`，解压到新目录后可沿用旧配置。

默认读取 `%USERPROFILE%\.codex\sessions`。如果设置了 `CODEX_HOME`，则读取该目录下的 `sessions`。可将单个 JSONL 文件或目录拖入窗口，也可在「本地数据源」选择文件、选择目录或粘贴路径。选择 Codex 主目录时会优先限定到 `sessions`，避免读取同目录下的其他 JSONL。

### 命令行

```powershell
.\codex-sessions-view.exe --sessions "D:\logs\sessions" --config "D:\configs\prices.json"
```

`--sessions` 和 `--config` 都可以省略。加上 `--export` 可在不打开窗口的情况下将全部识别到的会话写入 CSV。在 PowerShell 中用 `Start-Process` 等待图形程序退出，并检查退出码。

```powershell
$job = Start-Process -FilePath .\codex-sessions-view.exe -WindowStyle Hidden -Wait -PassThru -ArgumentList '--sessions "D:\logs\sessions" --export "D:\logs\usage.csv"'
$job.ExitCode
```

导出目标需要以 `.csv` 结尾。已有的同名文件会被替换。CSV 采用带 BOM 的 UTF-8 编码，保留原版的 21 列。会话 ID、路径和智能体名称属于本地信息，分享前请检查。

## 浏览与核对

- **费用总览**显示已定价费用、调用量、Token 总量、缓存命中率和构成。每日趋势取最近 14 个活跃日，可切换费用、Tokens 和调用次数。点击柱形查看当日会话。
- **会话明细**支持按提问、补充消息、委派内容、会话 ID、父会话 ID、智能体名称、路径或模型搜索。可按主会话、子智能体、模型和时间范围筛选。点击表头排序，双击行或选中后按 Enter 打开明细。
- **模型统计和每日统计**支持按列排序和双击查看相关会话。宽窗口的费用条以该表最高已定价费用为基准，命中率条以 100% 为基准。
- **任务轮次**显示状态、开始与完成时间、耗时及费用。打开任务可查看和复制提问、补充消息、委派消息及最终回复，保留换行。会话和任务均可查看费用构成、模型拆分及来源信息。
- **模型价格设置**支持新增、修改、删除和重新读取规则。保存时先写入同目录临时文件，再替换配置并重算视图。读取已有配置失败时不会覆盖原文件。
- **扫描详情**显示识别、跳过、无用量和异常数量，并列出文件和出错行号。可取消扫描，取消或读取失败时保留上次成功的结果。

日期按本机时区计算。日期和模型筛选逐次应用于 API 调用，跨日或跨模型会话只计入当前范围的用量。会话、任务、图表和界面导出的 CSV 共用相同的筛选条件。点击筛选栏右侧的重置按钮即可恢复全部会话。

| 快捷键 | 操作 |
| --- | --- |
| Ctrl+F | 聚焦搜索框 |
| Ctrl+O | 选择会话目录并扫描 |
| Ctrl+Shift+O | 选择单个 JSONL 文件并扫描 |
| F5 | 重新扫描 |
| Ctrl+, | 打开模型价格设置 |
| Esc | 从任务返回会话，或从会话返回列表 |

## 统计规则

### 命令安全审查

自动忽略模型标识为 `codex-auto-review` 的命令安全审查调用。它们不计入费用、API 调用、Tokens、未定价提示、模型筛选或 CSV。纯审查日志会列在扫描详情的跳过项中。普通模型执行的代码审查，以及文本中提到 review 的任务，照常统计。

解析时先对累计快照做差分并配对新旧格式，再排除安全审查调用，以免其用量被算到下一次请求。

### 请求与任务

1. 优先使用 `token_usage_record.payload.usage`，按 `response_id` 去重。`turn_token_usage` 和 `thread_token_usage` 是累计快照。
2. 旧日志优先取 `event_msg.payload.info.last_token_usage`。只有 `total_token_usage` 时按相邻累计值做差，输入或输出累计值回退时重新建立基线。
3. 新旧格式混合时，每条现代记录最多配对一次旧事件。保留独立的同量请求，忽略已配对快照的重复回显。
4. 主会话从用户提问开始计一轮。同一轮的补充消息、工具续跑和纯内部轮次会合并。中断和未正常收尾的任务仍会保留。子智能体按日志中的委派与执行边界归组。
5. 未限定日期和模型时，保留已有提问但尚无用量的任务。只有会话元数据的文件显示为零轮任务。

### 费用与缓存

```text
非缓存输入 = max(0, 输入 − 缓存输入)
估算费用 = (非缓存输入 × input + 缓存输入 × cached_input + 输出 × output) ÷ 1,000,000
缓存命中率 = 缓存输入 ÷ 输入
```

单价按每百万 Tokens 计算。思考 Tokens 已包含在输出中，悬停输出可查看数量与占比。`cache_write_input_tokens` 不参与费用计算。输入为零时命中率显示为「—」。

悬停命中率可查看保守与乐观两种参照。前者使用上次输入，后者包含上次输出，两者不超过本次输入。首次请求取实际命中数，压缩后首个请求只作为新的比较基线。额外失效只计命中数低于上次的下降部分，不跨会话比较。

**估算费用仅包含已配置单价的模型，不能代替实际账单。** 未定价用量会单独标记。更新货币符号和名称不会换算已有单价。

### 价格配置

默认读取 EXE 同目录的 `prices.json`。直接从项目的 `target\debug` 或 `target\release` 运行时，若该目录没有配置，则读取仓库根目录的配置。可用 `--config` 指定其他文件。

```json
{
  "currency": "USD",
  "currency_symbol": "$",
  "models": {
    "example-model": {
      "input": "2",
      "cached_input": "0.1",
      "output": "10",
      "note": "示例单价"
    },
    "example-*": {
      "input": 1,
      "cached_input": 0.1,
      "output": 5
    }
  }
}
```

支持非负十进制数字及数字字符串。模型名优先精确匹配，通配规则只允许一个末尾星号，多个匹配时取最长前缀。星号至少匹配一个字符。以上面第一条为例，输入 22,767、缓存输入 14,720、输出 707 时，估算费用为 0.024636。

## 从源码构建

使用 Windows x64、Rust stable MSVC 工具链和 Visual Studio C++ 生成工具。首次构建需下载 Cargo 依赖。要从源码构建并启动 Release 版本，运行下面的第一条命令。

```powershell
cargo run --locked --release
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

`tests/fixtures/parser.json` 是从旧版测试提取的 31 份模拟输入和预期输出。`cpui-test` 在无窗口环境中验证导航、筛选、排序、日期下钻、任务详情、改价重算与紧凑布局。手动生成演示截图可运行 `cargo test --bin codex-sessions-view previews -- --ignored`，图片写入 `target`。

本地生成便携包需要 PowerShell 7。以下命令会验证解压后的程序可以读取模拟日志、排除命令审查调用并导出 CSV。

```powershell
cargo build --release --locked
pwsh -File .\scripts\package.ps1
```

## GitHub Actions

[Windows build and release](.github/workflows/windows.yml) 在分支推送、拉取请求和手动运行时检查格式、运行 Clippy 和测试、构建 Windows x64 程序并上传 `windows-x64` 构件。便携 ZIP 只含 `codex-sessions-view.exe` 和 `prices.json`；SHA-256 校验文件和第三方许可说明单独提供。

推送版本标签会在构建通过后校验同一份 ZIP，使用 GitHub 自带的 `GITHUB_TOKEN` 创建 Release 并附上便携 ZIP、校验文件和第三方许可说明。支持 `v0.2`、`v0.2.0` 以及 `v0.2.0-rc.1` 等格式，带连字符的标签标为预发布。普通推送、PR 和手动构建不会创建 Release。仅发布任务拥有写入仓库内容的权限。

## 代码结构

| 路径 | 职责 |
| --- | --- |
| `src/main.rs` | 桌面入口、命令行参数、无窗口导出 |
| `src/parse.rs`、`src/parse/turns.rs` | 事件识别、差分与去重、审查排除、轮次归组 |
| `src/ledger.rs`、`src/summary.rs` | 数据模型、筛选、费用与缓存统计、CSV |
| `src/prices.rs`、`prices.json` | 单价规则、配置校验与原子保存 |
| `src/scan.rs`、`src/ui/worker.rs` | 文件发现、可取消的后台扫描 |
| `src/ui/` | CPUI 导航、图表、虚拟表格、详情和设置 |
| `scripts/package.ps1` | Windows 便携打包与解压验证 |
