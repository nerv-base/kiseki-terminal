#!/usr/bin/env sh
# Kiseki Terminal v2 standalone installer (macOS / Linux)
# Stage 1: Downloads, SHA-256-verifies and installs the `kiseki` binary.
# Stage 2: Hands off parallel tool & font installation with live progress bars
#          to `kiseki deps install`.
#
# Usage:
#   curl -fsSL https://kisekiterm.dev/install.sh | sh
#   curl -fsSL https://kisekiterm.dev/install.sh | KISEKI_LANG=en sh
#   curl -fsSL https://kisekiterm.dev/install.sh | KISEKI_CHANNEL=beta sh
#   curl -fsSL https://kisekiterm.dev/install.sh | KISEKI_MIRROR=cn sh
#   curl -fsSL https://kisekiterm.dev/install.sh | sh -s -- --channel beta --lang zh --skip-fonts

set -eu

REPO="${KISEKI_REPO:-nerv-base/kiseki-terminal}"
CN_ORIGIN="https://kiseki-dl.nerv-base.com"
GLOBAL_ORIGIN="https://dl.kisekiterm.dev"
EXPLICIT_DL_BASE="${KISEKI_DL_BASE:-}"
MIRROR_PREF="${KISEKI_MIRROR:-}"
INSTALL_DIR="${KISEKI_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${KISEKI_VERSION:-}"
CHANNEL_PREF="${KISEKI_CHANNEL:-}"
CONCURRENCY="${KISEKI_CONCURRENCY:-}"
LANG_PREF="${KISEKI_LANG:-}"
SKIP_FONTS=0
SHOW_HELP=0
INSTALL_LANG=""
LANG_EXPLICIT=0
INSTALL_CHANNEL="stable"
CHANNEL_EXPLICIT=0

normalize_lang() {
  raw="$(printf '%s' "${1:-}" | tr '[:upper:]' '[:lower:]')"
  base="${raw%%.*}"
  base="${base%%@*}"
  case "$base" in
    auto) printf 'auto' ;;
    zh|zh_*|zh-*|cn|chinese) printf 'zh' ;;
    en|en_*|en-*|english) printf 'en' ;;
    *) printf '' ;;
  esac
}

detect_system_lang() {
  for cand in "${LC_ALL:-}" "${LC_MESSAGES:-}" "${LANG:-}"; do
    norm="$(normalize_lang "$cand")"
    if [ "$norm" = "zh" ] || [ "$norm" = "en" ]; then
      printf '%s' "$norm"
      return 0
    fi
  done
  if [ "$(uname -s 2>/dev/null || true)" = "Darwin" ] && command -v defaults >/dev/null 2>&1; then
    apple_loc="$(defaults read -g AppleLocale 2>/dev/null || true)"
    norm="$(normalize_lang "$apple_loc")"
    if [ "$norm" = "zh" ] || [ "$norm" = "en" ]; then
      printf '%s' "$norm"
      return 0
    fi
  fi
  return 1
}

resolve_install_lang() {
  if [ -n "$LANG_PREF" ]; then
    norm="$(normalize_lang "$LANG_PREF")"
    if [ "$norm" = "zh" ] || [ "$norm" = "en" ]; then
      INSTALL_LANG="$norm"
      LANG_EXPLICIT=1
      return 0
    elif [ "$norm" = "auto" ]; then
      LANG_EXPLICIT=0
    else
      echo "Error: invalid --lang / KISEKI_LANG value '$LANG_PREF' (expected zh | en | auto)." >&2
      echo "错误：无效的语言参数 '$LANG_PREF'（支持 zh | en | auto）。" >&2
      exit 1
    fi
  fi

  if detected="$(detect_system_lang)"; then
    INSTALL_LANG="$detected"
    return 0
  fi

  # Auto-detection found no clear zh/en locale: prompt interactively when a TTY
  # is reachable (even under `curl ... | sh`), otherwise fall back to English.
  if [ "$SHOW_HELP" = 0 ] && [ -z "${CI:-}" ] && [ -r /dev/tty ] && [ -w /dev/tty ]; then
    printf '\n' >/dev/tty
    printf 'Select language / 请选择安装语言:\n' >/dev/tty
    printf '  1) 简体中文 (zh)\n' >/dev/tty
    printf '  2) English (en)\n' >/dev/tty
    printf 'Enter 1 or 2 [1]: ' >/dev/tty
    choice=""
    IFS= read -r choice </dev/tty || choice=""
    case "$(printf '%s' "$choice" | tr '[:upper:]' '[:lower:]')" in
      2|en|english)
        INSTALL_LANG="en"
        LANG_EXPLICIT=1
        ;;
      *)
        INSTALL_LANG="zh"
        LANG_EXPLICIT=1
        ;;
    esac
  else
    INSTALL_LANG="en"
  fi
}

