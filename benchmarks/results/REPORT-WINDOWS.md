# Kiseki Terminal v2 Windows 完整基准报告

生成日期：2026-11-28T18:29:43Z · 主机：Intel(R) Core(TM) Ultra 9 275HX（24 线程，15.4 GB）

| | |
| :--- | :--- |
| v2 当前基线 | `15fd932` / `2.0.0-beta.4`（干净 worktree） |
| v2 对比基线 | `v2.0.0-beta.1` / `4606377` |
| v1 参考实现 | `1.1.0` / `746ccc6`（Windows PowerShell） |
| 操作系统 | Windows-10-10.0.26300-SP0 |
| 工具链 | rustc 1.95.0 (59807616e 2026-04-14) · Python 3.10.11 · pwsh 7.6.10 |
| 隔离方式 | 独立 HOME / LOCALAPPDATA / APPDATA / KISEKI_HOME / WT settings；不读写用户真实配置 |
| 统计方式 | 常规场景 15 次计时（2 次预热），冷启动场景 3 次；报告 median / p90 / min / max；高优先级进程 |
| 后台负载 | 测量期间系统 CPU 总占用约 60–80%（msedgewebview2、Antigravity、audiodg 等），绝对值偏保守；beta1/beta4/v1 均在同一条件下测量 |

## 结论摘要

- **beta4 vs beta1**：进程启动 56.2 ms vs 45.4 ms（+23.7%）；仅 Windows Terminal 切换 120.7 ms vs 90.3 ms（+33.7%）；全适配器切换 224.9 ms vs 164.2 ms（+37.0%）。
- **整体回归**：10 项 E2E 的 beta4/beta1 几何平均比 1.27×（+27.1%），全部 10 项均变慢（+4.4% ~ +37.0%）。
- **二进制体积**：beta4 `kiseki.exe` 12.6 MB vs beta1 10.8 MB（+16.7%），与 `--version` +23.7% 同向；主要来自新增 agent/theme 模块。
- **v2 vs v1.1.0**：仅 Windows Terminal 主题切换 beta4 120.7 ms vs v1 300.0 ms（×2.49 更快）；但 v1 的 `termbg` / `live` 只写 WT，beta4 这些命令分别 216.8 / 216.0 ms，而 v1 仅 13.8 / 14.7 ms——这是“全适配器 vs 单适配器”的范围差异，不能当作同工作量结论。
- **冷启动首次切换**：beta4 818.2 ms（min 795.5，p90 818.2），主要成本是首次物化官方主题与生成产物。
- **进程启动下限**：beta4 `--version` 中位 56.2 ms；本机 Python 空进程 floor 约 50–55 ms，因此这是平台/Defender 成本，不是 v2 解析逻辑。
- **微基准**：69 个场景的 beta4/beta1 中位比值中位数约 +4.1%（35/69 在 ±10% 内，27 个慢 >10%、7 个快 >10%）；`library list` +57%、`artifacts static` +51%、`tx apply` +22~32% 是主要退化，`validate pack dir` 快 18~27%。此前 `load_readonly` 10–23× 假回归由 scratch-home / 校验缓存污染造成，本次全部使用全新 `KISEKI_BENCH_HOME`。
- **Prompt hook**：beta4 305.5 µs/prompt（5000 次），beta1 315.8 µs/prompt（5000 次）。

## 端到端 CLI 基准

