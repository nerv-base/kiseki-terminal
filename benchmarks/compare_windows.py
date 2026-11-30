#!/usr/bin/env python3
"""End-to-end benchmark for Kiseki v2 on Windows.

The macOS harness (`benchmarks/compare.py`) cannot run here: the v1.1.0
reference engine is a Python script that imports POSIX-only modules, and its
Windows implementation is PowerShell (`scripts/switch-theme.ps1`).  This
harness therefore compares:

* v2 (`target/release/kiseki.exe`) as a real CLI process, isolated through
  `KISEKI_HOME` and redirected user-profile / AppData paths; and
* v1.1.0 PowerShell functions measured in one warm pwsh process, which is how
  users actually invoke `theme`, `termbg`, and `live` from an open shell.

Both implementations get their own isolated home and Windows Terminal settings
file.  The v2 scenarios alternate between two themes (and between two opacity /
live values) so every timed run performs real work.

Usage:
    python benchmarks/compare_windows.py --runs 15
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import time
from dataclasses import dataclass, field
from pathlib import Path

import psutil

REPO = Path(__file__).resolve().parent.parent
V2_BIN = REPO / "target" / "release" / "kiseki.exe"
V1_TREE = REPO / "target" / "bench" / "v1"
WORK = REPO / "target" / "bench" / "e2e-windows"
RESULTS = REPO / "benchmarks" / "results"
PS_SCRIPTS = REPO / "benchmarks" / "windows"

THEMES = ("nerv-eva", "kyoto-sakura")
V1_REF = "v1.1.0"
WT_PACKAGE = "Microsoft.WindowsTerminal_8wekyb3d8bbwe"


# --------------------------------------------------------------------- setup


def write_file(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def write_wt_settings(local_appdata: Path) -> None:
    write_file(
        local_appdata / "Packages" / WT_PACKAGE / "LocalState" / "settings.json",
        json.dumps({"profiles": {"defaults": {}}, "schemes": [], "themes": []}, indent=2),
    )


def reset_v2_environment() -> None:
    """Delete every path v2 can write to, then recreate the host files."""
    for name in ("home", "local", "roaming", "v2home"):
        shutil.rmtree(WORK / name, ignore_errors=True)
    home = WORK / "home"
    local = WORK / "local"
    for path in (home, local, WORK / "roaming", WORK / "v2home"):
        path.mkdir(parents=True, exist_ok=True)
    write_file(home / ".config" / "ghostty" / "config", "# user ghostty config\nfont-size = 13\n")
    write_file(home / ".zshrc", "# user zsh config\n")
    write_wt_settings(local)


def prepare() -> None:
    if sys.platform != "win32":
        sys.exit("compare_windows.py only runs on Windows")
    if not V2_BIN.is_file():
        sys.exit(f"missing {V2_BIN}; run `cargo build --release -p kiseki-cli` first")
    ref_marker = V1_TREE / ".kiseki-v1-ref"
    cached_ref = ref_marker.read_text(encoding="utf-8").strip() if ref_marker.is_file() else ""
    if not (V1_TREE / "scripts" / "switch-theme.ps1").is_file() or cached_ref != V1_REF:
        print(f"extracting {V1_REF} tree into {V1_TREE} ...")
        shutil.rmtree(V1_TREE, ignore_errors=True)
        V1_TREE.mkdir(parents=True, exist_ok=True)
        archive = WORK / "v1.tar"
        archive.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            ["git", "archive", "--format=tar", "--output", str(archive), V1_REF],
            cwd=REPO,
            check=True,
        )
        subprocess.run(["tar", "-xf", str(archive), "-C", str(V1_TREE)], check=True)
        archive.unlink(missing_ok=True)
        ref_marker.write_text(V1_REF + "\n", encoding="utf-8")

    reset_v2_environment()

    # v1 home: themes/shaders/scripts live under ~/.config/kiseki-terminal,
    # exactly like the installer lays them out on Windows.
    v1home = WORK / "v1home"
    v1root = v1home / ".config" / "kiseki-terminal"
    shutil.rmtree(v1home, ignore_errors=True)
    for name in ("themes", "shaders", "scripts"):
        shutil.copytree(V1_TREE / name, v1root / name)
    (v1root / "generated").mkdir()
    write_file(v1home / ".config" / "ghostty" / "config", "# user ghostty config\nfont-size = 13\n")
    write_file(v1home / ".zshrc", "# user zsh config\n")
    (WORK / "v1local").mkdir(parents=True, exist_ok=True)
    (WORK / "v1roaming").mkdir(parents=True, exist_ok=True)
    write_wt_settings(WORK / "v1local")

    # v1's switch-theme.ps1 writes current-theme.txt / live-mode.txt there.
    print(f"v2: {V2_BIN}")
    print(f"v1: {V1_TREE}\\scripts\\switch-theme.ps1 (PowerShell)")


def base_env(home: Path, local_appdata: Path, roaming: Path) -> dict[str, str]:
    env = os.environ.copy()
    env.update(
        {
            "HOME": str(home),
            "USERPROFILE": str(home),
            "LOCALAPPDATA": str(local_appdata),
            "APPDATA": str(roaming),
            "XDG_CONFIG_HOME": str(home / ".config"),
            "KISEKI_LANG": "en",
            "KISEKI_NO_UPDATE_CHECK": "1",
            "NO_COLOR": "1",
            "TERM": "xterm-256color",
        }
    )
    return env


def envs() -> tuple[dict[str, str], dict[str, str]]:
    home = WORK / "home"
    v2 = base_env(home, WORK / "local", WORK / "roaming")
    v2.update(
        {
            "KISEKI_HOME": str(WORK / "v2home"),
            "KISEKI_GHOSTTY_CONFIG": str(home / ".config" / "ghostty" / "config"),
            "KISEKI_ZSHRC": str(home / ".zshrc"),
        }
    )
    v1home = WORK / "v1home"
    v1 = base_env(v1home, WORK / "v1local", WORK / "v1roaming")
    v1["KISEKI_ROOT"] = str(v1home / ".config" / "kiseki-terminal")
    return v2, v1


# ------------------------------------------------------------------ measuring


@dataclass
class Sample:
    times_ms: list[float] = field(default_factory=list)
    rss_mb: float = 0.0

    def add(self, ms: float) -> None:
        self.times_ms.append(ms)

    def stats(self) -> dict[str, float]:
        values = sorted(self.times_ms)
        return {
            "n": len(values),
            "median_ms": statistics.median(values),
            "mean_ms": statistics.mean(values),
            "min_ms": values[0],
            "p90_ms": values[max(0, int(0.9 * (len(values) - 1)))],
            "max_ms": values[-1],
        }


def run_timed(commands: list[list[str]], env: dict[str, str]) -> float:
    start = time.perf_counter()
    for command in commands:
        proc = subprocess.run(
            command, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, env=env
        )
        if proc.returncode != 0:
            raise RuntimeError(
                f"{' '.join(command)} failed ({proc.returncode}): "
                f"{proc.stderr.decode('utf-8', 'replace')[:400]}"
            )
    return (time.perf_counter() - start) * 1000.0


def as_commands(command: list[str] | list[list[str]]) -> list[list[str]]:
    """Accept one command or a list of commands and return a list of commands."""
    if command and isinstance(command[0], str):
        return [command]  # type: ignore[list-item]
    return command  # type: ignore[return-value]


def peak_rss_mb(command: list[str], env: dict[str, str]) -> float:
    """Peak working set from Windows' PROCESS_MEMORY_COUNTERS (psutil peak_wset)."""
    proc = psutil.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env)
    peak = 0
    while proc.poll() is None:
        try:
            info = proc.memory_info()
            peak = max(peak, getattr(info, "peak_wset", info.rss))
        except psutil.Error:
            break
        time.sleep(0.0005)
    proc.wait()
    if proc.returncode != 0:
        raise RuntimeError(f"{' '.join(command)} failed with {proc.returncode}")
    return peak / 1024 / 1024