msg() {
  if [ "$INSTALL_LANG" = "zh" ]; then
    printf '%s\n' "$1"
  else
    printf '%s\n' "$2"
  fi
}

err() {
  if [ "$INSTALL_LANG" = "zh" ]; then
    printf '%s\n' "$1" >&2
  else
    printf '%s\n' "$2" >&2
  fi
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --version|-v)
      VERSION="${2:-}"
      shift 2
      ;;
    --channel)
      CHANNEL_PREF="${2:-}"
      shift 2
      ;;
    --channel=*)
      CHANNEL_PREF="${1#--channel=}"
      shift
      ;;
    --install-dir|-d)
      INSTALL_DIR="${2:-}"
      shift 2
      ;;
    --mirror)
      MIRROR_PREF="${2:-}"
      shift 2
      ;;
    --concurrency|-j)
      CONCURRENCY="${2:-}"
      shift 2
      ;;
    --lang|-l)
      LANG_PREF="${2:-}"
      shift 2
      ;;
    --lang=*)
      LANG_PREF="${1#--lang=}"
      shift
      ;;
    --skip-fonts)
      SKIP_FONTS=1
      shift
      ;;
    --help|-h)
      SHOW_HELP=1
      shift
      ;;
    *)
      echo "Unknown option / 未知参数: $1" >&2
      exit 1
      ;;
  esac
done

resolve_install_channel() {
  if [ -z "$CHANNEL_PREF" ]; then
    INSTALL_CHANNEL="stable"
    CHANNEL_EXPLICIT=0
    return 0
  fi
  norm_ch="$(printf '%s' "$CHANNEL_PREF" | tr '[:upper:]' '[:lower:]')"
  case "$norm_ch" in
    stable|release)
      INSTALL_CHANNEL="stable"
      CHANNEL_EXPLICIT=1
      ;;
    beta|prerelease|pre)
      INSTALL_CHANNEL="beta"
      CHANNEL_EXPLICIT=1
      ;;
    *)
      err "错误：无效的 --channel / KISEKI_CHANNEL 参数 '$CHANNEL_PREF'（支持 stable | beta）。" \
          "Error: invalid --channel / KISEKI_CHANNEL value '$CHANNEL_PREF' (expected stable | beta)."
      exit 1
      ;;
  esac
}

resolve_install_lang
resolve_install_channel

if [ "$SHOW_HELP" = 1 ]; then
  if [ "$INSTALL_LANG" = "zh" ]; then
    cat <<'USAGE_ZH'
Kiseki Terminal v2 独立安装脚本

选项:
  -l, --lang <zh|en|auto>   安装与界面语言（也可通过 KISEKI_LANG 设置）
      --channel <stable|beta> 更新渠道：stable（正式版，默认）或 beta（测试版，也可通过 KISEKI_CHANNEL 设置）
  -v, --version <tag>       安装指定发布标签（例如 v2.0.0-beta.2）
  -d, --install-dir <dir>   安装目录（默认 ~/.local/bin）
      --mirror <cn|global>  优先下载镜像区域
  -j, --concurrency <N>     并行依赖下载线程数（1-16，默认 8）
      --skip-fonts          跳过全部 4 族主题字体下载
  -h, --help                显示此帮助信息
USAGE_ZH
  else
    cat <<'USAGE_EN'
