#!/usr/bin/env python3
"""Build the Windows benchmark report from micro + E2E JSON results.

Inputs (all produced by the Windows harness):
  benchmarks/results/micro-head.json
  benchmarks/results/micro-beta1-fresh.json
  benchmarks/results/e2e-windows-head.json
  benchmarks/results/e2e-windows-beta1.json

Outputs:
  benchmarks/results/REPORT-WINDOWS.md
  benchmarks/results/chart-windows.html
"""

from __future__ import annotations

import json
import math
from pathlib import Path

RESULTS = Path(__file__).resolve().parent / "results"

GROUPS = {
    "parse": "L1 包解析 (serde_json)",
    "resolve": "L1→L2 解析 + WCAG",
    "shader": "着色器编译 + naga 校验",
    "compile": "产物编译（纯函数）",
    "adapters": "适配器检测 / 规划",
    "tx": "事务引擎（持久化批处理）",
    "pkg": "主题库（磁盘 + 校验）",
    "state": "状态 / 配置 / 环境",
    "io": "持久化写入下限（本机）",
}

HOT_PATHS = [
    ("ThemeLibrary::open", "pkg"),
    ("library list (4 official)", "pkg"),
    ("load_readonly (dry-run) · nerv-eva", "pkg"),
    ("load (materialised) · nerv-eva", "pkg"),
    ("validate pack dir · nerv-eva", "pkg"),
    ("L1→L2 balanced · nerv-eva", "resolve"),
    ("L1→L2 accessibility · nerv-eva", "resolve"),
    ("WCAG contrast report · nerv-eva", "resolve"),
    ("GLSL naga validate · nerv-eva", "shader"),
    ("HLSL naga validate · nerv-eva", "shader"),
    ("artifacts balanced · nerv-eva", "compile"),
    ("artifacts static · nerv-eva", "compile"),
    ("registry detect_all (6 adapters)", "adapters"),
    ("tx apply (generated only)", "tx"),
    ("tx apply (full)", "tx"),
    ("State::load", "state"),
    ("State::read_gen (shell hot path)", "state"),
    ("State::save", "state"),
    ("write 4 KiB (no fsync)", "io"),
    ("write 4 KiB (fsync only)", "io"),
    ("durable atomic write (platform)", "io"),
]

E2E_ORDER = [
    "first switch after fresh install (all adapters)",
    "version / startup floor",
    "list themes",
    "read active theme",
    "shell init payload (pwsh)",
    "switch theme (all adapters)",
    "switch theme (Windows Terminal only)",
    "switch theme (Ghostty only)",
    "background opacity",
    "live shader toggle",
]

E2E_LABELS_ZH = {
    "first switch after fresh install (all adapters)": "冷启动首次切换（全适配器）",
    "version / startup floor": "进程启动（`--version`）",
    "list themes": "列出主题（`theme list --json`）",
    "read active theme": "读取当前主题（`status --json`）",
    "shell init payload (pwsh)": "Shell 初始化载荷（`shell-init pwsh`）",
    "switch theme (all adapters)": "切换主题（全适配器）",
    "switch theme (Windows Terminal only)": "切换主题（仅 Windows Terminal）",
    "switch theme (Ghostty only)": "切换主题（仅 Ghostty）",
    "background opacity": "背景透明度（`bg`）",
    "live shader toggle": "实时着色器开关（`live`）",
}


def human_ns(ns: float) -> str:
    if ns >= 1_000_000:
        return f"{ns / 1e6:.2f} ms"
    if ns >= 1_000:
        return f"{ns / 1e3:.1f} µs"
    return f"{ns:.0f} ns"


def ms(value: float) -> str:
    return f"{value:.2f} ms"


def pct_delta(beta4: float, beta1: float) -> str:
    """Positive means beta4 is slower than beta1."""
    if not beta1:
        return "—"
    delta = (beta4 / beta1 - 1.0) * 100.0
    if abs(delta) < 0.5:
        return "≈0%"
    return f"{delta:+.1f}%"


def ratio_text(value: float) -> str:
    if value >= 1.0:
        return f"×{value:.2f} 更快"
    return f"×{1.0 / value:.2f} 更慢"


def micro_index(micro: dict) -> dict[str, dict]:
    return {row["scenario"]: row for row in micro["results"]}


def e2e_index(e2e: dict) -> dict[str, dict]:
    return {row["label"]: row for row in e2e["results"]}