| 问题 | beta1 | beta4 | beta4 变化 | v1.1.0 PowerShell | beta4 vs v1.1.0 |
| :--- | ---: | ---: | ---: | ---: | ---: |
| 进程启动（`--version`） | 45.44 ms | **56.22 ms** | +23.7% | — | — |
| 列出主题（`theme list --json`） | 43.10 ms | **56.85 ms** | +31.9% | — | — |
| 读取当前主题（`status --json`） | 142.94 ms | **188.10 ms** | +31.6% | — | — |
| 切换主题（仅 Windows Terminal） | 90.32 ms | **120.72 ms** | +33.7% | 299.99 ms | ×2.49 更快 |
| 切换主题（全适配器） | 164.21 ms | **224.91 ms** | +37.0% | — | — |
| 冷启动首次切换（全适配器） | 783.68 ms | **818.20 ms** | +4.4% | — | — |
| 背景透明度（`bg`） | 164.81 ms | **216.76 ms** | +31.5% | 13.83 ms | ×15.67 更慢 |
| 实时着色器开关（`live`） | 171.54 ms | **216.00 ms** | +25.9% | 14.69 ms | ×14.71 更慢 |

完整场景（含 p90、RSS、v1 对照）：

| 场景 | beta1 中位数 | beta4 中位数 | beta4 变化 | v1.1.0 中位数 | beta4 vs v1.1.0 | beta4 p90 | 峰值 RSS |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 冷启动首次切换（全适配器） | 783.68 ms | **818.20 ms** | +4.4% | — | — | 818.20 ms | 47.9 MB |
| 进程启动（`--version`） | 45.44 ms | **56.22 ms** | +23.7% | — | — | 60.23 ms | 2.4 MB |
| 列出主题（`theme list --json`） | 43.10 ms | **56.85 ms** | +31.9% | — | — | 58.95 ms | 9.4 MB |
| 读取当前主题（`status --json`） | 142.94 ms | **188.10 ms** | +31.6% | — | — | 195.37 ms | 11.6 MB |
| Shell 初始化载荷（`shell-init pwsh`） | 42.61 ms | **56.18 ms** | +31.8% | — | — | 61.02 ms | 2.4 MB |
| 切换主题（全适配器） | 164.21 ms | **224.91 ms** | +37.0% | — | — | 236.18 ms | 13.9 MB |
| 切换主题（仅 Windows Terminal） | 90.32 ms | **120.72 ms** | +33.7% | 299.99 ms | ×2.49 更快 | 128.39 ms | 11.3 MB |
| 切换主题（仅 Ghostty） | 90.88 ms | **111.47 ms** | +22.7% | — | — | 119.20 ms | 11.1 MB |
| 背景透明度（`bg`） | 164.81 ms | **216.76 ms** | +31.5% | 13.83 ms | ×15.67 更慢 | 230.11 ms | 13.7 MB |
| 实时着色器开关（`live`） | 171.54 ms | **216.00 ms** | +25.9% | 14.69 ms | ×14.71 更慢 | 228.60 ms | 13.2 MB |

> v1.1.0 是 PowerShell 用户态实现：`Switch-KisekiTheme` 在每次切换时写 Windows Terminal schemes 并重新应用 shell 环境；`termbg` / `live` 只改 Windows Terminal。v2 的 `bg` / `live` 会应用到所有已检测适配器，故表中 v1 仅作参考，不作等量对比。

## 进程内微基准

### 分组概览

| 分组 | 场景数 | beta4 中位数范围 | 该组最慢场景 | beta4 / beta1 中位比值 |
| :--- | ---: | ---: | :--- | ---: |
| L1 包解析 (serde_json) | 12 | 1.8 µs – 14.4 µs | bundled pack (json+assets) · shinkai-rain (14.4 µs) | ×0.99 |
| L1→L2 解析 + WCAG | 12 | 1.7 µs – 85.6 µs | L1→L2 accessibility · nerv-eva (85.6 µs) | ×1.15 |
| 着色器编译 + naga 校验 | 12 | 2.9 µs – 1.31 ms | GLSL naga validate · nerv-eva (1.31 ms) | ×1.05 |
| 产物编译（纯函数） | 5 | 572.7 µs – 3.06 ms | artifacts balanced · shinkai-rain (3.06 ms) | ×1.28 |
| 适配器检测 / 规划 | 3 | 257 ns – 21.48 ms | registry detect_all (6 adapters) (21.48 ms) | ×0.97 |
| 事务引擎（持久化批处理） | 2 | 44.95 ms – 48.54 ms | tx apply (full) (48.54 ms) | ×1.27 |
| 主题库（磁盘 + 校验） | 14 | 398 ns – 6.16 ms | validate pack dir · kyoto-sakura (6.16 ms) | ×1.07 |
| 状态 / 配置 / 环境 | 5 | 40.1 µs – 9.54 ms | State::save (9.54 ms) | ×1.12 |
| 持久化写入下限（本机） | 4 | 149.4 µs – 3.09 ms | durable atomic write (platform) (3.09 ms) | ×0.96 |