def measure_v2(
    label: str,
    command: list[list[str]],
    runs: int,
    env: dict[str, str],
    alternate: list[list[list[str]]] | None = None,
    warmup: int = 2,
) -> dict[str, object]:
    sample = Sample()
    for index in range(runs + warmup):
        cmd = command if alternate is None else alternate[index % len(alternate)]
        elapsed = run_timed(as_commands(cmd), env)
        if index >= warmup:
            sample.add(elapsed)
    first_command = command[0] if command and isinstance(command[0], list) else command
    sample.rss_mb = peak_rss_mb(first_command, env)
    result = {"label": label, **sample.stats(), "rss_mb": sample.rss_mb}
    print(f"  {label:<42} {result['median_ms']:8.2f} ms  (p90 {result['p90_ms']:7.2f}, {result['rss_mb']:5.1f} MB)")
    return result


def cold_first_switch(env: dict[str, str], runs: int = 3) -> dict[str, object]:
    label = "first switch after fresh install (all adapters)"
    sample = Sample()
    for _ in range(runs):
        reset_v2_environment()
        sample.add(run_timed([[str(V2_BIN), "use", THEMES[0], "-q"]], env))
    reset_v2_environment()
    sample.rss_mb = peak_rss_mb([str(V2_BIN), "use", THEMES[0], "-q"], env)
    result = {"label": label, **sample.stats(), "rss_mb": sample.rss_mb}
    print(f"  {label:<42} {result['median_ms']:8.2f} ms  (p90 {result['p90_ms']:7.2f}, {result['rss_mb']:5.1f} MB)")
    return result


