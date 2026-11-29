# Kiseki Terminal v2 installer entrypoint for Windows (delegates to scripts/install.ps1).
#
# Usage (local checkout):
#   .\install.ps1
#   .\install.ps1 -Lang zh -SkipFonts
#
# Usage (recommended remote one-liner):
#   irm https://kisekiterm.dev/install.ps1 | iex

[CmdletBinding()]
param(
    [string]$Version = $env:KISEKI_VERSION,
    [string]$Channel = $env:KISEKI_CHANNEL,
    [string]$InstallDir = $(if ($env:KISEKI_INSTALL_DIR) { $env:KISEKI_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "Programs\kiseki" }),
    [string]$Repo = $(if ($env:KISEKI_REPO) { $env:KISEKI_REPO } else { "nerv-base/kiseki-terminal" }),
    [string]$DownloadBase = $env:KISEKI_DL_BASE,
    [string]$Mirror = $env:KISEKI_MIRROR,
    [string]$Lang = $env:KISEKI_LANG,
    [switch]$SkipFonts,
    [int]$Concurrency = 0
)

& {
    $localScript = if ($PSScriptRoot) { Join-Path $PSScriptRoot "scripts\install.ps1" } else { "" }
    if ($localScript -and (Test-Path -LiteralPath $localScript -PathType Leaf)) {
        & $localScript @PSBoundParameters
        return
    }
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    } catch {}
    $remote = Invoke-RestMethod -Uri "https://kisekiterm.dev/install.ps1"
    & ([scriptblock]::Create($remote)) @PSBoundParameters
}