Kiseki Terminal v2 Installer

Options:
  -l, --lang <zh|en|auto>   Installer & CLI language (also via KISEKI_LANG)
      --channel <stable|beta> Release channel: stable (default) or beta (also via KISEKI_CHANNEL)
  -v, --version <tag>       Install a specific release tag (e.g. v2.0.0-beta.2)
  -d, --install-dir <dir>   Installation directory (default: ~/.local/bin)
      --mirror <cn|global>  Preferred download mirror region
  -j, --concurrency <N>     Parallel dependency download workers (1-16, default: 8)
      --skip-fonts          Skip all four font families
  -h, --help                Show this help message
USAGE_EN
  fi
  exit 0
fi

normalize_origin() {
  val="${1%/}"
  case "$val" in
    */releases) val="${val%/releases}" ;;
  esac
  printf '%s' "$val"
}

is_loopback_origin() {
  rest="${1#http://}"
  rest="${rest#https://}"
  case "$rest" in
    127.0.0.1*|localhost*|\[::1\]*) return 0 ;;
    *) return 1 ;;
  esac
}

build_mirror_origins() {
  ordered=""
  explicit_all_loopback=1
  has_explicit=0

  add_origin() {
    cand="$(normalize_origin "$1")"
    [ -n "$cand" ] || return 0
    case " $ordered " in
      *" $cand "*) return 0 ;;
    esac
    ordered="${ordered:+$ordered }$cand"
  }

  if [ -n "$EXPLICIT_DL_BASE" ]; then
    old_ifs="$IFS"
    IFS=','
    for part in $EXPLICIT_DL_BASE; do
      cand="$(normalize_origin "$part")"
      [ -n "$cand" ] || continue
      has_explicit=1
      add_origin "$cand"
      if ! is_loopback_origin "$cand"; then
        explicit_all_loopback=0
      fi
    done
    IFS="$old_ifs"
    if [ "$has_explicit" = 1 ] && [ "$explicit_all_loopback" = 1 ]; then
      printf '%s' "$ordered"
      return 0
    fi
  fi

  if [ "$MIRROR_PREF" = "cn" ]; then
    add_origin "$CN_ORIGIN"
    add_origin "$GLOBAL_ORIGIN"
  elif [ "$MIRROR_PREF" = "global" ]; then
    add_origin "$GLOBAL_ORIGIN"
    add_origin "$CN_ORIGIN"
  else
    tz_offset="$(date +%z 2>/dev/null || true)"
    case "$tz_offset" in
      +0800)
        add_origin "$CN_ORIGIN"
        add_origin "$GLOBAL_ORIGIN"
        ;;
      *)
        add_origin "$GLOBAL_ORIGIN"
        add_origin "$CN_ORIGIN"
        ;;
    esac
  fi
  printf '%s' "$ordered"
}

need_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    err "错误：未找到必需命令 '$1'。" "Error: required command '$1' is not installed."
    exit 1
  fi
}

need_cmd curl
need_cmd tar

detect_target() {
  os="$(uname -s)"
  arch="$(uname -m)"

  case "$os" in
    Darwin) os_part="apple-darwin" ;;
    Linux)  os_part="unknown-linux-musl" ;;
    *)
      err "错误：不支持的操作系统 '$os'。Windows 请使用 install.ps1。" "Error: unsupported OS '$os'. On Windows, use scripts/install.ps1."
      exit 1
      ;;
  esac

  case "$arch" in
    arm64|aarch64) arch_part="aarch64" ;;
    x86_64|amd64)  arch_part="x86_64" ;;
    *)
      err "错误：不支持的 CPU 架构 '$arch'。" "Error: unsupported CPU architecture '$arch'."
      exit 1
      ;;
  esac

  printf '%s-%s' "$arch_part" "$os_part"
}

all_origins_loopback() {
  for origin in $MIRROR_ORIGINS; do
    if ! is_loopback_origin "$origin"; then
      return 1
    fi
  done
  [ -n "$MIRROR_ORIGINS" ]
}

