# 08 · 故障排查、v1 迁移与常见问题

**简体中文** · [English](./troubleshooting.en.md) · [返回指南目录](./README.md) · [在线版](https://kisekiterm.dev/#docs/faq)

Kiseki v2 每次写入宿主配置都带有原子事务快照与自动诊断能力。如果遇到渲染异常、字体未生效、配置冲突或从旧版 v1 升级，可按本章快速定位与恢复。

---

## 1. 诊断、回滚与安全逃生三件套

```bash
# 1. 全链路体检（路径权限、字体、外部依赖、Shader naga 校验、Agent 与宿主配置）
kiseki doctor

# 自动修复过期文件锁与意外中断遗留的预览会话
kiseki doctor --fix

# 2. 查看历史事务并一键回滚
kiseki rollback --list
kiseki rollback                 # 回滚上一次切换
kiseki rollback <tx-id>         # 回滚到指定事务快照

# 3. 紧急安全逃生（强制切到 static 模式、关闭动态 Shader、修复损坏挂载）
kiseki recover --safe
kiseki recover --safe --rollback

# 4. 彻底卸载（默认仅干净摘除所有宿主挂载；加 --purge 删除本地主题、配置与日志）
kiseki uninstall
kiseki uninstall --purge
```

---

## 2. 从 Kiseki v1 平滑迁移到 v2

Kiseki v2 内置了可逆的 v1 迁移工具，会先对旧配置制作完整只读备份，再自动摘除旧版 Shell 钩子与旧版全局命令 shim、迁入个人偏好：

```bash
# 先以只读方式预览迁移计划（不做任何写入）
kiseki migrate

# 确认无误后执行迁移（会自动先做完整备份）
kiseki migrate --apply
```

> 提示：运行 `kiseki init` 时也会自动检测旧版 v1 并引导执行相同流程。

---

## 3. 常见问题（FAQ）

### 会修改我的 `ls` / `cat` / `cd` 别名、Vim 键位或强制卸载 Starship 吗？
**绝对不会。** v2 只接管视觉外观层（配色、字体、壁纸、Shader、Prompt 视觉、Fastfetch 与命令语法高亮色板），彻底移除了所有命令别名覆写、键位改写与 `zoxide` 劫持。如果检测到你已有 Starship 或 Oh My Posh 配置，`kiseki init` 会显式让你选择保留或仅输出配色片段（`palette-only`）。

### Windows 上安装或 `kiseki init` 后，新开 PowerShell 窗口没有加载配置？
先运行 `kiseki doctor` 区分两种常见原因：
1. **还没运行 `kiseki init`**：一键安装脚本只安装 `kiseki.exe` 与依赖，尚未往 `$PROFILE` 写入 `# >>> kiseki >>>` 标记块。若 `doctor` 提示 Profile 缺少标记块，直接运行 `kiseki init` 即可。
2. **PowerShell 执行策略（Execution Policy）拦截了 `.ps1`**：Windows PowerShell 5.1 默认策略为 `Restricted`（PowerShell 7 常见为 `RemoteSigned`），会阻止新窗口加载 `Microsoft.PowerShell_profile.ps1` 与 `generated\env.ps1`。可分别在 `powershell.exe` 和 `pwsh.exe` 中运行 `Get-ExecutionPolicy -List` 查看：
   - **无组策略锁定时（推荐，仅改当前用户，无需管理员，不碰 `LocalMachine`）**：
     ```powershell
     Set-ExecutionPolicy RemoteSigned -Scope CurrentUser
     ```
   - **若组策略（`MachinePolicy` / `UserPolicy`）锁定为 `Restricted` / `AllSigned`**，`CurrentUser` 无法覆盖组策略；可改用仅影响当前进程的启动方式（**不要加 `-NoProfile`**，否则不会加载个人 Profile）：
     ```powershell
     powershell.exe -ExecutionPolicy Bypass
     # 或 PowerShell 7：
     pwsh.exe -ExecutionPolicy Bypass
     ```
   - **若已是 `RemoteSigned` 但文件带网络标记（`Zone.Identifier` / MOTW）**：Kiseki 写入 Profile 与 `generated\env.ps1` 后会自动清除网络标记；若是后续从网络拷贝覆盖的文件，可运行 `Unblock-File $PROFILE` 或 `kiseki doctor --fix`。
   - Kiseki 不会擅自修改系统级策略，也不会改动 Windows Terminal 的 `commandline`。

### 切完主题后字体没生效或图标显示为方块怎么办？
1. 运行 `kiseki fonts status` 检查当前主题声明的字体是否已在本机就绪。
2. 如缺失字体，执行 `kiseki fonts install theme`（或 `kiseki fonts install all`）并行安装开源 Nerd Font / CJK 字体。
3. 确认你没有之前开启过字体锁定（运行 `kiseki status` 查看 `fontLocked`，如需解锁执行 `kiseki font --unlock`）。
4. 在 Windows 或 macOS 上新安装字体后，部分终端需要完全重启一次进程才能刷新系统字体缓存。

### 动态 Shader 卡顿、黑屏，或在某台 GPU 上报错怎么处理？
1. 立即执行 `kiseki live off`（切至静态壁纸）或 `kiseki recover --safe` 恢复正常显示。
2. 如果笔记本续航或集显负载偏高，可切换为节能档 `kiseki profile eco`。
3. 运行 `kiseki doctor` 查看具体的 `naga` Shader 校验或宿主配置告警。

### Coding Agent 启用后把终端壁纸和 Shader 盖住了？
因为部分 Coding Agent TUI 默认会刷实心背景色（`SGR 48`）。运行：

```bash
kiseki agent surface transparent
```

该命令适用于 OpenCode、Pi、Claude Code、Gemini CLI、Codex 和 agy v1.6.1+ 等。若 agy 仍显示旧配色，请确认已在 `kiseki agent targets` 中勾选 `agy`，再执行 `/theme kiseki`。旧版 agy 可在 `~/.gemini/antigravity-cli/settings.json` 中设置 `"colorScheme": "terminal"`。

### 国内网络下载安装脚本、字体或社区主题较慢怎么办？
- `kisekiterm.dev` 会自动将中国大陆流量分流至 EdgeOne 加速节点；你也可以显式强制指定国内镜像：
  ```bash
  KISEKI_MIRROR=cn kiseki deps install
  KISEKI_MIRROR=cn kiseki update
  ```
- 如果需要给社区市场的 GitHub 源码归档配置加速代理，可在 `config.toml` 中设置：
  ```toml
  [gallery]
  githubProxy = "https://your-mirror.example/"
  ```

### 如何用 `kiseki` 在 Nix / Home Manager / 只读 Dotfiles 下工作？
遇只读文件或符号链接时引擎会自动降级并保留链接不破坏；也可以直接设置 `renderOnly = true`（或传 `--render-only`），让 Kiseki 只维护 `<kiseki_config>/generated/` 产物目录，由你的 dotfiles 自行引用。详见 [05 · 生态工具与 Nix / Dotfiles 集成指南](./ecosystem.md)。

### 为什么在 SSH 远程会话中执行 `kiseki use` 没有改本机桌面终端？
Kiseki 检测到 SSH 会话后会自动抑制对本机桌面终端配置的写入和信号重载，避免误操作或向不存在的终端发信号；Shell 配色环境变量与 `generated/` 产物仍会正常更新。