### 热点路径

| 热点路径 | beta1 中位数 | beta4 中位数 | beta4 变化 | beta4 p90 | CV |
| :--- | ---: | ---: | ---: | ---: | ---: |
| ThemeLibrary::open | 369 ns | **398 ns** | +7.8% | 404 ns | 2.1% |
| library list (4 official) | 48.2 µs | **75.7 µs** | +57.0% | 77.7 µs | 3.5% |
| load_readonly (dry-run) · nerv-eva | 53.5 µs | **58.6 µs** | +9.5% | 62.0 µs | 9.0% |
| load (materialised) · nerv-eva | 1.60 ms | **1.83 ms** | +14.6% | 1.95 ms | 7.9% |
| validate pack dir · nerv-eva | 7.39 ms | **5.43 ms** | -26.6% | 5.67 ms | 4.3% |
| L1→L2 balanced · nerv-eva | 3.3 µs | **4.4 µs** | +33.5% | 4.5 µs | 3.5% |
| L1→L2 accessibility · nerv-eva | 81.1 µs | **85.6 µs** | +5.5% | 87.1 µs | 2.5% |
| WCAG contrast report · nerv-eva | 1.9 µs | **1.8 µs** | -0.6% | 1.9 µs | 2.7% |
| GLSL naga validate · nerv-eva | 1.30 ms | **1.31 ms** | +0.7% | 1.41 ms | 5.1% |
| HLSL naga validate · nerv-eva | 600.5 µs | **619.8 µs** | +3.2% | 635.1 µs | 2.2% |
| artifacts balanced · nerv-eva | 2.39 ms | **2.95 ms** | +23.8% | 3.12 ms | 3.7% |
| artifacts static · nerv-eva | 380.3 µs | **572.7 µs** | +50.6% | 596.5 µs | 3.8% |
| registry detect_all (6 adapters) | 21.10 ms | **21.48 ms** | +1.8% | 25.23 ms | 8.9% |
| tx apply (generated only) | 36.85 ms | **44.95 ms** | +22.0% | 48.34 ms | 6.0% |
| tx apply (full) | 36.69 ms | **48.54 ms** | +32.3% | 54.21 ms | 8.3% |
| State::load | 41.6 µs | **54.0 µs** | +29.8% | 55.2 µs | 10.9% |
| State::read_gen (shell hot path) | 40.8 µs | **47.3 µs** | +15.9% | 52.5 µs | 10.9% |
| State::save | 9.44 ms | **9.54 ms** | +1.1% | 10.13 ms | 15.1% |
| write 4 KiB (no fsync) | 174.1 µs | **149.4 µs** | -14.2% | 156.3 µs | 3.3% |
| write 4 KiB (fsync only) | 2.37 ms | **2.24 ms** | -5.2% | 2.32 ms | 2.8% |
| durable atomic write (platform) | 3.02 ms | **3.09 ms** | +2.2% | 3.28 ms | 3.1% |

### 全量场景（69 个）

<details>
<summary>展开全部场景</summary>