def seed_v2(env: dict[str, str]) -> None:
    for theme in THEMES:
        subprocess.run(
            [str(V2_BIN), "use", theme, "--only", "ghostty", "-q"],
            env=env,
            check=True,
            capture_output=True,
        )


# ---------------------------------------------------------------- v1 and hook


def v1_bench(runs: int, out_name: str = "v1ps-results.json") -> dict[str, object]:
    out = RESULTS / out_name
    RESULTS.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [
            "pwsh",
            "-NoProfile",
            "-File",
            str(PS_SCRIPTS / "v1_powershell_bench.ps1"),
            "-Runs",
            str(runs),
            "-Out",
            str(out),
        ],
        env=envs()[1],
        check=True,
    )
    data = json.loads(out.read_text(encoding="utf-8-sig"))
    data["switch_stats"] = sample_stats(data["switch_ms"])
    data["bg_stats"] = sample_stats(data["bg_ms"])
    data["live_stats"] = sample_stats(data["live_ms"])
    print(
        f"  v1.1.0 PowerShell: switch {data['switch_stats']['median_ms']:7.2f} ms  "
        f"bg {data['bg_stats']['median_ms']:6.2f} ms  live {data['live_stats']['median_ms']:6.2f} ms  "
        f"(profile load {data['load_ms']:.2f} ms)"
    )
    return data


def sample_stats(values: list[float]) -> dict[str, float]:
    sample = Sample()
    for value in values:
        sample.add(value)
    return sample.stats()


def prompt_hot_path(runs: int, out_name: str = "v2prompt-results.json") -> dict[str, object]:
    out = RESULTS / out_name
    v2_env, _ = envs()
    subprocess.run(
        [
            "pwsh",
            "-NoProfile",
            "-File",
            str(PS_SCRIPTS / "v2_prompt_bench.ps1"),
            "-Runs",
            str(runs),
            "-Out",
            str(out),
        ],
        env=v2_env,
        check=True,
    )
    data = json.loads(out.read_text(encoding="utf-8-sig"))
    print(f"  v2 pwsh prompt hook ({runs} calls): {data['per_prompt_us']:.2f} us/prompt")
    return data


# ------------------------------------------------------------------- metadata