resolve_version() {
  if [ -n "$VERSION" ]; then
    case "$VERSION" in
      *[!0-9A-Za-z.+v-]*)
        err "错误：无效的发布标签 '$VERSION'。" "Error: invalid release tag '$VERSION'."
        return 1
        ;;
      v*) printf '%s' "$VERSION" ;;
      *)  printf 'v%s' "$VERSION" ;;
    esac
    return
  fi

  # Try mirrors in priority order, then fall back to the GitHub API.
  if [ "$INSTALL_CHANNEL" = "beta" ]; then
    pointer_paths="releases/prerelease.json releases/latest.json"
  else
    pointer_paths="releases/latest.json"
  fi

  for pointer in $pointer_paths; do
    for origin in $MIRROR_ORIGINS; do
      tag="$(curl -fsSL --connect-timeout 5 --max-time 8 "${origin}/${pointer}" 2>/dev/null | sed -nE 's/.*"tag":[[:space:]]*"([^"]+)".*/\1/p' | head -n 1 || true)"
      case "$tag" in
        *[!0-9A-Za-z.+-]*|'') ;;
        v2.*) printf '%s' "$tag"; return ;;
      esac
    done
  done

  if all_origins_loopback; then
    err "错误：无法从配置的本地镜像解析发布标签。" "Error: could not resolve release tag from configured local mirror."
    return 1
  fi

  # Fetch latest published v2 release tag (never falls back to branch archives)
  api_url="https://api.github.com/repos/${REPO}/releases"
  releases_json="$(curl -fsSL --connect-timeout 10 --max-time 30 "$api_url")"
  if [ "$INSTALL_CHANNEL" = "stable" ]; then
    tag="$(printf '%s\n' "$releases_json" | grep -E '"tag_name":[[:space:]]*"v2\.[0-9]+\.[0-9]+"' | head -n 1 | sed -E 's/.*"tag_name":[[:space:]]*"([^"]+)".*/\1/' || true)"
  else
    tag=""
  fi
  if [ -z "$tag" ]; then
    tag="$(printf '%s\n' "$releases_json" | grep -E '"tag_name":[[:space:]]*"v2\.' | head -n 1 | sed -E 's/.*"tag_name":[[:space:]]*"([^"]+)".*/\1/' || true)"
  fi
  if [ -z "$tag" ]; then
    err "错误：未找到 ${REPO} 已发布的 v2 版本。" "Error: no published v2 release found for ${REPO}."
    err "发布后可传入 KISEKI_VERSION=v2.0.0-beta.2，或从源码构建。" "Pass KISEKI_VERSION=v2.0.0-beta.2 once published, or build from source."
    exit 1
  fi
  printf '%s' "$tag"
}

download_meta() (
  url="$1" dest="$2"
  asset_name="${url##*/}"
  for origin in $MIRROR_ORIGINS; do
    if curl -fsSL --connect-timeout 5 --max-time 15 "${origin}/releases/${TAG}/${asset_name}" -o "$dest" 2>/dev/null; then
      return 0
    fi
    rm -f "$dest"
  done
  if all_origins_loopback; then
    return 1
  fi
  curl -fsSL --connect-timeout 10 --max-time 30 "$url" -o "$dest"
)

# Uses stall detection (--speed-limit/--speed-time) rather than a fixed total
# timeout, and renders a live progress bar when stderr is an interactive TTY
# (which stays true even when piped via `curl ... | sh`).
download_with_progress() (
  url="$1" dest="$2"
  asset_name="${url##*/}"
  use_bar=0
  if [ -t 2 ] && [ "${TERM:-}" != "dumb" ]; then
    use_bar=1
  fi

  for origin in $MIRROR_ORIGINS; do
    src="${origin}/releases/${TAG}/${asset_name}"
    if [ "$use_bar" = 1 ]; then
      if curl -fSL --progress-bar --connect-timeout 8 --speed-limit 1024 --speed-time 30 "$src" -o "$dest"; then
        return 0
      fi
    else
      if curl -fsSL --connect-timeout 8 --speed-limit 1024 --speed-time 30 "$src" -o "$dest" 2>/dev/null; then
        return 0
      fi
    fi
    rm -f "$dest"
  done

  if all_origins_loopback; then
    return 1
  fi

  if [ "$use_bar" = 1 ]; then
    curl -fSL --progress-bar --connect-timeout 10 --speed-limit 1024 --speed-time 45 "$url" -o "$dest"
  else
    curl -fsSL --connect-timeout 10 --speed-limit 1024 --speed-time 45 "$url" -o "$dest"
  fi
)

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum < "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 < "$1" | awk '{print $1}'
  else
    err "错误：未找到 'sha256sum' 或 'shasum'，无法校验下载完整性。" "Error: neither 'sha256sum' nor 'shasum' is available to verify download integrity."
    return 1
  fi
}

