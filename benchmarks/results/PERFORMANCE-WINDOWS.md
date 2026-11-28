# Kiseki v2 Windows 性能热点与优化记录

日期：2026-11-29  
环境：Windows，Intel Core Ultra 9 275HX，24 核 / 24 线程；`kiseki 2.0.0-beta.4`（源码 HEAD `15fd932`）。

## 结论

本轮定位并修复了三处主要热点：

1. **适配器探测的 PATH 重复扫描（`status` 最大热点）**
   `SystemPlatform::which()` 原本为每个适配器单独走一遍完整 PATH；29 个适配器累计约 96 ms。改为首次构建一次 PATH 文件名索引后，`status` 内部耗时从 **115.15 ms 降到 18.85 ms**，其中 adapters 从 **92.96 ms 降到 3.91 ms**。

2. **事务生成文件的无条件重写（`use` / `bg` / `live` 热点）**
   `TransactionManager::apply_generated()` 原本每次都重写所有生成文件。现在先读取现有内容，字节相同则返回 `Skipped`/`unchanged`。主题不变时 `bg`/`live` 的生成写入从约 27 ms 降到约 10 ms。

3. **冷启动字体扫描读取整字体文件（首次 `use` 最大热点）**
   原 `parse_face()` 对 Windows 字体目录中每个字体 `std::fs::read()` 全文；系统字体目录约 605 个文件、968 MB，单次扫描约 **1079 ms**。新增只读取 `name` 表的快速解析器（TTC 支持、UTF-16BE/ASCII 解码、完整 `ttf-parser` 回退），同一批字体扫描降到 **110.8 ms**（约 **9.7×**），631 个 face / 390 个 family / 1 个 unreadable 的识别结果与旧实现完全一致。

## 优化前后 E2E（Windows，15→10 次采样，2 次预热）

| 场景 | 优化前 (ms) | 优化后 (ms) | 变化 |
| :---|---:|---:|---:|
| first switch after fresh install (all adapters) | 818.20 | 237.71 | **-71.0%** |
| read active theme / status | 188.10 | 70.57 | **-62.5%** |
| switch theme (all adapters) | 224.91 | 119.24 | **-47.0%** |
| switch theme (Windows Terminal only) | 120.72 | 97.70 | **-19.1%** |
| switch theme (Ghostty only) | 111.47 | 110.46 | -0.9%（噪声范围） |
| background opacity | 216.76 | 106.60 | **-50.8%** |
| live shader toggle | 216.00 | 113.25 | **-47.6%** |
| version / startup floor | 56.22 | 49.36 | -12.2% |
| list themes | 56.85 | 51.33 | -9.7% |
| shell init payload (pwsh) | 56.18 | 45.22 | -19.5% |

说明：机器上仍有 `msedgewebview2`、`Antigravity`、`audiodg` 等后台 CPU 负载（60–80%），绝对值偏保守；上表为同一环境前后对比。

## 内部阶段

`KISEKI_PERF=1 kiseki status --json`：

| 阶段 | 优化前 (ms) | 优化后 (ms) |
| :---|---:|---:|
| deps | 18.09 | 10.29 |
| adapters | 92.96 | 3.91 |
| theme_compile | 4.11 | 4.65 |
| total | 115.15 | 18.85 |

当前 `perf_probe_main.py`（12 次，2 次预热）的 wall clock：`status --json` 67.49 ms、`use nerv-eva -q` 94.52 ms、`bg 0.85 -q` 95.23 ms、`live off -q` 96.74 ms、`--version` 47.83 ms。`--version` 约 48 ms 是 Windows 进程创建 + Defender 的平台底噪。

## 修改文件

- `crates/kiseki-platform/src/platform.rs`
  - `SystemPlatform` 增加 `Arc<OnceLock<HashMap<String, PathBuf>>>` 的 `which_index`。
  - Windows `which()` 使用一次性 PATH 索引；`build_which_index()` 按 PATH 目录顺序索引 `.exe/.com/.cmd/.bat`，保留原扩展名优先级；新增 Windows 单元测试 `which_index_matches_windows_extension_precedence`。
- `crates/kiseki-tx/src/lib.rs`
  - `apply_generated()` 字节相同时跳过写入，新增测试 `generated_write_skips_unchanged_payload`。
- `crates/kiseki-platform/src/fonts.rs`
  - 新增 `parse_face_fast()`：只读取 SFNT/TTC 的 `name` 表（上限 4 MiB），支持 platform 0/3 UTF-16BE 与 platform 1 ASCII；`parse_face_slow()` 保留原完整解析作为回退。

## 剩余热点（按影响排序）

1. **Windows 进程创建底噪约 45–50 ms**：所有 CLI 命令共同承担，单进程内无法消除。
2. **主题切换时仍需写 36 个生成文件（约 27 ms）**：主题内容全部变化时不可避免；可考虑并行写入或批量写入优化。
3. **State 持久化约 10–13 ms**：`state.json` 的 `FileOnly` fsync + `state.gen` 原子写 + 目录同步。
4. **Journal / finalize 约 7 ms**：事务日志和收尾哈希，可随着写入批量化一起优化。
5. **冷启动字体缓存首次扫描约 110 ms**：已从约 1079 ms 降下来；后续命中缓存只需约 4 ms。

## 验证

- `cargo test -p kiseki-platform -p kiseki-tx --release`：53 + 33 + 4 个测试通过。
- `cargo test -p kiseki-cli --release`：18 单元测试 + 60 CLI 集成测试 + 8 依赖安装测试 + 6 自更新测试全部通过。
- 字体识别一致性：新旧解析器对系统字体目录均得到 631 faces / 390 families / 1 unreadable，family 列表逐项一致。
- 原始数据：`benchmarks/results/e2e-windows-head.json`（优化前）、`benchmarks/results/e2e-windows-font-opt.json`（优化后）、`target/bench/perf-probe-main.json`、`target/bench/cold-probe-main.json`。