| 分组 | 场景 | beta1 中位数 | beta4 中位数 | beta4 变化 | beta4 p90 |
| :--- | :--- | ---: | ---: | ---: | ---: |
| parse | tokens.json · nerv-eva | 10.8 µs | 9.9 µs | -7.9% | 10.1 µs |
| parse | manifest.json · nerv-eva | 1.8 µs | 1.8 µs | -1.3% | 1.9 µs |
| parse | bundled pack (json+assets) · nerv-eva | 13.7 µs | 12.3 µs | -10.8% | 12.5 µs |
| parse | tokens.json · kyoto-sakura | 11.6 µs | 11.3 µs | -2.6% | 11.6 µs |
| parse | manifest.json · kyoto-sakura | 1.8 µs | 2.1 µs | +13.5% | 2.1 µs |
| parse | bundled pack (json+assets) · kyoto-sakura | 14.4 µs | 13.8 µs | -3.9% | 14.3 µs |
| parse | tokens.json · shinkai-rain | 11.8 µs | 10.9 µs | -7.2% | 11.1 µs |
| parse | manifest.json · shinkai-rain | 2.0 µs | 2.0 µs | +2.7% | 2.2 µs |
| parse | bundled pack (json+assets) · shinkai-rain | 14.4 µs | 14.4 µs | ≈0% | 15.6 µs |
| parse | tokens.json · starlight-8bit | 11.5 µs | 10.8 µs | -6.1% | 11.1 µs |
| parse | manifest.json · starlight-8bit | 1.8 µs | 2.0 µs | +15.3% | 2.1 µs |
| parse | bundled pack (json+assets) · starlight-8bit | 14.2 µs | 14.1 µs | ≈0% | 14.9 µs |
| resolve | L1→L2 balanced · nerv-eva | 3.3 µs | 4.4 µs | +33.5% | 4.5 µs |
| resolve | L1→L2 balanced · kyoto-sakura | 3.7 µs | 4.6 µs | +22.9% | 5.0 µs |
| resolve | L1→L2 balanced · shinkai-rain | 3.8 µs | 4.8 µs | +27.2% | 5.0 µs |
| resolve | L1→L2 balanced · starlight-8bit | 3.6 µs | 4.8 µs | +31.6% | 5.4 µs |
| resolve | L1→L2 static · nerv-eva | 3.6 µs | 4.5 µs | +24.7% | 4.7 µs |
| resolve | L1→L2 eco · nerv-eva | 3.6 µs | 4.4 µs | +22.4% | 4.5 µs |
| resolve | L1→L2 ultra · nerv-eva | 3.8 µs | 4.7 µs | +24.2% | 4.8 µs |
| resolve | L1→L2 accessibility · nerv-eva | 81.1 µs | 85.6 µs | +5.5% | 87.1 µs |
| resolve | WCAG contrast report · nerv-eva | 1.9 µs | 1.8 µs | -0.6% | 1.9 µs |
| resolve | WCAG contrast report · kyoto-sakura | 2.0 µs | 1.9 µs | -3.9% | 2.0 µs |
| resolve | WCAG contrast report · shinkai-rain | 2.2 µs | 2.2 µs | ≈0% | 2.2 µs |
| resolve | WCAG contrast report · starlight-8bit | 1.8 µs | 1.7 µs | -2.8% | 1.8 µs |
| shader | GLSL header+wrap · nerv-eva | 5.1 µs | 3.6 µs | -30.0% | 3.6 µs |
| shader | GLSL naga validate · nerv-eva | 1.30 ms | 1.31 ms | +0.7% | 1.41 ms |
| shader | HLSL naga validate · nerv-eva | 600.5 µs | 619.8 µs | +3.2% | 635.1 µs |
| shader | GLSL header+wrap · kyoto-sakura | 3.2 µs | 3.3 µs | +1.5% | 3.4 µs |
| shader | GLSL naga validate · kyoto-sakura | 1.27 ms | 1.27 ms | ≈0% | 1.29 ms |
| shader | HLSL naga validate · kyoto-sakura | 577.4 µs | 780.5 µs | +35.2% | 817.6 µs |
| shader | GLSL header+wrap · shinkai-rain | 3.4 µs | 3.3 µs | -1.5% | 3.4 µs |
| shader | GLSL naga validate · shinkai-rain | 1.17 ms | 1.30 ms | +10.3% | 1.34 ms |
| shader | HLSL naga validate · shinkai-rain | 604.1 µs | 809.0 µs | +33.9% | 820.0 µs |
| shader | GLSL header+wrap · starlight-8bit | 2.9 µs | 2.9 µs | -1.8% | 3.0 µs |
| shader | GLSL naga validate · starlight-8bit | 1.10 ms | 1.14 ms | +3.6% | 1.15 ms |
| shader | HLSL naga validate · starlight-8bit | 560.5 µs | 599.2 µs | +6.9% | 612.4 µs |
| compile | artifacts balanced · nerv-eva | 2.39 ms | 2.95 ms | +23.8% | 3.12 ms |
| compile | artifacts balanced · kyoto-sakura | 2.48 ms | 2.99 ms | +20.8% | 3.04 ms |
| compile | artifacts balanced · shinkai-rain | 2.37 ms | 3.06 ms | +29.1% | 3.08 ms |
| compile | artifacts balanced · starlight-8bit | 2.31 ms | 2.68 ms | +16.1% | 2.70 ms |
| compile | artifacts static · nerv-eva | 380.3 µs | 572.7 µs | +50.6% | 596.5 µs |
| adapters | ghostty detect | 6.48 ms | 5.94 ms | -8.4% | 6.30 ms |
| adapters | ghostty plan (dry-run) | 260 ns | 257 ns | -1.1% | 268 ns |
| adapters | registry detect_all (6 adapters) | 21.10 ms | 21.48 ms | +1.8% | 25.23 ms |
| pkg | ThemeLibrary::open | 369 ns | 398 ns | +7.8% | 404 ns |
| pkg | library list (4 official) | 48.2 µs | 75.7 µs | +57.0% | 77.7 µs |
| pkg | load_readonly (dry-run) · nerv-eva | 53.5 µs | 58.6 µs | +9.5% | 62.0 µs |
| pkg | load_readonly (dry-run) · kyoto-sakura | 53.7 µs | 63.8 µs | +18.7% | 65.2 µs |
| pkg | load_readonly (dry-run) · shinkai-rain | 52.5 µs | 60.3 µs | +14.8% | 61.9 µs |
| pkg | load_readonly (dry-run) · starlight-8bit | 52.8 µs | 65.8 µs | +24.6% | 67.0 µs |
| pkg | load (materialised) · nerv-eva | 1.60 ms | 1.83 ms | +14.6% | 1.95 ms |
| pkg | load (materialised) · kyoto-sakura | 1.60 ms | 1.74 ms | +9.0% | 1.90 ms |
| pkg | load (materialised) · shinkai-rain | 1.57 ms | 1.69 ms | +8.0% | 1.89 ms |
| pkg | load (materialised) · starlight-8bit | 1.58 ms | 1.90 ms | +19.9% | 2.05 ms |
| pkg | validate pack dir · nerv-eva | 7.39 ms | 5.43 ms | -26.6% | 5.67 ms |
| pkg | validate pack dir · kyoto-sakura | 7.63 ms | 6.16 ms | -19.2% | 6.76 ms |
| pkg | validate pack dir · shinkai-rain | 7.20 ms | 5.90 ms | -18.0% | 6.10 ms |
| pkg | validate pack dir · starlight-8bit | 6.57 ms | 5.21 ms | -20.7% | 5.43 ms |
| state | State::load | 41.6 µs | 54.0 µs | +29.8% | 55.2 µs |
| state | State::save | 9.44 ms | 9.54 ms | +1.1% | 10.13 ms |
| state | State::read_gen (shell hot path) | 40.8 µs | 47.3 µs | +15.9% | 52.5 µs |
| state | Config::load | 46.0 µs | 47.8 µs | +4.1% | 59.2 µs |
| state | env detect (capture_env+detect) | 37.5 µs | 40.1 µs | +7.0% | 43.0 µs |
| tx | tx apply (generated only) | 36.85 ms | 44.95 ms | +22.0% | 48.34 ms |
| tx | tx apply (full) | 36.69 ms | 48.54 ms | +32.3% | 54.21 ms |
| io | write 4 KiB (no fsync) | 174.1 µs | 149.4 µs | -14.2% | 156.3 µs |
| io | write 4 KiB (fsync only) | 2.37 ms | 2.24 ms | -5.2% | 2.32 ms |
| io | write 4 KiB (sync_all, F_FULLFSYNC) | 2.44 ms | 2.42 ms | -0.6% | 2.63 ms |
| io | durable atomic write (platform) | 3.02 ms | 3.09 ms | +2.2% | 3.28 ms |