verify_sha256() (
  actual="$(sha256 "$1")" || return 1
  if [ -z "$2" ] || [ "$actual" != "$2" ]; then
    err "错误：$(basename "$1") 的 SHA-256 校验不匹配！" "Error: SHA-256 checksum mismatch for $(basename "$1")!"
    echo "  expected: $2" >&2
    echo "  actual:   $actual" >&2
    return 1
  fi
)

release_checksum() {
  awk -v name="$1" '$2 == name || $2 == "*" name { print $1; exit }' "$TMP_DIR/checksums.txt"
}

# Work in the destination directory so replacement is atomic and can be retried.
install_file() (
  src="$1" dest="$2" mode="$3"
  if cmp -s "$src" "$dest" && { [ "$mode" != 0755 ] || [ -x "$dest" ]; }; then
    return 0
  fi
  mkdir -p "$(dirname "$dest")" || return 1
  staged="$(mktemp "${dest}.tmp.XXXXXX")" || return 1
  trap 'rm -f "$staged"' 0
  cp "$src" "$staged" && chmod "$mode" "$staged" && mv -f "$staged" "$dest"
)

install_core() {
  archive="kiseki-${TAG}-${TARGET}.tar.gz"
  # A network failure has a distinct status (2) so an offline rerun can reuse a
  # previously verified installation of this exact tag.
  download_meta "${BASE_URL}/checksums.txt" "$TMP_DIR/checksums.txt" || return 2
  err "  ↓ 下载主程序 ${archive}..." "  ↓ Downloading ${archive}..."
  download_with_progress "${BASE_URL}/${archive}" "$TMP_DIR/$archive" || return 2
  verify_sha256 "$TMP_DIR/$archive" "$(release_checksum "$archive")" || return 1
  tar -xzf "$TMP_DIR/$archive" -C "$TMP_DIR" || return 1
  extracted_bin="$TMP_DIR/kiseki-${TAG}-${TARGET}/kiseki"
  if [ ! -f "$extracted_bin" ]; then
    extracted_bin="$TMP_DIR/kiseki"
  fi
  chmod +x "$extracted_bin" && "$extracted_bin" --version >/dev/null || return 1
  core_hash="$(sha256 "$extracted_bin")" || return 1
  install_file "$extracted_bin" "$INSTALL_DIR/kiseki" 0755 || return 1
  printf '%s\t%s\n' "$TAG" "$core_hash" > "$TMP_DIR/core.receipt" || return 1
  install_file "$TMP_DIR/core.receipt" "$INSTALL_DIR/.kiseki-release" 0644
}

use_installed_core() {
  [ -r "$INSTALL_DIR/.kiseki-release" ] || return 1
  IFS="$TAB" read -r installed_tag installed_hash < "$INSTALL_DIR/.kiseki-release" || return 1
  [ -n "$installed_tag" ] && { [ -z "$1" ] || [ "$1" = "$installed_tag" ]; } || return 1
  verify_sha256 "$INSTALL_DIR/kiseki" "$installed_hash" && "$INSTALL_DIR/kiseki" --version >/dev/null || return 1
  TAG="$installed_tag"
  msg "✓ 已保留安装验证过的 Kiseki ${TAG}（无法连接发布服务器）" "✓ Reusing verified Kiseki ${TAG} (release server unavailable)"
}

