# 04 · 混搭、Shader 与字体定制

**简体中文** · [English](./customization.en.md) · [返回指南目录](./README.md) · [在线版](https://kisekiterm.dev/#docs/compose)

Kiseki v2 将每套主题拆分为 **5 个可独立组合的语义层**，并提供 5 档渲染配置、壁纸透明度调节以及带锁定保护的字体栈管理，让你可以把多套主题最喜欢的部分拼在一起，同时随时一键复位。

---

## 1. 统一 5 层语义架构（L1–L5）

| 层级 | 对应 `tokens.json` 键 | `kiseki compose` 标志 | 说明 |
| :--- | :--- | :--- | :--- |
| **L1** | `palette`（必填） | `--palette <id>` | 8 级背景色阶、主辅强调色、语义色、光标/选区色与 ANSI 16 色 |
| **L2** | `syntax` / `diff` / `ui` / `markdown` / `agent` | `--syntax <id>` | 19 项代码语法高亮、Diff、标签栏/边框 Chrome、Markdown 与 Agent 语义槽（省略时由 L1 在 OKLCH 空间确定性推导） |
| **L3** | `atmosphere` | `--atmosphere <id>` | 窗口透明度/模糊/Mica、壁纸路径/对齐/Code Safe Zone、GLSL/HLSL 动态 Shader |
| **L4** | `typography` | `--typography <id>` | 推荐字体栈（Font Catalog ID）、字号、行高与连字设置 |
| **L5** | `overrides` | `--overrides <id>` | 光标形状、6 套 Prompt 预设、fzf/eza 符号、Fastfetch 标题与单 Agent 白名单精修 |

### 按层混搭示例

```bash
# 用京都夜樱的柔粉配色与语法色，搭配 8-Bit 星空的流星 Shader 与壁纸
kiseki compose --palette kyoto-sakura --syntax kyoto-sakura --atmosphere starlight-8bit

# 保留当前配色与氛围，仅借用 NERV UNIT-02 的字体栈与战术风 Prompt
kiseki compose --typography nerv-eva --overrides nerv-eva

# 独立控制 Prompt 策略（或直接借用另一套主题的 Prompt 视觉）
kiseki compose --prompt shinkai-rain
kiseki compose --prompt palette-only
kiseki compose --prompt none

# 随时恢复纯正单主题（清空所有层覆盖）
kiseki compose --reset
```

---

## 2. 5 档渲染配置与动态 Shader

每个支持动态 Shader 的主题仅维护一套参数化模板，由 `kiseki-shader` 在编译期通过宏生成不同档位（并经内置 `naga` 与 TDR 预算检验）：

| 档位 | 说明 | 适用场景 |
| :--- | :--- | :--- |
| `balanced`（默认） | 完整视觉特效 + `kiseki_bg_mask()` 保护左侧代码清晰度 + 窄分屏自动淡出立绘 | 日常插电桌面开发 |
| `eco` | 降低粒子/采样循环密度，保持流畅氛围且大幅降低 GPU 占用 | 笔记本电池续航 |
| `ultra` | 满血动态特效与最高采样精度 | 高刷屏 / 演示录屏 |
| `static` | 完全关闭动态 Shader，保留配色、字体与静态壁纸 | 极致省电或仅需静态壁纸 |
| `accessibility` | 沿 OKLCH 亮度轴自动把前景色提升至 **WCAG AAA (7.0:1)**，同时关闭壁纸与 Shader | 高对比度可读性优先场景 |

```bash
# 查看当前主题声明支持的档位
kiseki profile

# 切换渲染档位
kiseki profile eco
kiseki profile balanced
kiseki profile ultra
kiseki profile static
kiseki profile accessibility

# 快捷开关动态 Shader（主题默认动态档 ↔ static）
kiseki live off
kiseki live on
kiseki live toggle
```

---

## 3. 壁纸透明度与 Code Safe Zone

- **Code Safe Zone**：官方主题在 `atmosphere.wallpaper.codeSafeZone` 中定义了文字主阅读区，Shader 编译期自动生成 `kiseki_bg_mask()` 与 `kiseki_narrow_factor()`，保证左侧代码不糊、窄分屏自动淡出右侧立绘。
- 随时按需微调或关闭壁纸（不影响配色与 Prompt）：

```bash
# 调淡壁纸至 18% 不透明度
kiseki bg 0.18

# 完全关闭壁纸（保留纯色背景）
kiseki bg off

# 恢复主题默认壁纸不透明度
kiseki bg reset
```

---

## 4. 字体栈定制与锁定保护

Kiseki 切主题时默认应用主题推荐的开源字体栈（自动匹配本机已装字体并补充 CJK / Nerd Font 回退，macOS 上按 `config.toml#dpiScale` 默认 `1.25×` 对齐 CoreText 字号观感）。

如果你更喜欢固定使用自己习惯的编程字体与字号：

```bash
# 按 Font Catalog ID 或本机字体名覆盖字体与字号
kiseki font jetbrains-mono-nf 13
kiseki font "Maple Mono NF CN" 12.5

# 锁定字体栈：以后切换任何主题都不会再改动你的字体
kiseki font --lock

# 也可以一条命令同时设置并锁定
kiseki font fira-code-nf 13 --lock

# 解除锁定，或彻底重置回主题默认字体
kiseki font --unlock
kiseki font reset
```

查看或按需安装 16+ 开源目录字体：

```bash
kiseki fonts status
kiseki fonts list
kiseki fonts install lxgw-wenkai-mono
```

---

## 5. Prompt 工具链定制（Oh My Posh & Starship）

Kiseki 托管的 Prompt 预设在第一行左侧内置 **32 个零命令执行（ADR-012）的原生工具链段**，并按触发特性分为三档：

- **Tier 1（默认开启）**：`rust`、`bun`、`deno`、`node`、`uv`、`python`、`go`、`java`、`kotlin`、`swift`、`ruby`、`php`、`dotnet`、`elixir`、`zig`、`lua`、`dart`、`cmake`（均仅按项目文件触发；在 `bun.lock` / `deno.json` 目录自动隐藏 `node`，在 `uv.lock` 目录自动以 `uv` 接管 `python` 展示）
- **Tier 2（默认开启）**：`nix-shell`（仅在进入 Nix 壳环境时显示）
- **Tier 3（按需开启）**：`docker`、`kubectl`、`terraform`、`aws`、`gcp`、`azure`、`helm`、`flutter`、`gradle`、`maven`、`npm`、`pnpm`、`yarn`

```bash
# 查看当前 Prompt 策略与已启用工具链
kiseki prompt

# 查看全部 32 个工具链及本机探测状态
kiseki prompt list

# 打开交互式空格多选框勾选工具链（立即热重载）
kiseki prompt toolchains

# 按单个 ID 或分组快捷名开关（支持 @tier1/@tier2/@tier3/@js/@py/@cloud/@infra/@build/@pkg/@all）
kiseki prompt enable docker kubectl terraform
kiseki prompt enable @tier3
kiseki prompt disable php ruby

# 非交互精确指定或重置为默认（T1+T2）
kiseki prompt toolchains --set rust,bun,uv,docker
kiseki prompt reset
```

---

## 6. 社区市场探索与更新

无需离开终端即可按热度、下载量、Star、分类或主力 Agent 逛 **Kiseki Gallery**：

```bash
# 在 TUI 中按 Tab 直接进入社区市场，选中后回车一键校验安装并热切
kiseki pick

# CLI 搜索社区主题
kiseki gallery search sakura --sort downloads
kiseki gallery search --shader --dark --sort trending
kiseki gallery search --category agent --tuned-for claude-code
kiseki gallery info <theme-id>

# 安装来源支持：市场短 ID、本地目录、.tar.gz 归档或 GitHub 仓库直装
kiseki theme install <gallery-id>
kiseki theme install github:owner/repo@v1.0.0
kiseki theme install ./my-local-theme --local

# 一键检查并更新所有已安装的社区主题
kiseki theme update --all
```