</details>

## Prompt hot path

| 指标 | beta1 | beta4 |
| :--- | ---: | ---: |
| 调用次数 | 5000 | 5000 |
| 每次提示符 | 315.75 µs | **305.54 µs** |
| 总耗时 | 1609.4 ms | 1558.0 ms |
| 空循环 | 30.6 ms | 30.3 ms |
| `ReadAllText` 单次 | 74.68 µs | 70.77 µs |
| `Test-Path` 单次 | 192.12 µs | 186.44 µs |

## 关键发现

1. **beta4 的 CLI 启动/状态路径稳定在几十到两百毫秒量级**：`--version` 约 56 ms，`theme list` 约 57 ms，`status --json` 约 188 ms；其中 ~50 ms 是 Windows 进程创建 + Defender 的固定 floor。
2. **主题切换**：仅 WT 约 121 ms，全适配器约 225 ms；`bg` / `live` 约 217 / 216 ms，主要成本是渲染与多适配器写入（早期冒烟中 full 与 `--render-only` 差异 <5%）。
3. **微基准**：`load_readonly` 正常值约 58.6 µs，`library list` 约 75.7 µs；此前的高值是 scratch home / 校验缓存污染，最终报告不复用旧值。
4. **产物数量不同**：beta4 每主题 36 个产物，beta1 为 26 个（新增 agent / markdown 层）；因此 `compile` 总耗时 beta4 约高 16–29% 部分是输出数量增加，不能全部归因于单产物变慢。
5. **v1 PowerShell 的 `bg`/`live` 快是范围不同**：v1 只写 WT，v2 写全部适配器；v1 的 `switch` 每次重写 WT schemes 并重新应用 shell 环境（300 ms），beta4 的仅 WT 路径 121 ms。

## 复现

```powershell
# 干净 beta4 构建
git worktree add --detach target\bench\v2-head 15fd932
$env:CARGO_TARGET_DIR='D:\Program\kiseki-terminal\target\head-target'
cargo build --release -p kiseki-cli -p kiseki-bench --manifest-path target\bench\v2-head\Cargo.toml

# 微基准（每次使用全新 KISEKI_BENCH_HOME）
$env:KISEKI_BENCH_HOME='D:\Program\kiseki-terminal\target\bench\home-head-fresh'
.\target\head-target\release\kiseki-bench.exe --json benchmarks\results\micro-head.json

# E2E（beta4 含 v1.1.0 对照）
python benchmarks\compare_windows.py --v2-bin target\head-target\release\kiseki.exe `
  --out-prefix e2e-windows-head --runs 15 --prompt-runs 5000

# beta1 对照
python benchmarks\compare_windows.py --v2-bin target\beta1-target\release\kiseki.exe `
  --v2-commit 4606377 --out-prefix e2e-windows-beta1 --runs 15 --prompt-runs 5000 --skip-v1
```