def out(command: list[str], cwd: Path | None = None, timeout: int = 30) -> str:
    try:
        return subprocess.run(
            command, cwd=cwd, capture_output=True, text=True, check=True, timeout=timeout
        ).stdout.strip()
    except Exception:  # noqa: BLE001
        return "unknown"


V2_COMMIT_OVERRIDE: str | None = None


def collect_meta() -> dict[str, object]:
    cpu = out(
        [
            "pwsh",
            "-NoProfile",
            "-Command",
            "(Get-CimInstance Win32_Processor | Select-Object -First 1 -ExpandProperty Name)",
        ]
    )
    pwsh_version = out(
        ["pwsh", "-NoProfile", "-Command", "$PSVersionTable.PSVersion.ToString()"]
    )
    v1_version = json.loads((V1_TREE / "version.json").read_text(encoding="utf-8"))
    v1_payload = sum(p.stat().st_size for p in V1_TREE.rglob("*") if p.is_file())
    return {
        "date": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "machine": cpu,
        "v2_version": out([str(V2_BIN), "--version"]),
        "cpu_cores": os.cpu_count(),
        "memory_gb": round(psutil.virtual_memory().total / 1024**3, 1),
        "os": platform.platform(),
        "python": sys.version.split()[0],
        "pwsh": pwsh_version,
        "rustc": out(["rustc", "--version"]),
        "v2_commit": V2_COMMIT_OVERRIDE
        or out(["git", "rev-parse", "--short", "HEAD"], cwd=REPO),
        "v1_commit": out(["git", "rev-parse", "--short", "main"], cwd=REPO),
        "v1_version": v1_version["version"],
        "v2_binary_bytes": V2_BIN.stat().st_size,
        "v1_payload_bytes": v1_payload,
    }


# --------------------------------------------------------------------- tables


def attach_v1(results: list[dict[str, object]], label: str, stats: dict[str, float], note: str) -> None:
    for row in results:
        if row["label"] == label:
            row["v1"] = stats
            row["v1_note"] = note
            row["speedup"] = stats["median_ms"] / max(row["median_ms"], 0.001)  # type: ignore[index]
            return
    raise KeyError(label)


def e2e_table(results: list[dict[str, object]]) -> str:
    lines = [
        "| scenario | median | p90 | min | max | peak RSS |",
        "| :--- | ---: | ---: | ---: | ---: | ---: |",
    ]
    for row in results:
        lines.append(
            f"| {row['label']} | {row['median_ms']:.2f} ms | {row['p90_ms']:.2f} ms "
            f"| {row['min_ms']:.2f} ms | {row['max_ms']:.2f} ms | {row['rss_mb']:.1f} MB |"
        )
    return "\n".join(lines)


def comparison_table(results: list[dict[str, object]]) -> str:
    lines = [
        "| scenario | v2 median | v2 p90 | v1.1.0 PowerShell median | v1.1.0 p90 | ratio | scope note |",
        "| :--- | ---: | ---: | ---: | ---: | ---: | :--- |",
    ]
    for row in results:
        v1 = row.get("v1")
        if not v1:
            continue
        ratio = row["speedup"]  # type: ignore[index]
        label = f"{ratio:.2f}x faster" if ratio >= 1 else f"{1 / ratio:.2f}x slower"
        lines.append(
            f"| {row['label']} | {row['median_ms']:.2f} ms | {row['p90_ms']:.2f} ms "
            f"| {v1['median_ms']:.2f} ms | {v1['p90_ms']:.2f} ms | {label} | {row['v1_note']} |"
        )
    return "\n".join(lines)


