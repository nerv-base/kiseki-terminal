# Kiseki 社区主题注册表（`nerv-base/kiseki-themes`）

[English](./README.md) · **简体中文**

**[Kiseki Terminal v2](https://github.com/nerv-base/kiseki-terminal)** 官方社区主题市场索引（RFC-0006）。

> **工作原理**：只需提交**一个**极简 YAML 文件（`data/themes/<id>.yml`）的 PR 即可上架。合并后，你在自己仓库每次发布新 Release 或推送默认分支，CI 都会自动抓取、运行 `kiseki theme validate` 校验并更新市场索引，**无需再次提 PR**。

## 安装社区主题

```bash
# 搜索社区主题市场
kiseki gallery search --sort trending

# 通过短 ID 一键安装并启用
kiseki theme install <id> && kiseki use <id>

# 一键更新全部已安装的社区主题
kiseki theme update --all
```

也可以在 `kiseki`（交互式 TUI 选择器）中按 `Tab` 直接浏览并安装社区主题。

## 投稿你的主题

1. 本地生成脚手架并校验：
   ```bash
   kiseki theme init my-theme --with-shader
   kiseki theme validate ./my-theme
   ```
2. 将主题包推送到公开 GitHub 仓库（建议附带 `previews/preview.png` 实机终端截图）。
3. 提交仅包含 `data/themes/<id>.yml` 的 PR，**必填 `description.en` 与 `description.zh` 中英双语简介**——详见 [CONTRIBUTING.md](./CONTRIBUTING.md)。

## 已收录主题

<!-- BEGIN THEMES -->
_暂无已收录的社区主题 —— 欢迎提交首个 `data/themes/<id>.yml` PR！_
<!-- END THEMES -->

## 免责声明与下架申诉

本注册表仅索引第三方公开 GitHub 仓库。各主题作者需自行对仓库内声明的素材与许可证（`LICENSE` 与 `CREDITS.md`）负责。版权方可通过 [Takedown Issue 模板](.github/ISSUE_TEMPLATE/takedown.yml) 申请立即移除索引与缩略图。
