# 08 · Troubleshooting, v1 Migration & FAQ

[简体中文](./troubleshooting.md) · **English** · [Guides Index](./README.md) · [Web Docs](https://kisekiterm.dev/#docs/faq)

Every host write in Kiseki v2 is backed by an atomic transaction journal and full self-diagnostics. Use this guide to troubleshoot rendering issues, fonts, Coding Agent compositing, v1 migrations, or recovery.

---

## 1. Diagnose, Rollback & Safe Recovery

```bash
# 1. End-to-end diagnostics (paths, fonts, deps, naga shaders, agents & host configs)
kiseki doctor

# Automatically clear stale locks and crashed preview sessions
kiseki doctor --fix

# 2. List recorded snapshots and roll back atomically
kiseki rollback --list
kiseki rollback                 # Restore previous transaction
kiseki rollback <tx-id>         # Restore a specific transaction ID

# 3. Safe escape hatch (forces static profile, disables shaders & repairs state)
kiseki recover --safe
kiseki recover --safe --rollback

# 4. Clean uninstall (detaches all host mounts; --purge also removes local data)
kiseki uninstall
kiseki uninstall --purge
```

---

## 2. Migrating from Kiseki v1

Kiseki v2 includes a reversible v1 migrator that captures a complete read-only backup before detaching legacy hooks/shims and migrating preferences:

```bash
# Preview the migration plan without touching disk
kiseki migrate

# Execute migration (takes a full read-only backup first)
kiseki migrate --apply
```

> `kiseki init` also detects legacy v1 installations automatically and walks you through the same flow.

---

## 3. Frequently Asked Questions (FAQ)

### Does Kiseki override `ls`/`cat`/`cd` aliases, Vim keybindings, or uninstall Starship?
**Never.** Kiseki v2 strictly manages the visual layer (colors, fonts, wallpapers, shaders, prompt appearance, Fastfetch, and command syntax highlighting). All alias overrides, keybinding changes, and `zoxide` hooks were removed. Existing Starship or Oh My Posh configs are explicitly protected during `kiseki init` (`palette-only` or `disabled`).

### On Windows, why doesn't a new PowerShell window load Kiseki after install or `kiseki init`?
Run `kiseki doctor` first to separate two distinct causes:
1. **`kiseki init` has not been run yet**: the installer only provisions `kiseki.exe` and dependencies; it does not write the `# >>> kiseki >>>` marker block to `$PROFILE`. If `doctor` reports a missing marker block, run `kiseki init`.
2. **PowerShell Execution Policy blocks `.ps1` scripts**: Windows PowerShell 5.1 defaults to `Restricted` (while PowerShell 7 is commonly `RemoteSigned`), which prevents new windows from running `Microsoft.PowerShell_profile.ps1` and `generated\env.ps1`. Check `Get-ExecutionPolicy -List` in both `powershell.exe` and `pwsh.exe`:
   - **When not locked by Group Policy (recommended — `CurrentUser` only, no admin required, never touches `LocalMachine`)**:
     ```powershell
     Set-ExecutionPolicy RemoteSigned -Scope CurrentUser
     ```
   - **When Group Policy (`MachinePolicy` / `UserPolicy`) locks the policy to `Restricted` or `AllSigned`**, `CurrentUser` cannot override it. Use a process-level override instead (**do NOT add `-NoProfile`**, or your personal profile will not load):
     ```powershell
     powershell.exe -ExecutionPolicy Bypass
     # or PowerShell 7:
     pwsh.exe -ExecutionPolicy Bypass
     ```
   - **When policy is `RemoteSigned` and a copied/downloaded script carries Mark of the Web (`Zone.Identifier`)**: Kiseki automatically clears `Zone.Identifier` after writing your profile and `generated\env.ps1`. If a file is re-marked later, run `Unblock-File $PROFILE` or `kiseki doctor --fix`.
   - Kiseki never changes machine-wide execution policy without consent and never modifies Windows Terminal's `commandline`.

### Fonts didn't change or Nerd Font icons render as boxes?
1. Run `kiseki fonts status` to verify the active theme's fonts are installed locally.
2. Run `kiseki fonts install theme` (or `kiseki fonts install all`) to download missing open-source fonts in parallel.
3. Check `kiseki status` to ensure font lock isn't active (`kiseki font --unlock` to unlock).
4. On Windows and macOS, fully restart your terminal app once after installing new fonts so the OS font cache refreshes.

### Live shaders feel slow, blank, or misbehave on a GPU?
1. Run `kiseki live off` (keeps wallpaper in static mode) or `kiseki recover --safe` for immediate recovery.
2. For battery life or integrated GPUs, use `kiseki profile eco`.
3. Run `kiseki doctor` to inspect exact `naga` shader or host config diagnostics.

### Why does my Coding Agent hide my terminal wallpaper and live shader?
Many Coding Agent TUIs paint opaque background cells (`SGR 48`) by default. Switch the Agent surface mode to transparent:

```bash
kiseki agent surface transparent
```

This enables transparent backgrounds for OpenCode, Pi, Claude Code, Gemini CLI, Codex and agy v1.6.1+. If agy still shows the previous colors, select `agy` in `kiseki agent targets` and run `/theme kiseki` in agy. On older versions set `"colorScheme": "terminal"` in `~/.gemini/antigravity-cli/settings.json`.

### Downloads or Gallery installs feel slow on my network?
- `kisekiterm.dev` automatically routes China traffic to EdgeOne and overseas traffic to Cloudflare R2. You can override explicitly:
  ```bash
  KISEKI_MIRROR=cn kiseki deps install
  KISEKI_MIRROR=global kiseki update
  ```
- For GitHub archive downloads in Kiseki Gallery, configure an optional proxy prefix in `config.toml`:
  ```toml
  [gallery]
  githubProxy = "https://your-mirror.example/"
  ```

### How does Kiseki work with Nix, Home Manager, or read-only dotfiles?
Kiseki preserves symlinks and automatically downgrades read-only host configs to `render-only`. You can also set `renderOnly = true` in `config.toml` (or pass `--render-only`) so Kiseki only updates `<kiseki_config>/generated/`. See [05 · Ecosystem & Nix / Dotfiles Guide](./ecosystem.en.md).

### Why didn't `kiseki use` modify my desktop terminal over SSH?
Kiseki detects SSH sessions and automatically suppresses desktop terminal config writes and reload signals while still updating shell palettes and `generated/` artifacts.
