# Contributing to Kiseki Terminal v2

[简体中文](./CONTRIBUTING.md) · **English**

Thank you for helping build **Kiseki Terminal**! Whether you are reporting bugs, adding new terminal/tool adapters, polishing shaders, improving translations, or authoring community theme packs, contributions are welcome.

---

## Core Engineering Guardrails (Read Before Opening a PR)

Please keep the project's architectural invariants intact (see [docs/rfc/README.md](./docs/rfc/README.md)):

1. **Never hijack host behavior**: Kiseki manages **visual layers only** (colors, fonts, wallpapers, shaders, prompt appearance, Fastfetch, command syntax highlighting). Never emit `alias ls/cat/grep/cd`, keybindings (`bindkey` / `keybind` / `Set-PSReadLineKeyHandler`), `shell-integration`, `command`, or `working-directory`.
2. **Core switch path stays offline and never invokes package managers**: `use / apply / status / doctor` must remain 100% offline and never run `brew` / `apt` / `winget`; read-only HTTPS community Gallery calls stay isolated in `kiseki-gallery` (RFC-0005 & RFC-0006).
3. **All file side effects go through `Platform` & `kiseki-tx`**: Adapters are pure planners returning declarative `FileOperation` values—never call `std::fs::write` directly—so symlink preservation, read-only `render-only` downgrade, `--dry-run`, and atomic rollback hold universally.
4. **Zero-script security sandbox**: Theme packs forbid all executable scripts (`.sh`/`.ps1`/`.py`/`.lua`/`.js`), symlinks, executable prompt `command` segments, and unvalidated shaders.
5. **Bilingual parity (`zh` / `en`)**: New user-facing CLI/TUI strings should provide both Chinese and English copy via `Lang`, and new Gallery/website strings should keep both locales aligned.

---

## Local Development Environment

### Prerequisites

- **Rust**: `1.90+` (with `clippy` and `rustfmt`; pinned to `1.90.0` by `rust-toolchain.toml`)
- **Node.js**: `22+` (for release manifest & Gallery registry scripts)
- **Bun** (optional, required only when editing `site/`)

### Workspace Layout (13 Crates)

| Crate | Responsibility |
| :--- | :--- |
| `kiseki-types` | Domain primitives: `Color` (sRGB/OKLCH/WCAG), `ThemeId`, `RenderingProfile`, `CapabilityFlags`, `EnvContext`, `Lang` / `LocalizedText` |
| `kiseki-schema` | Strongly typed `manifest.json` / `tokens.json` models, L1→L2 derivation, 5-layer resolution, WCAG contrast checks |
| `kiseki-shader` | Parameterized GLSL/HLSL macro preprocessing, embedded `naga` static compilation & TDR complexity budgets |
| `kiseki-compiler` | Pure functional compilers turning `ResolvedTheme` into terminal, shell, prompt, Fastfetch & Tier 2 artifacts |
| `kiseki-platform` | `Platform` trait, `SystemPlatform` / `MockPlatform`, path resolution, symlink-safe atomic IO, locks, fonts, locale & deps probing |
| `kiseki-adapters` | Tier 1 (terminals/shells/prompt/Fastfetch) & Tier 2 (opt-in tools) declarative `Adapter` implementations |
| `kiseki-tx` | 6-stage transaction engine: locking, validation, journal snapshots, per-target apply/rollback, `doctor` diagnostics |
| `kiseki-state` | `config.toml`, `state.json`, `state.gen`, and crash-recoverable preview state |
| `kiseki-pkg` | Bundled official themes, strict theme pack validator, `theme init` scaffolding & v1 migration |
| `kiseki-gallery` | Synchronous community Gallery client (`ureq + rustls`, ETag/TTL cache, traversal-safe `.tar.gz` unpacking, install & update) |
| `kiseki-tui` | Bilingual Ratatui interactive theme picker (with lazy `Tab` Gallery view) and `kiseki init` wizard |
| `kiseki-cli` | Main `kiseki` binary, bilingual UI & runtime `--help`, parallel dependency installer, and `--json` contract |
| `kiseki-bench` | Engine micro-benchmarks |

### Verification Commands

```bash
# Run all Rust unit and integration tests
cargo test --workspace

# Static lints (CI enforces -D warnings)
cargo clippy --workspace --all-targets -- -D warnings

# Validate install scripts & registry scripts
sh -n scripts/install.sh
cd infra/kiseki-themes && node --test scripts/entries.test.mjs && cd ../..
node --check scripts/release/render-deps.mjs
node --check scripts/release/render-manifests.mjs

# Build & typecheck website (if site/ was modified)
cd site && bun install --frozen-lockfile && bun run build
```

---

## Adding a Terminal or Tool Adapter

1. **Add a pure compiler in `kiseki-compiler`**:
   - Register the relative artifact path in `crates/kiseki-compiler/src/artifact.rs`.
   - Implement deterministic rendering + static `lint()` (no non-visual keys or commands) and wire it into `compile()`.
2. **Implement `Adapter` in `kiseki-adapters`**:
   - Choose `Tier1Managed` or `Tier2OptInArtifact`.
   - Avoid slow subprocesses inside `detect()` to keep `kiseki status` sub-10ms.
   - Handle `--render-only`, read-only files/symlinks, SSH suppression, and symmetric `plan_unhook()`.
   - Register in `AdapterRegistry::standard()`.
3. **Add `MockPlatform` tests**:
   - Cover `detect`, `plan` (normal / read-only / SSH), `validate`, `reload`, and `plan_unhook`, plus `kiseki-tx` rollback if introducing a new `FileOperation`.
4. **Update docs**: Keep [README.md](./README.md), [README.en.md](./README.en.md), [docs/guides/](./docs/guides/README.md), and `site/src/data/docs.ts` synchronized.

---

## Authoring & Sharing Community Themes

See [docs/COMMUNITY_THEMES.en.md](./docs/COMMUNITY_THEMES.en.md) for the complete authoring guide:

```bash
kiseki theme init my-theme --with-shader
kiseki theme validate ./my-theme
kiseki theme install ./my-theme
kiseki use my-theme
```

When submitting to Kiseki Gallery (`nerv-base/kiseki-themes`), provide both `description.en` and `description.zh` in `data/themes/<id>.yml` so both English and Chinese users get rich localized descriptions and cross-language search.

---

## PR Workflow

1. Branch off `v2` (e.g., `feat/adapter-foot`, `fix/kitty-tint`).
2. Follow Conventional Commits (`feat(...)` / `fix(...)` / `docs(...)` / `perf(...)`).
3. Ensure `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` pass locally.
4. Complete the checklist in [.github/PULL_REQUEST_TEMPLATE.md](./.github/PULL_REQUEST_TEMPLATE.md).