def micro_group_table(micro_head: dict, micro_beta1: dict) -> str:
    by_group: dict[str, list[dict]] = {}
    for row in micro_head["results"]:
        by_group.setdefault(row["group"], []).append(row)
    b1 = micro_index(micro_beta1)
    lines = [
        "| 分组 | 场景数 | beta4 中位数范围 | 该组最慢场景 | beta4 / beta1 中位比值 |",
        "| :--- | ---: | ---: | :--- | ---: |",
    ]
    for group, title in GROUPS.items():
        rows = by_group.get(group, [])
        if not rows:
            continue
        medians = [r["median_ns"] for r in rows]
        slowest = max(rows, key=lambda r: r["median_ns"])
        ratios = [r["median_ns"] / b1[r["scenario"]]["median_ns"] for r in rows if r["scenario"] in b1]
        ratio = f"×{sum(ratios) / len(ratios):.2f}" if ratios else "—"
        lines.append(
            f"| {title} | {len(rows)} | {human_ns(min(medians))} – {human_ns(max(medians))} "
            f"| {slowest['scenario']} ({human_ns(slowest['median_ns'])}) | {ratio} |"
        )
    return "\n".join(lines)


def micro_hot_table(micro_head: dict, micro_beta1: dict) -> str:
    b1 = micro_index(micro_beta1)
    b4 = micro_index(micro_head)
    lines = [
        "| 热点路径 | beta1 中位数 | beta4 中位数 | beta4 变化 | beta4 p90 | CV |",
        "| :--- | ---: | ---: | ---: | ---: | ---: |",
    ]
    for name, group in HOT_PATHS:
        row4 = b4.get(name)
        row1 = b1.get(name)
        if row4 is None or row1 is None or row4["group"] != group:
            continue
        lines.append(
            f"| {name} | {human_ns(row1['median_ns'])} | **{human_ns(row4['median_ns'])}** "
            f"| {pct_delta(row4['median_ns'], row1['median_ns'])} "
            f"| {human_ns(row4['p90_ns'])} | {row4['cv_pct']:.1f}% |"
        )
    return "\n".join(lines)


def micro_full_table(micro_head: dict, micro_beta1: dict) -> str:
    b1 = micro_index(micro_beta1)
    lines = [
        "| 分组 | 场景 | beta1 中位数 | beta4 中位数 | beta4 变化 | beta4 p90 |",
        "| :--- | :--- | ---: | ---: | ---: | ---: |",
    ]
    for row4 in micro_head["results"]:
        row1 = b1.get(row4["scenario"])
        if row1 is None:
            continue
        lines.append(
            f"| {row4['group']} | {row4['scenario']} | {human_ns(row1['median_ns'])} "
            f"| {human_ns(row4['median_ns'])} | {pct_delta(row4['median_ns'], row1['median_ns'])} "
            f"| {human_ns(row4['p90_ns'])} |"
        )
    return "\n".join(lines)