run_stage2_deps() {
  if "${INSTALL_DIR}/kiseki" --lang "$INSTALL_LANG" --version >/dev/null 2>&1; then
    set -- --lang "$INSTALL_LANG" deps install --version "$TAG" --repo "$REPO"
    if [ "$LANG_EXPLICIT" = 1 ]; then
      set -- "$@" --save-lang
    fi
  else
    set -- deps install --version "$TAG" --repo "$REPO"
  fi
  if [ -r "$TMP_DIR/checksums.txt" ]; then
    set -- "$@" --checksums "$TMP_DIR/checksums.txt"
  fi
  if [ -n "$MIRROR_PREF" ]; then
    set -- "$@" --mirror "$MIRROR_PREF"
  fi
  if [ -n "$EXPLICIT_DL_BASE" ]; then
    set -- "$@" --dl-base "$EXPLICIT_DL_BASE"
  fi
  if [ "$SKIP_FONTS" = 1 ]; then
    set -- "$@" --skip-fonts
  fi
  if [ -n "$CONCURRENCY" ]; then
    set -- "$@" --concurrency "$CONCURRENCY"
  fi
  if ! KISEKI_LANG="$INSTALL_LANG" "${INSTALL_DIR}/kiseki" "$@"; then
    err "✗ 部分依赖安装失败，可运行以下命令重试：" "✗ Some dependencies failed to install. Retry with:"
    printf '  %s deps install\n' "$(quote_path "$INSTALL_DIR/kiseki")" >&2
  fi
  if [ "$CHANNEL_EXPLICIT" = 1 ]; then
    # Persist explicit `--channel` / `KISEKI_CHANNEL` to config.toml (ignored gracefully on older binaries).
    KISEKI_LANG="$INSTALL_LANG" "${INSTALL_DIR}/kiseki" --quiet update channel "$INSTALL_CHANNEL" >/dev/null 2>&1 || true
  fi
}

# Quote a literal for the user's shell. Fish also interprets backslashes inside
# single quotes, while POSIX shells only need special handling for apostrophes.
quote_path() (
  if [ "${SHELL##*/}" = fish ]; then
    printf "'%s'" "$(printf '%s' "$1" | sed -e 's/\\/\\\\/g' -e "s/'/\\\\'/g")"
  else
    printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"
  fi
)

append_path_line() (
  profile=$1 line=$2
  if [ -f "$profile" ] && grep -Fqx -- "$line" "$profile"; then return 0; fi
  if { [ ! -e "$profile" ] || [ -f "$profile" ]; } &&
     mkdir -p "$(dirname "$profile")" &&
     printf '\n# Kiseki CLI\n%s\n' "$line" >> "$profile"; then
    msg "· 已将安装目录加入 ${profile}，新终端会自动加载。" "· Added the install directory to ${profile} for new terminals."
  else
    err "· 无法写入 ${profile}，可手动添加以下配置：" "· Could not update ${profile}. Add this line manually:"
    printf '  %s\n' "$line" >&2
  fi
)

configure_path() (
  # The current PATH may be temporary. The startup line guards its own insertion.
  # A colon separates PATH entries. Keep the exact executable usable even when
  # the caller chose a directory that cannot be represented in a PATH entry.
  case "$INSTALL_DIR" in *:*)
    err "· 目录包含冒号，无法加入 PATH。" "· The install directory contains a colon and cannot be added to PATH."
    return 0 ;;
  esac
  quoted=$(quote_path "$INSTALL_DIR")
  line="case \":\$PATH:\" in *:${quoted}:*) ;; *) export PATH=${quoted}:\"\$PATH\" ;; esac"
  case "${SHELL##*/}" in
    zsh) append_path_line "${ZDOTDIR:-$HOME}/.zshrc" "$line" ;;
    bash)
      for login in "$HOME/.bash_profile" "$HOME/.bash_login" "$HOME/.profile"; do
        [ -f "$login" ] && break
      done
      if [ ! -f "$login" ]; then login="$HOME/.bash_profile"; fi
      append_path_line "$login" "$line"
      append_path_line "$HOME/.bashrc" "$line"
      ;;
    fish)
      append_path_line "${XDG_CONFIG_HOME:-$HOME/.config}/fish/config.fish" \
        "contains -- ${quoted} \$PATH; or set -gx PATH ${quoted} \$PATH"
      ;;
    *) msg "· 请在 Shell 配置中将以下目录加入 PATH：${INSTALL_DIR}" "· Add ${INSTALL_DIR} to PATH in your shell's startup file." ;;
  esac
)