# ---------------------------------------------------------------------- main


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--runs", type=int, default=15)
    parser.add_argument("--prompt-runs", type=int, default=3000)
    parser.add_argument("--out", type=Path, default=RESULTS)
    parser.add_argument("--v2-bin", type=Path, default=None)
    parser.add_argument("--v2-commit", default=None, help="short commit label for a non-HEAD binary")
    parser.add_argument("--out-prefix", default="e2e-windows")
    parser.add_argument("--skip-v1", action="store_true")
    args = parser.parse_args()

    global V2_BIN, V2_COMMIT_OVERRIDE
    if args.v2_bin is not None:
        V2_BIN = args.v2_bin
    V2_COMMIT_OVERRIDE = args.v2_commit

    # Keep the benchmark above background desktop apps on a busy workstation.
    try:
        psutil.Process().nice(psutil.HIGH_PRIORITY_CLASS)
    except (AttributeError, psutil.Error):
        pass

    prepare()
    v2_env, _ = envs()
    seed_v2(v2_env)

    print(f"measuring ({args.runs} runs each, 2 warmups):")
    results: list[dict[str, object]] = []
    results.append(cold_first_switch(v2_env))
    seed_v2(v2_env)

    results.append(
        measure_v2("version / startup floor", [[str(V2_BIN), "--version"]], args.runs, v2_env)
    )
    results.append(
        measure_v2("list themes", [[str(V2_BIN), "theme", "list", "--json"]], args.runs, v2_env)
    )
    results.append(
        measure_v2("read active theme", [[str(V2_BIN), "status", "--json"]], args.runs, v2_env)
    )
    results.append(
        measure_v2("shell init payload (pwsh)", [[str(V2_BIN), "shell-init", "pwsh"]], args.runs, v2_env)
    )

    use_variants = (
        ("switch theme (all adapters)", []),
        ("switch theme (Windows Terminal only)", ["--only", "windows-terminal"]),
        ("switch theme (Ghostty only)", ["--only", "ghostty"]),
    )
    for label, extra in use_variants:
        alternate = [
            [str(V2_BIN), "use", THEMES[index % 2], *extra, "-q"] for index in range(2)
        ]
        results.append(measure_v2(label, alternate[0], args.runs, v2_env, alternate=alternate))

    bg_alternate = [
        [str(V2_BIN), "bg", value, "-q"] for value in ("0.85", "0.75")
    ]
    results.append(
        measure_v2(
            "background opacity", bg_alternate[0], args.runs, v2_env, alternate=bg_alternate
        )
    )
    live_alternate = [
        [str(V2_BIN), "live", value, "-q"] for value in ("off", "on")
    ]
    results.append(
        measure_v2(
            "live shader toggle", live_alternate[0], args.runs, v2_env, alternate=live_alternate
        )
    )

    v1: dict[str, object] | None = None
    if not args.skip_v1:
        print("\nmeasuring v1.1.0 PowerShell baseline (in-process):")
        v1 = v1_bench(args.runs, f"{args.out_prefix}-v1ps.json")
        attach_v1(
            results,
            "switch theme (Windows Terminal only)",
            v1["switch_stats"],
            "both write Windows Terminal; v1 also re-applies shell env in-process",
        )
        attach_v1(
            results,
            "background opacity",
            v1["bg_stats"],
            "v1 `termbg` writes Windows Terminal only; v2 `bg` applies all detected adapters",
        )
        attach_v1(
            results,
            "live shader toggle",
            v1["live_stats"],
            "v1 `live` writes Windows Terminal only; v2 `live` applies all detected adapters",
        )

    print("\nmeasuring v2 pwsh prompt hook:")
    prompt = prompt_hot_path(args.prompt_runs, f"{args.out_prefix}-prompt.json")
    meta = collect_meta()

    payload = {
        "meta": meta,
        "results": results,
        "v1_powershell": v1,
        "prompt_hook": prompt,
    }
    args.out.mkdir(parents=True, exist_ok=True)
    out_json = args.out / f"{args.out_prefix}.json"
    out_md = args.out / f"{args.out_prefix}.md"
    out_json.write_text(json.dumps(payload, indent=2, ensure_ascii=False), encoding="utf-8")
    table = e2e_table(results)
    out_md.write_text(table + "\n", encoding="utf-8")
    print()
    print(table)
    print()
    print(comparison_table(results))
    print(f"\nwrote {out_json} and {out_md.name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