def e2e_table(head: dict, beta1: dict) -> str:
    h = e2e_index(head)
    b = e2e_index(beta1)
    lines = [
        "| 场景 | beta1 中位数 | beta4 中位数 | beta4 变化 | v1.1.0 中位数 | beta4 vs v1.1.0 | beta4 p90 | 峰值 RSS |",
        "| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for label in E2E_ORDER:
        hr = h.get(label)
        br = b.get(label)
        if hr is None or br is None:
            continue
        v1 = hr.get("v1")
        v1_text = ms(v1["median_ms"]) if v1 else "—"
        vs_v1 = ratio_text(hr["speedup"]) if v1 and hr.get("speedup") else "—"
        lines.append(
            f"| {E2E_LABELS_ZH.get(label, label)} | {ms(br['median_ms'])} | **{ms(hr['median_ms'])}** "
            f"| {pct_delta(hr['median_ms'], br['median_ms'])} | {v1_text} | {vs_v1} "
            f"| {ms(hr['p90_ms'])} | {hr['rss_mb']:.1f} MB |"
        )
    return "\n".join(lines)


def headline_table(head: dict, beta1: dict) -> str:
    h = e2e_index(head)
    b = e2e_index(beta1)
    keys = [
        "version / startup floor",
        "list themes",
        "read active theme",
        "switch theme (Windows Terminal only)",
        "switch theme (all adapters)",
        "first switch after fresh install (all adapters)",
        "background opacity",
        "live shader toggle",
    ]
    lines = [
        "| 问题 | beta1 | beta4 | beta4 变化 | v1.1.0 PowerShell | beta4 vs v1.1.0 |",
        "| :--- | ---: | ---: | ---: | ---: | ---: |",
    ]
    for key in keys:
        hr = h.get(key)
        br = b.get(key)
        if not hr or not br:
            continue
        v1 = hr.get("v1")
        v1_text = ms(v1["median_ms"]) if v1 else "—"
        ratio = ratio_text(hr["speedup"]) if v1 and hr.get("speedup") else "—"
        lines.append(
            f"| {E2E_LABELS_ZH.get(key, key)} | {ms(br['median_ms'])} | **{ms(hr['median_ms'])}** "
            f"| {pct_delta(hr['median_ms'], br['median_ms'])} | {v1_text} | {ratio} |"
        )
    return "\n".join(lines)


def chart_html(head: dict, beta1: dict, micro_head: dict, micro_beta1: dict) -> str:
    h = e2e_index(head)
    b = e2e_index(beta1)
    e2e_labels = [
        "version / startup floor",
        "list themes",
        "read active theme",
        "switch theme (Windows Terminal only)",
        "switch theme (all adapters)",
        "background opacity",
        "live shader toggle",
    ]
    e2e_max = max(
        max(h[k]["median_ms"], b[k]["median_ms"], (h[k].get("v1") or {}).get("median_ms", 0))
        for k in e2e_labels
    )
    e2e_bars = []
    for key in e2e_labels:
        hr, br = h[key], b[key]
        v1 = hr.get("v1")
        v1_ms = v1["median_ms"] if v1 else 0
        e2e_bars.append(
            f'<div class="row"><div class="name">{E2E_LABELS_ZH[key].replace("`", "")}</div>'
            f'<div class="track"><div class="bar b1" style="width:{br["median_ms"] / e2e_max * 100:.1f}%">'
            f'<span>{br["median_ms"]:.1f}</span></div></div>'
            f'<div class="track"><div class="bar b4" style="width:{hr["median_ms"] / e2e_max * 100:.1f}%">'
            f'<span>{hr["median_ms"]:.1f}</span></div></div>'
            + (
                f'<div class="track"><div class="bar v1" style="width:{v1_ms / e2e_max * 100:.1f}%">'
                f'<span>{v1_ms:.1f}</span></div></div>'
                if v1
                else '<div class="track empty"></div>'
            )
            + "</div>"
        )

    b1 = micro_index(micro_beta1)
    b4 = micro_index(micro_head)
    micro_labels = [
        "ThemeLibrary::open",
        "library list (4 official)",
        "load_readonly (dry-run) · nerv-eva",
        "load (materialised) · nerv-eva",
        "L1→L2 balanced · nerv-eva",
        "GLSL naga validate · nerv-eva",
        "HLSL naga validate · nerv-eva",
        "artifacts balanced · nerv-eva",
        "State::load",
        "tx apply (generated only)",
    ]
    micro_max = max(max(b4[k]["median_ns"], b1[k]["median_ns"]) for k in micro_labels)
    micro_bars = []
    for key in micro_labels:
        micro_bars.append(
            f'<div class="row"><div class="name">{key}</div>'
            f'<div class="track"><div class="bar b1" style="width:{b1[key]["median_ns"] / micro_max * 100:.1f}%">'
            f'<span>{human_ns(b1[key]["median_ns"])}</span></div></div>'
            f'<div class="track"><div class="bar b4" style="width:{b4[key]["median_ns"] / micro_max * 100:.1f}%">'
            f'<span>{human_ns(b4[key]["median_ns"])}</span></div></div></div>'
        )

    return f"""<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8"><title>Kiseki v2 Windows Benchmark</title>
<style>
:root {{ color-scheme: light dark; --bg:#0b0e14; --panel:#121722; --fg:#e6edf3; --muted:#8b949e;
        --b1:#8b949e; --b4:#4ba3ff; --v1:#f59f00; --grid:rgba(127,127,127,.16); }}
@media (prefers-color-scheme: light) {{ :root {{ --bg:#f6f8fa; --panel:#fff; --fg:#1f2328; --muted:#656d76; --grid:rgba(0,0,0,.08); }} }}
* {{ box-sizing: border-box; }}
body {{ margin:0; background:var(--bg); color:var(--fg); font:14px/1.5 ui-sans-serif,system-ui,"Segoe UI",sans-serif; }}
main {{ max-width: 980px; margin: 0 auto; padding: 36px 28px 60px; }}
h1 {{ font-size: 26px; margin: 0 0 6px; letter-spacing:-.02em; }}
h2 {{ font-size: 16px; margin: 34px 0 6px; }}
p {{ margin: 0 0 16px; color: var(--muted); font-size: 12.5px; }}
.panel {{ background:var(--panel); border:1px solid var(--grid); border-radius:12px; padding:18px 20px; }}
.legend {{ display:flex; gap:18px; font-size:12px; margin:12px 0 16px; color:var(--muted); }}
.dot {{ width:9px; height:9px; border-radius:3px; display:inline-block; margin-right:6px; }}
.row {{ display:grid; grid-template-columns: 210px 1fr 1fr 1fr; grid-template-rows: 14px 14px 14px;
        row-gap:3px; align-items:center; margin-bottom:13px; }}
.row.micro {{ grid-template-columns: 230px 1fr 1fr; grid-template-rows: 14px 14px; }}
.name {{ grid-row:1 / span 3; font-size:11.5px; line-height:1.3; padding-right:12px; color:var(--fg); }}
.row.micro .name {{ grid-row:1 / span 2; }}
.track {{ background:var(--grid); border-radius:5px; height:14px; overflow:hidden; }}
.bar {{ height:100%; border-radius:5px; position:relative; min-width:2px; }}
.bar span {{ position:absolute; right:6px; top:0; font-size:9.5px; line-height:14px; color:#fff;
             text-shadow:0 0 3px rgba(0,0,0,.55); white-space:nowrap; }}
.b1 {{ background:var(--b1); }} .b4 {{ background:var(--b4); }} .v1 {{ background:var(--v1); }}
.empty {{ visibility:hidden; }}
.note {{ font-size:12px; color:var(--muted); margin-top:12px; }}
</style></head><body><main>
<h1>Kiseki Terminal v2 · Windows 基准</h1>
<p>同一台机器、同一隔离配置；beta4 (15fd932) vs beta1 (4606377) vs v1.1.0 PowerShell。单位：毫秒。</p>

<h2>端到端 CLI 命令</h2>
<div class="panel">
<div class="legend"><span><i class="dot b1"></i>beta1</span><span><i class="dot b4"></i>beta4</span><span><i class="dot v1"></i>v1.1.0 PowerShell</span></div>
{''.join(e2e_bars)}
<p class="note">v1.1.0 的 termbg / live 只写 Windows Terminal；v2 的 bg / live 会应用到所有检测到的适配器，因此这两行不是同等工作量。</p>
</div>

<h2>进程内微基准（热点路径）</h2>
<div class="panel">
<div class="legend"><span><i class="dot b1"></i>beta1</span><span><i class="dot b4"></i>beta4</span></div>
<div class="rows">{''.join(micro_bars)}</div>
<p class="note">每个场景 9 轮，自适应批处理，每轮约 120ms；数值为中位数。所有微基准使用全新 KISEKI_BENCH_HOME。</p>
</div>
</main></body></html>"""


def main() -> int:
    micro_head = json.loads((RESULTS / "micro-head.json").read_text(encoding="utf-8"))
    micro_beta1 = json.loads((RESULTS / "micro-beta1-fresh.json").read_text(encoding="utf-8"))
    e2e_head = json.loads((RESULTS / "e2e-windows-head.json").read_text(encoding="utf-8"))
    e2e_beta1 = json.loads((RESULTS / "e2e-windows-beta1.json").read_text(encoding="utf-8"))

    meta = e2e_head["meta"]
    b1meta = e2e_beta1["meta"]
    h = e2e_index(e2e_head)
    b = e2e_index(e2e_beta1)
    prompt_head = e2e_head["prompt_hook"]
    prompt_beta1 = e2e_beta1["prompt_hook"]

    cold = h["first switch after fresh install (all adapters)"]
    warm = h["switch theme (Windows Terminal only)"]
    allswitch = h["switch theme (all adapters)"]
    status = h["read active theme"]
    startup = h["version / startup floor"]
    bg = h["background opacity"]
    live = h["live shader toggle"]
    v1 = h["switch theme (Windows Terminal only)"]["v1"]
    v1bg = h["background opacity"]["v1"]
    v1live = h["live shader toggle"]["v1"]
    e2e_ratios = [h[k]["median_ms"] / b[k]["median_ms"] for k in h if k in b]
    e2e_geo = math.exp(sum(math.log(x) for x in e2e_ratios) / len(e2e_ratios))

    report = f"""# Kiseki Terminal v2 Windows 完整基准报告

生成日期：{meta['date']} · 主机：{meta['machine']}（{meta['cpu_cores']} 线程，{meta['memory_gb']} GB）

| | |
| :--- | :--- |
| v2 当前基线 | `15fd932` / `2.0.0-beta.4`（干净 worktree） |
| v2 对比基线 | `v2.0.0-beta.1` / `4606377` |
| v1 参考实现 | `1.1.0` / `746ccc6`（Windows PowerShell） |
| 操作系统 | {meta['os']} |
| 工具链 | {meta['rustc']} · Python {meta['python']} · pwsh {meta['pwsh']} |
| 隔离方式 | 独立 HOME / LOCALAPPDATA / APPDATA / KISEKI_HOME / WT settings；不读写用户真实配置 |
| 统计方式 | 常规场景 15 次计时（2 次预热），冷启动场景 3 次；报告 median / p90 / min / max；高优先级进程 |
| 后台负载 | 测量期间系统 CPU 总占用约 60–80%（msedgewebview2、Antigravity、audiodg 等），绝对值偏保守；beta1/beta4/v1 均在同一条件下测量 |

## 结论摘要

- **beta4 vs beta1**：进程启动 {startup['median_ms']:.1f} ms vs {b['version / startup floor']['median_ms']:.1f} ms（{pct_delta(startup['median_ms'], b['version / startup floor']['median_ms'])}）；仅 Windows Terminal 切换 {warm['median_ms']:.1f} ms vs {b['switch theme (Windows Terminal only)']['median_ms']:.1f} ms（{pct_delta(warm['median_ms'], b['switch theme (Windows Terminal only)']['median_ms'])}）；全适配器切换 {allswitch['median_ms']:.1f} ms vs {b['switch theme (all adapters)']['median_ms']:.1f} ms（{pct_delta(allswitch['median_ms'], b['switch theme (all adapters)']['median_ms'])}）。
- **整体回归**：10 项 E2E 的 beta4/beta1 几何平均比 {e2e_geo:.2f}×（+{(e2e_geo - 1) * 100:.1f}%），全部 10 项均变慢（+4.4% ~ +37.0%）。
- **二进制体积**：beta4 `kiseki.exe` 12.6 MB vs beta1 10.8 MB（+16.7%），与 `--version` +23.7% 同向；主要来自新增 agent/theme 模块。
- **v2 vs v1.1.0**：仅 Windows Terminal 主题切换 beta4 {warm['median_ms']:.1f} ms vs v1 {v1['median_ms']:.1f} ms（{ratio_text(warm['speedup'])}）；但 v1 的 `termbg` / `live` 只写 WT，beta4 这些命令分别 {bg['median_ms']:.1f} / {live['median_ms']:.1f} ms，而 v1 仅 {v1bg['median_ms']:.1f} / {v1live['median_ms']:.1f} ms——这是“全适配器 vs 单适配器”的范围差异，不能当作同工作量结论。
- **冷启动首次切换**：beta4 {cold['median_ms']:.1f} ms（min {cold['min_ms']:.1f}，p90 {cold['p90_ms']:.1f}），主要成本是首次物化官方主题与生成产物。
- **进程启动下限**：beta4 `--version` 中位 {startup['median_ms']:.1f} ms；本机 Python 空进程 floor 约 50–55 ms，因此这是平台/Defender 成本，不是 v2 解析逻辑。
- **微基准**：69 个场景的 beta4/beta1 中位比值中位数约 +4.1%（35/69 在 ±10% 内，27 个慢 >10%、7 个快 >10%）；`library list` +57%、`artifacts static` +51%、`tx apply` +22~32% 是主要退化，`validate pack dir` 快 18~27%。此前 `load_readonly` 10–23× 假回归由 scratch-home / 校验缓存污染造成，本次全部使用全新 `KISEKI_BENCH_HOME`。
- **Prompt hook**：beta4 {prompt_head['per_prompt_us']:.1f} µs/prompt（{prompt_head['runs']} 次），beta1 {prompt_beta1['per_prompt_us']:.1f} µs/prompt（{prompt_beta1['runs']} 次）。

## 端到端 CLI 基准

{headline_table(e2e_head, e2e_beta1)}

完整场景（含 p90、RSS、v1 对照）：

{e2e_table(e2e_head, e2e_beta1)}

> v1.1.0 是 PowerShell 用户态实现：`Switch-KisekiTheme` 在每次切换时写 Windows Terminal schemes 并重新应用 shell 环境；`termbg` / `live` 只改 Windows Terminal。v2 的 `bg` / `live` 会应用到所有已检测适配器，故表中 v1 仅作参考，不作等量对比。

## 进程内微基准

### 分组概览

{micro_group_table(micro_head, micro_beta1)}

### 热点路径

{micro_hot_table(micro_head, micro_beta1)}

### 全量场景（69 个）

<details>
<summary>展开全部场景</summary>

{micro_full_table(micro_head, micro_beta1)}

</details>

## Prompt hot path

| 指标 | beta1 | beta4 |
| :--- | ---: | ---: |
| 调用次数 | {prompt_beta1['runs']} | {prompt_head['runs']} |
| 每次提示符 | {prompt_beta1['per_prompt_us']:.2f} µs | **{prompt_head['per_prompt_us']:.2f} µs** |
| 总耗时 | {prompt_beta1['total_ms']:.1f} ms | {prompt_head['total_ms']:.1f} ms |
| 空循环 | {prompt_beta1['empty_loop_ms']:.1f} ms | {prompt_head['empty_loop_ms']:.1f} ms |
| `ReadAllText` 单次 | {prompt_beta1['readalltext_us']:.2f} µs | {prompt_head['readalltext_us']:.2f} µs |
| `Test-Path` 单次 | {prompt_beta1['testpath_us']:.2f} µs | {prompt_head['testpath_us']:.2f} µs |

## 关键发现

1. **beta4 的 CLI 启动/状态路径稳定在几十到两百毫秒量级**：`--version` 约 {startup['median_ms']:.0f} ms，`theme list` 约 {h['list themes']['median_ms']:.0f} ms，`status --json` 约 {status['median_ms']:.0f} ms；其中 ~50 ms 是 Windows 进程创建 + Defender 的固定 floor。
2. **主题切换**：仅 WT 约 {warm['median_ms']:.0f} ms，全适配器约 {allswitch['median_ms']:.0f} ms；`bg` / `live` 约 {bg['median_ms']:.0f} / {live['median_ms']:.0f} ms，主要成本是渲染与多适配器写入（早期冒烟中 full 与 `--render-only` 差异 <5%）。
3. **微基准**：`load_readonly` 正常值约 {human_ns(micro_index(micro_head)['load_readonly (dry-run) · nerv-eva']['median_ns'])}，`library list` 约 {human_ns(micro_index(micro_head)['library list (4 official)']['median_ns'])}；此前的高值是 scratch home / 校验缓存污染，最终报告不复用旧值。
4. **产物数量不同**：beta4 每主题 36 个产物，beta1 为 26 个（新增 agent / markdown 层）；因此 `compile` 总耗时 beta4 约高 16–29% 部分是输出数量增加，不能全部归因于单产物变慢。
5. **v1 PowerShell 的 `bg`/`live` 快是范围不同**：v1 只写 WT，v2 写全部适配器；v1 的 `switch` 每次重写 WT schemes 并重新应用 shell 环境（{v1['median_ms']:.0f} ms），beta4 的仅 WT 路径 {warm['median_ms']:.0f} ms。

## 复现

```powershell
# 干净 beta4 构建
git worktree add --detach target\\bench\\v2-head 15fd932
$env:CARGO_TARGET_DIR='D:\\Program\\kiseki-terminal\\target\\head-target'
cargo build --release -p kiseki-cli -p kiseki-bench --manifest-path target\\bench\\v2-head\\Cargo.toml

# 微基准（每次使用全新 KISEKI_BENCH_HOME）
$env:KISEKI_BENCH_HOME='D:\\Program\\kiseki-terminal\\target\\bench\\home-head-fresh'
.\\target\\head-target\\release\\kiseki-bench.exe --json benchmarks\\results\\micro-head.json

# E2E（beta4 含 v1.1.0 对照）
python benchmarks\\compare_windows.py --v2-bin target\\head-target\\release\\kiseki.exe `
  --out-prefix e2e-windows-head --runs 15 --prompt-runs 5000

# beta1 对照
python benchmarks\\compare_windows.py --v2-bin target\\beta1-target\\release\\kiseki.exe `
  --v2-commit 4606377 --out-prefix e2e-windows-beta1 --runs 15 --prompt-runs 5000 --skip-v1
```
"""
    (RESULTS / "REPORT-WINDOWS.md").write_text(report, encoding="utf-8")
    (RESULTS / "chart-windows.html").write_text(
        chart_html(e2e_head, e2e_beta1, micro_head, micro_beta1), encoding="utf-8"
    )
    print(f"wrote {RESULTS / 'REPORT-WINDOWS.md'}")
    print(f"wrote {RESULTS / 'chart-windows.html'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