SHELL="${SHELL:-}"
case "$INSTALL_DIR" in /*) ;; *) INSTALL_DIR="$PWD/$INSTALL_DIR" ;; esac
TARGET="$(detect_target)"
TAB="$(printf '\t')"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' 0
trap 'exit 1' HUP INT TERM
MIRROR_ORIGINS="$(build_mirror_origins)"
PRIMARY_MIRROR="${MIRROR_ORIGINS%% *}"
msg "· 镜像源: ${PRIMARY_MIRROR#https://}（回退: GitHub）" "· Mirror: ${PRIMARY_MIRROR#https://} (fallback: GitHub)"

if TAG="$(resolve_version)"; then
  case "$TAG" in
    *-*)
      if [ "$INSTALL_CHANNEL" = "stable" ] && [ -z "$VERSION" ]; then
        msg "· 更新渠道: stable（尚无正式版，暂安装测试版 ${TAG}；正式版发布后自动切换）" \
            "· Update channel: stable (no GA release yet; installing prerelease ${TAG} until GA)"
      else
        msg "· 更新渠道: ${INSTALL_CHANNEL}（随时可用 'kiseki update channel' 切换）" \
            "· Update channel: ${INSTALL_CHANNEL} (change anytime with 'kiseki update channel')"
      fi
      ;;
    *)
      msg "· 更新渠道: ${INSTALL_CHANNEL}（随时可用 'kiseki update channel' 切换）" \
          "· Update channel: ${INSTALL_CHANNEL} (change anytime with 'kiseki update channel')"
      ;;
  esac
  msg "正在安装 Kiseki Terminal ${TAG} (${TARGET})..." "Installing Kiseki Terminal ${TAG} (${TARGET})..."
  BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"
  if install_core; then
    ver="$("${INSTALL_DIR}/kiseki" --version)"
    msg "✓ 已安装至 ${INSTALL_DIR}/kiseki (${ver})" "✓ Installed to ${INSTALL_DIR}/kiseki (${ver})"
  else
    result="$?"
    if [ "$result" != 2 ] || ! use_installed_core "$TAG"; then exit 1; fi
  fi
  run_stage2_deps
elif use_installed_core "$VERSION"; then
  err "✗ 无法连接发布服务器以检查依赖，请重跑安装脚本（见 https://kisekiterm.dev）。" "✗ Could not reach the release server to check dependencies; rerun the installer (see https://kisekiterm.dev)."
else
  exit 1
fi

configure_path

echo ""
msg "在当前终端运行以下命令启动初始化向导：" "Run this command in the current terminal to start the setup wizard:"
printf '  %s init\n' "$(quote_path "$INSTALL_DIR/kiseki")"
if "${INSTALL_DIR}/kiseki" --lang "$INSTALL_LANG" --version >/dev/null 2>&1; then
  KISEKI_LANG="$INSTALL_LANG" "${INSTALL_DIR}/kiseki" --lang "$INSTALL_LANG" deps || err "✗ 无法读取能力清单，可运行 kiseki deps 重试。" "✗ Could not read the capability list; run 'kiseki deps' to retry."
else
  "${INSTALL_DIR}/kiseki" deps || err "✗ 无法读取能力清单，可运行 kiseki deps 重试。" "✗ Could not read the capability list; run 'kiseki deps' to retry."
fi
if [ "$SKIP_FONTS" = 1 ]; then
  msg "· 本次未安装字体（已按 --skip-fonts 跳过）。" "· Fonts were skipped for this run (--skip-fonts)."
fi
