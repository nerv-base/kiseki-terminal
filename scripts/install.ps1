# Kiseki Terminal v2 standalone installer for Windows (PowerShell 5.1+ / 7+)
# Stage 1: Downloads, SHA-256-verifies and installs `kiseki.exe` with a live progress bar.
# Stage 2: Hands off parallel tool & font installation to `kiseki.exe deps install`.
#
# NOTE: This file is intentionally kept 100% pure ASCII so Windows PowerShell 5.1
# never mis-decodes UTF-8 strings over `irm ... | iex` regardless of CDN headers
# or system ANSI codepage. Chinese copy is decoded at runtime from UTF-8 Base64.
#
# Usage:
#   irm https://kisekiterm.dev/install.ps1 | iex
#   $env:KISEKI_LANG='zh'; irm https://kisekiterm.dev/install.ps1 | iex
#   $env:KISEKI_CHANNEL='beta'; irm https://kisekiterm.dev/install.ps1 | iex
#   & ([scriptblock]::Create((irm https://kisekiterm.dev/install.ps1))) -Lang en -Channel beta -Version v2.0.0-beta.2

<#
.SYNOPSIS
Installs Kiseki Terminal and its dependencies.
.PARAMETER Lang
Installer and CLI display language: zh, en, or auto (also via KISEKI_LANG).
.PARAMETER Channel
Release update channel: stable (default) or beta (also via KISEKI_CHANNEL).
.PARAMETER SkipFonts
Skips all four font families for this run.
.PARAMETER Concurrency
Maximum parallel dependency downloads (1-16, default 8).
#>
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

# Run the installer body in an isolated child scope so `irm ... | iex` never
# pollutes the caller's `$ErrorActionPreference`, variables, or function table.
& {
$ErrorActionPreference = "Stop"
$prevKisekiLang = $env:KISEKI_LANG
$prevKisekiInstallDir = $env:KISEKI_INSTALL_DIR
$persistedCustomInstallDir = $false

try {
try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch {}

$useAsciiUi = (-not $env:WT_SESSION) -and ($(try { [Console]::OutputEncoding.CodePage -ne 65001 } catch { $true }))
$okMark = if ($useAsciiUi) { "[OK]" } else { [char]0x2713 }
$cnOrigin = "https://kiseki-dl.nerv-base.com"
$globalOrigin = "https://dl.kisekiterm.dev"
$mirrorOrigins = New-Object System.Collections.Generic.List[string]

$enStrings = @{
    prompt_hdr         = "Select language:"
    prompt_opt1        = "  1) Simplified Chinese (zh)"
    prompt_opt2        = "  2) English (en)"
    prompt_ask         = "Enter 1 or 2 [1]"
    invalid_lang       = "Invalid -Lang / KISEKI_LANG value '{0}' (expected zh | en | auto)."
    remedy             = "Run 'kiseki deps install' or rerun the installer (see https://kisekiterm.dev)."
    downloading        = "  Downloading {0}..."
    downloading_stream = "  Downloading {0} ({1:N1} MB/s)   "
    sha_ok             = "{0} SHA-256 verified"
    installed_to       = "{0} Installed to {1} ({2})"
    reusing_core       = "{0} Reusing verified Kiseki {1} (release server unavailable)."
    deps_warn          = "Some dependencies could not be installed. {0}"
    using_mirror       = "Using mirror: {0} (fallback: GitHub)"
    installing         = "Installing Kiseki Terminal {0} ({1})..."
    download_failed    = "Could not download Kiseki {0}."
    added_path         = "{0} Added {1} to User PATH"
    deps_error         = "Dependency installation encountered an error. {0} {1}"
    offline_deps       = "Could not reach the release server to check dependencies. {0}"
    next_step          = "Next step: run 'kiseki init' to launch the interactive setup wizard."
    deps_read_err      = "Could not read the capability list. Run 'kiseki deps' to retry."
    skip_fonts         = "Fonts were skipped for this run (-SkipFonts)."
    invalid_channel    = "Invalid -Channel / KISEKI_CHANNEL value '{0}' (expected stable | beta)."
    using_channel      = "Update channel: {0} (change anytime with 'kiseki update channel')"
    using_channel_pre_ga = "Update channel: stable (no GA release yet; installing prerelease {0} until GA)"
    ps_policy_warn     = "Warning: {0} execution policy is {1} (scope: {2}). Even after running 'kiseki init', new PowerShell windows will NOT load your profile or generated\env.ps1."
    ps_policy_cmd      = "  Recommended (CurrentUser only, no admin required): Set-ExecutionPolicy RemoteSigned -Scope CurrentUser"
    ps_policy_gpo_warn = "Warning: {0} execution policy is locked to {1} by Group Policy ({2}). CurrentUser cannot override Group Policy; new PowerShell windows will NOT load your profile or generated\env.ps1."
    ps_policy_bypass   = "  Process-level workaround (do NOT add -NoProfile, or your profile will not load): {0}"
    ps_policy_motw_warn = "Warning: {0} execution policy is RemoteSigned, and these files carry Mark of the Web (Zone.Identifier): {1}"
    ps_policy_motw_hint = "  Run 'kiseki init' to unblock them automatically, or run: Unblock-File `"{0}`""
    ps_policy_other_note = "Note: {0} execution policy is {1} (scope: {2}). If you also use {3}, run: {4}"
    ps_policy_ask      = "Run 'Set-ExecutionPolicy RemoteSigned -Scope CurrentUser' for {0} now? (CurrentUser only, no admin required) [y/N]"
    ps_policy_updated  = "{0} Updated CurrentUser execution policy to RemoteSigned for {1}."
    ps_policy_update_fail = "Could not update {0} execution policy. Run 'Set-ExecutionPolicy RemoteSigned -Scope CurrentUser' manually or use '{1}' (without -NoProfile)."
    ps_policy_skipped  = "Skipped changing execution policy. Run 'Set-ExecutionPolicy RemoteSigned -Scope CurrentUser' later, or use '{0}' (without -NoProfile)."
}

# UTF-8 Base64 JSON table for Simplified Chinese messages (pure ASCII source).
$zhStringsB64 = "eyJwcm9tcHRfaGRyIjoiU2VsZWN0IGxhbmd1YWdlIC8g6K+36YCJ5oup5a6J6KOF6K+t6KiAOiIsInByb21wdF9vcHQxIjoiICAxKSDnroDkvZPkuK3mlocgKHpoKSIsInByb21wdF9vcHQyIjoiICAyKSBFbmdsaXNoIChlbikiLCJwcm9tcHRfYXNrIjoi6K+36L6T5YWlIDEg5oiWIDIgWzFdIiwiaW52YWxpZF9sYW5nIjoi5peg5pWI55qE6K+t6KiA5Y+C5pWwIFwiezB9XCLvvIjmlK/mjIEgemggfCBlbiB8IGF1dG/vvInjgIIiLCJyZW1lZHkiOiLor7fov5DooYwgXCJraXNla2kgZGVwcyBpbnN0YWxsXCIg5oiW6YeN6LeR5a6J6KOF6ISa5pys77yI6KeBIGh0dHBzOi8va2lzZWtpdGVybS5kZXbvvInjgIIiLCJkb3dubG9hZGluZyI6IiAg4oaTIOS4i+i9vSB7MH0uLi4iLCJkb3dubG9hZGluZ19zdHJlYW0iOiIgIOS4i+i9veS4rSB7MH0gKHsxOk4xfSBNQi9zKSAgICIsInNoYV9vayI6InswfSBTSEEtMjU2IOagoemqjOmAmui/hyIsImluc3RhbGxlZF90byI6InswfSDlt7Llronoo4Xoh7MgezF9ICh7Mn0pIiwicmV1c2luZ19jb3JlIjoiezB9IOW3suS/neeVmeWuieijhemqjOivgei/h+eahCBLaXNla2kgezF977yI5peg5rOV6L+e5o6l5Y+R5biD5pyN5Yqh5Zmo77yJ44CCIiwiZGVwc193YXJuIjoi6YOo5YiG5L6d6LWW5pyq6IO95a6J6KOF44CCezB9IiwidXNpbmdfbWlycm9yIjoi5L2/55So6ZWc5YOPOiB7MH3vvIjlm57pgIA6IEdpdEh1Yu+8iSIsImluc3RhbGxpbmciOiLmraPlnKjlronoo4UgS2lzZWtpIFRlcm1pbmFsIHswfSAoezF9KS4uLiIsImRvd25sb2FkX2ZhaWxlZCI6IuaXoOazleS4i+i9vSBLaXNla2kgezB944CCIiwiYWRkZWRfcGF0aCI6InswfSDlt7LlsIYgezF9IOWKoOWFpeeUqOaItyBQQVRIIiwiZGVwc19lcnJvciI6IuS+nei1luWuieijheWHuumUmeOAgnswfSB7MX0iLCJvZmZsaW5lX2RlcHMiOiLml6Dms5Xov57mjqXlj5HluIPmnI3liqHlmajku6Xmo4Dmn6Xkvp3otZbjgIJ7MH0iLCJuZXh0X3N0ZXAiOiLkuIvkuIDmraXvvJrov5DooYwgXCJraXNla2kgaW5pdFwiIOWQr+WKqOS6pOS6kuW8j+WIneWni+WMluWQkeWvvOOAgiIsImRlcHNfcmVhZF9lcnIiOiLml6Dms5Xor7vlj5bog73lipvmuIXljZXvvIzlj6/ov5DooYwga2lzZWtpIGRlcHMg6YeN6K+V44CCIiwic2tpcF9mb250cyI6IuacrOasoeacquWuieijheWtl+S9k++8iOW3suaMiSAtU2tpcEZvbnRzIOi3s+i/h++8ieOAgiIsImludmFsaWRfY2hhbm5lbCI6IuaXoOaViOeahCAtQ2hhbm5lbCAvIEtJU0VLSV9DSEFOTkVMIOWPguaVsCBcInswfVwi77yI5pSv5oyBIHN0YWJsZSB8IGJldGHvvInjgIIiLCJ1c2luZ19jaGFubmVsIjoi5pu05paw5rig6YGTOiB7MH3vvIjpmo/ml7blj6/nlKggYGtpc2VraSB1cGRhdGUgY2hhbm5lbGAg5YiH5o2i77yJIiwidXNpbmdfY2hhbm5lbF9wcmVfZ2EiOiLmm7TmlrDmuKDpgZM6IHN0YWJsZe+8iOWwmuaXoOato+W8j+eJiO+8jOaaguWuieijhea1i+ivleeJiCB7MH3vvJvmraPlvI/niYjlj5HluIPlkI7oh6rliqjliIfmjaLvvIkiLCJwc19wb2xpY3lfd2FybiI6IuitpuWRiu+8mnswfSDlvZPliY3miafooYznrZbnlaXkuLogezF977yI5p2l5rqQ77yaezJ977yJ44CC5Y2z5L2/6L+Q6KGMIFwia2lzZWtpIGluaXRcIiDlhpnlhaXmoIforrDlnZfvvIzmlrDlvIAgUG93ZXJTaGVsbCDnqpflj6PkuZ/kuI3kvJrliqDovb0gUHJvZmlsZSDkuI4gZ2VuZXJhdGVkXFxlbnYucHMx44CCIiwicHNfcG9saWN5X2NtZCI6IiAg5bu66K6u77yI5LuF5b2T5YmN55So5oi355Sf5pWI77yM5peg6ZyA566h55CG5ZGY77yM5LiN5pS557O757uf562W55Wl77yJ77yaU2V0LUV4ZWN1dGlvblBvbGljeSBSZW1vdGVTaWduZWQgLVNjb3BlIEN1cnJlbnRVc2VyIiwicHNfcG9saWN5X2dwb193YXJuIjoi6K2m5ZGK77yaezB9IOaJp+ihjOetlueVpeiiq+e7hOetlueVpe+8iHsyfe+8iemUgeWumuS4uiB7MX3vvIxDdXJyZW50VXNlciDnrZbnlaXml6Dms5Xopobnm5bnu4TnrZbnlaXvvJvmlrDlvIDnqpflj6PkuI3kvJrliqDovb0gUHJvZmlsZSDkuI4gZ2VuZXJhdGVkXFxlbnYucHMx44CCIiwicHNfcG9saWN5X2J5cGFzcyI6IiAg6L+b56iL57qn6Kej5rOV77yI5LiN6KaB5YqgIC1Ob1Byb2ZpbGXvvIzlkKbliJnkuKrkurogUHJvZmlsZSDkuI3kvJrliqDovb3vvInvvJp7MH0iLCJwc19wb2xpY3lfbW90d193YXJuIjoi6K2m5ZGK77yaezB9IOaJp+ihjOetlueVpeS4uiBSZW1vdGVTaWduZWTvvIzkvYbku6XkuIvmlofku7bluKbmnInnvZHnu5zmoIforrDvvIhab25lLklkZW50aWZpZXIgLyBNT1RX77yJ77yM5paw5byA56qX5Y+j5Lya6KKr5oum5oiq77yaezF9IiwicHNfcG9saWN5X21vdHdfaGludCI6IiAg6L+Q6KGMIFwia2lzZWtpIGluaXRcIiDkvJroh6rliqjmuIXpmaTnvZHnu5zmoIforrDvvIzmiJbmiYvliqjmiafooYzvvJpVbmJsb2NrLUZpbGUgXCJ7MH1cIiIsInBzX3BvbGljeV9vdGhlcl9ub3RlIjoi5o+Q56S677yaezB9IOW9k+WJjeaJp+ihjOetlueVpeS4uiB7MX3vvIjmnaXmupDvvJp7Mn3vvInjgILlpoLkuZ/kvJrkvb/nlKggezN977yM5Y+v6L+Q6KGM77yaezR9IiwicHNfcG9saWN5X2FzayI6IueOsOWcqOaYr+WQpuS4uuW9k+WJjeeUqOaIt+aJp+ihjCBcIlNldC1FeGVjdXRpb25Qb2xpY3kgUmVtb3RlU2lnbmVkIC1TY29wZSBDdXJyZW50VXNlclwi77yIezB977yM5LuF5b2T5YmN55So5oi377yM5LiN5pS557O757uf562W55Wl77yM5peg6ZyA566h55CG5ZGY77yJ77yfW3kvTl0iLCJwc19wb2xpY3lfdXBkYXRlZCI6InswfSDlt7LkuLrlvZPliY3nlKjmiLflsIYgezF9IOaJp+ihjOetlueVpeiuvuS4uiBSZW1vdGVTaWduZWTjgIIiLCJwc19wb2xpY3lfdXBkYXRlX2ZhaWwiOiLml6Dms5Xmm7TmlrAgezB9IOaJp+ihjOetlueVpeOAguivt+aJi+WKqOi/kOihjCBcIlNldC1FeGVjdXRpb25Qb2xpY3kgUmVtb3RlU2lnbmVkIC1TY29wZSBDdXJyZW50VXNlclwi77yM5oiW5L2/55SoIFwiezF9XCLvvIjkuI3opoHliqAgLU5vUHJvZmlsZe+8ieOAgiIsInBzX3BvbGljeV9za2lwcGVkIjoi5bey6Lez6L+H5L+u5pS55omn6KGM562W55Wl44CC56iN5ZCO5Y+v5omL5Yqo6L+Q6KGMIFwiU2V0LUV4ZWN1dGlvblBvbGljeSBSZW1vdGVTaWduZWQgLVNjb3BlIEN1cnJlbnRVc2VyXCLvvIzmiJbkvb/nlKggXCJ7MH1cIu+8iOS4jeimgeWKoCAtTm9Qcm9maWxl77yJ44CCIn0="
$zhStrings = $null
try {
    $zhJson = [System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String($zhStringsB64))
    $zhStrings = $zhJson | ConvertFrom-Json
} catch {
    $zhStrings = $null
}

function Normalize-Lang([string]$Raw) {
    if (-not $Raw) { return "" }
    $base = ($Raw.Trim().ToLowerInvariant() -split '[.@]')[0]
    if ($base -eq "auto") { return "auto" }
    if ($base -match '^(zh($|[-_])|cn$|chinese$)') { return "zh" }
    if ($base -match '^(en($|[-_])|english$)') { return "en" }
    return ""
}

function Resolve-InstallLang([string]$Preferred) {
    if ($Preferred) {
        $norm = Normalize-Lang $Preferred
        if ($norm -eq "zh" -or $norm -eq "en") {
            return @{ Lang = $norm; Explicit = $true }
        } elseif ($norm -ne "auto") {
            throw ($enStrings.invalid_lang -f $Preferred)
        }
    }

    $culture = ""
    try { $culture = [System.Globalization.CultureInfo]::CurrentUICulture.Name } catch { $culture = "" }
    $detected = Normalize-Lang $culture
    if ($detected -eq "zh" -or $detected -eq "en") {
        return @{ Lang = $detected; Explicit = $false }
    }

    $interactive = (-not $env:CI) -and [Environment]::UserInteractive -and $(try { -not [Console]::IsInputRedirected } catch { $false })
    if ($interactive) {
        Write-Host ""
        if ($zhStrings) {
            Write-Host $zhStrings.prompt_hdr
            Write-Host $zhStrings.prompt_opt1
            Write-Host $zhStrings.prompt_opt2
            $ans = Read-Host $zhStrings.prompt_ask
        } else {
            Write-Host $enStrings.prompt_hdr
            Write-Host $enStrings.prompt_opt1
            Write-Host $enStrings.prompt_opt2
            $ans = Read-Host $enStrings.prompt_ask
        }
        $clean = ($ans + "").Trim().ToLowerInvariant()
        if ($clean -eq "2" -or $clean -eq "en" -or $clean -eq "english") {
            return @{ Lang = "en"; Explicit = $true }
        }
        return @{ Lang = "zh"; Explicit = $true }
    }

    return @{ Lang = "en"; Explicit = $false }
}

$langChoice = Resolve-InstallLang $Lang
$installLang = $langChoice.Lang
$langExplicit = [bool]$langChoice.Explicit

function Msg([string]$Key, [object[]]$FmtArgs = @()) {
    $template = $enStrings[$Key]
    if ($installLang -eq "zh" -and $zhStrings -and ($zhStrings.PSObject.Properties.Name -contains $Key)) {
        $template = $zhStrings.$Key
    }
    if ($FmtArgs.Count -gt 0) { return ($template -f $FmtArgs) }
    return $template
}

$remedy = Msg "remedy"

$installChannel = "stable"
$channelExplicit = $false
if ($Channel) {
    $normCh = $Channel.Trim().ToLowerInvariant()
    if ($normCh -eq "stable" -or $normCh -eq "release") {
        $installChannel = "stable"
        $channelExplicit = $true
    } elseif ($normCh -eq "beta" -or $normCh -eq "prerelease" -or $normCh -eq "pre") {
        $installChannel = "beta"
        $channelExplicit = $true
    } else {
        throw (Msg "invalid_channel" @($Channel))
    }
}

function Test-LoopbackOrigin([string]$Origin) {
    $rest = $Origin -replace '^https?://', ''
    return ($rest -match '^(127\.0\.0\.1|localhost|\[::1\])')
}

function Add-MirrorOrigin([string]$Raw) {
    if (-not $Raw) { return }
    foreach ($part in ($Raw -split ',')) {
        $clean = $part.Trim().TrimEnd('/') -replace '/releases$', ''
        if ($clean -and -not $mirrorOrigins.Contains($clean)) { $mirrorOrigins.Add($clean) }
    }
}

Add-MirrorOrigin $DownloadBase
$loopbackOnly = ($mirrorOrigins.Count -gt 0) -and (@($mirrorOrigins | Where-Object { -not (Test-LoopbackOrigin $_) }).Count -eq 0)
if (-not $loopbackOnly) {
    $preferCn = ($Mirror -eq 'cn') -or ((-not $Mirror) -and $(try { [TimeZoneInfo]::Local.BaseUtcOffset.Hours -eq 8 } catch { $false }))
    if ($preferCn) {
        Add-MirrorOrigin $cnOrigin
        Add-MirrorOrigin $globalOrigin
    } else {
        Add-MirrorOrigin $globalOrigin
        Add-MirrorOrigin $cnOrigin
    }
}

function Get-RustTarget {
    $arch = $null
    try {
        $arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant()
    } catch {
        $arch = $null
    }
    if (-not $arch) {
        $raw = $env:PROCESSOR_ARCHITEW6432
        if (-not $raw) { $raw = $env:PROCESSOR_ARCHITECTURE }
        switch ($raw.ToUpperInvariant()) {
            "AMD64" { $arch = "x64" }
            "ARM64" { $arch = "arm64" }
            default { $arch = $raw.ToLowerInvariant() }
        }
    }
    switch ($arch) {
        "x64"   { return "x86_64-pc-windows-msvc" }
        "arm64" { return "aarch64-pc-windows-msvc" }
        default { throw "Unsupported Windows architecture: $arch" }
    }
}

function Resolve-ReleaseTag {
    param([string]$RequestedVersion, [string]$SelectedChannel, [string]$Repository, [string[]]$Origins, [bool]$LocalOnly)
    if ($RequestedVersion) { return $RequestedVersion }
    $pointers = if ($SelectedChannel -eq "beta") { @("releases/prerelease.json", "releases/latest.json") } else { @("releases/latest.json") }
    foreach ($ptr in $pointers) {
        foreach ($origin in $Origins) {
            try {
                $meta = Invoke-RestMethod -Uri "$origin/$ptr" -TimeoutSec 8 -Headers @{ "User-Agent" = "kiseki-installer" }
                if ($meta -and $meta.tag -cmatch '^v2\.[0-9A-Za-z.+-]+$') { return $meta.tag }
            } catch { }
        }
    }
    if ($LocalOnly) { throw "Could not resolve release tag from configured local mirror." }

    $releases = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repository/releases" -Headers @{ "User-Agent" = "kiseki-installer" } -TimeoutSec 30
    $v2 = $null
    if ($SelectedChannel -eq "stable") {
        $v2 = $releases | Where-Object { $_.tag_name -like "v2.*" -and -not $_.draft -and -not $_.prerelease } | Select-Object -First 1
    }
    if (-not $v2) {
        $v2 = $releases | Where-Object { $_.tag_name -like "v2.*" -and -not $_.draft } | Select-Object -First 1
    }
    if (-not $v2) { throw "No published v2 release found for $Repository." }
    return $v2.tag_name
}

function Format-Size([long]$Bytes) {
    if ($Bytes -ge 1048576) { return "{0:N1} MB" -f ($Bytes / 1048576.0) }
    if ($Bytes -ge 1024) { return "{0:N1} KB" -f ($Bytes / 1024.0) }
    return "$Bytes B"
}

function Invoke-StreamDownload {
    param(
        [string]$Uri,
        [string]$OutFile,
        [int]$ConnectTimeoutMs = 10000,
        [int]$ReadTimeoutMs = 30000,
        [switch]$ShowProgress
    )
    $req = [System.Net.HttpWebRequest]::Create($Uri)
    $req.Method = "GET"
    $req.UserAgent = "kiseki-installer"
    $req.AllowAutoRedirect = $true
    $req.Timeout = $ConnectTimeoutMs
    $req.ReadWriteTimeout = $ReadTimeoutMs

    $resp = $null
    $inStream = $null
    $outStream = $null
    $interactive = $ShowProgress -and $(try { -not [Console]::IsOutputRedirected } catch { $false })
    try {
        $resp = $req.GetResponse()
        $total = $resp.ContentLength
        $inStream = $resp.GetResponseStream()
        $outStream = [System.IO.File]::Create($OutFile)
        $buffer = New-Object byte[] 65536
        [long]$received = 0
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $lastRenderMs = -200
        while (($read = $inStream.Read($buffer, 0, $buffer.Length)) -gt 0) {
            $outStream.Write($buffer, 0, $read)
            $received += $read
            if ($interactive -and (($sw.ElapsedMilliseconds - $lastRenderMs) -ge 100)) {
                $lastRenderMs = $sw.ElapsedMilliseconds
                $secs = [Math]::Max(0.001, $sw.Elapsed.TotalSeconds)
                $mbps = ($received / 1048576.0) / $secs
                $winWidth = try { [Console]::WindowWidth } catch { 80 }
                if ($winWidth -lt 40) { $winWidth = 80 }
                $barCols = if ($winWidth -ge 80) { 20 } else { 12 }
                $fillCh = if ($useAsciiUi) { '#' } else { [string][char]0x2588 }
                $emptyCh = if ($useAsciiUi) { '-' } else { [string][char]0x2591 }
                if ($total -gt 0) {
                    $ratio = [Math]::Min(1.0, [double]$received / [double]$total)
                    $filled = [int][Math]::Round($ratio * $barCols)
                    $bar = ($fillCh * $filled) + ($emptyCh * ($barCols - $filled))
                    $pct = [int][Math]::Round($ratio * 100)
                    $line = ("`r  [{0}] {1,3}%  {2,8} / {3,-8}  {4:N1} MB/s" -f $bar, $pct, (Format-Size $received), (Format-Size $total), $mbps)
                } else {
                    $line = "`r" + (Msg "downloading_stream" @((Format-Size $received), $mbps))
                }
                $maxLen = $winWidth - 1
                if ($line.Length -gt ($maxLen + 1)) {
                    $line = $line.Substring(0, $maxLen + 1)
                } else {
                    $pad = ($maxLen + 1) - $line.Length
                    if ($pad -gt 0) { $line = $line + (" " * [Math]::Min($pad, 6)) }
                }
                [Console]::Write($line)
            }
        }
        $outStream.Flush()
        if ($interactive) {
            $secs = [Math]::Max(0.001, $sw.Elapsed.TotalSeconds)
            $mbps = ($received / 1048576.0) / $secs
            $winWidth = try { [Console]::WindowWidth } catch { 80 }
            if ($winWidth -lt 40) { $winWidth = 80 }
            $barCols = if ($winWidth -ge 80) { 20 } else { 12 }
            $fillCh = if ($useAsciiUi) { '#' } else { [string][char]0x2588 }
            $bar = $fillCh * $barCols
            $doneLine = ("`r  [{0}] 100%  {1}  {2:N1} MB/s" -f $bar, (Format-Size $received), $mbps)
            $maxLen = $winWidth - 1
            if ($doneLine.Length -gt ($maxLen + 1)) {
                $doneLine = $doneLine.Substring(0, $maxLen + 1)
            } else {
                $pad = ($maxLen + 1) - $doneLine.Length
                if ($pad -gt 0) { $doneLine = $doneLine + (" " * [Math]::Min($pad, 14)) }
            }
            [Console]::WriteLine($doneLine)
        }
    } finally {
        if ($outStream) { $outStream.Dispose() }
        if ($inStream) { $inStream.Dispose() }
        if ($resp) { $resp.Close() }
    }
}

function Invoke-MirroredDownload {
    param([string[]]$CandidateUrls, [string]$OutFile, [string]$Label = "", [switch]$ShowProgress)
    if ($Label) { Write-Host (Msg "downloading" @($Label)) -ForegroundColor DarkGray }
    for ($i = 0; $i -lt $CandidateUrls.Count; $i++) {
        $u = $CandidateUrls[$i]
        $isLast = ($i -eq ($CandidateUrls.Count - 1))
        try {
            Invoke-StreamDownload -Uri $u -OutFile $OutFile -ShowProgress:$ShowProgress
            return
        } catch {
            Remove-Item -LiteralPath $OutFile -Force -ErrorAction SilentlyContinue
            if ($isLast) { throw }
        }
    }
}

function Get-Sha256([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Get-ReleaseChecksum([string]$Name) {
    $line = Get-Content -LiteralPath $checksumsPath | Where-Object { $_ -match "^[0-9a-f]{64}\s+\*?$([regex]::Escape($Name))$" } | Select-Object -First 1
    if (-not $line) { throw "Checksum entry for '$Name' not found in checksums.txt." }
    return ($line -split '\s+')[0].ToLowerInvariant()
}

function Assert-Sha256([string]$Path, [string]$ExpectedHash) {
    $actualHash = Get-Sha256 $Path
    if ($actualHash -ne $ExpectedHash) { throw "SHA-256 mismatch for ${Path}. Expected $ExpectedHash, got $actualHash." }
}

function Save-Download([string]$Uri, [string]$Path, [string]$Label = "", [switch]$ShowProgress) {
    $asset = ([uri]$Uri).AbsolutePath.Split('/')[-1]
    $urls = @()
    foreach ($origin in $mirrorOrigins) {
        $urls += "$origin/releases/$tag/$asset"
    }
    if (-not $loopbackOnly) {
        $urls += $Uri
    }
    Invoke-MirroredDownload -CandidateUrls $urls -OutFile $Path -Label $Label -ShowProgress:$ShowProgress
}

# Stage beside the destination and replace atomically so a failed copy leaves the old file usable.
function Install-File([string]$Source, [string]$Destination) {
    if ((Test-Path -LiteralPath $Destination -PathType Leaf) -and (Get-Sha256 $Source) -eq (Get-Sha256 $Destination)) {
        return $false
    }
    New-Item -ItemType Directory -Path ([IO.Path]::GetDirectoryName($Destination)) -Force | Out-Null
    $staged = "$Destination.tmp.$([Guid]::NewGuid().ToString('N'))"
    try {
        Copy-Item -LiteralPath $Source -Destination $staged
        if (Test-Path -LiteralPath $Destination) { [IO.File]::Replace($staged, $Destination, [NullString]::Value) }
        else { [IO.File]::Move($staged, $Destination) }
    } finally {
        Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue
    }
    return $true
}

function Assert-ZipSupport {
    if (('System.IO.Compression.ZipFile' -as [type]) -and ('System.IO.Compression.ZipFileExtensions' -as [type])) { return }
    try {
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        if (-not ('System.IO.Compression.ZipFile' -as [type]) -or -not ('System.IO.Compression.ZipFileExtensions' -as [type])) {
            throw 'ZIP extraction types are unavailable.'
        }
    } catch { throw 'ZIP extraction requires the Windows .NET ZIP components. Repair .NET Framework 4.5 or later, or use PowerShell 7, then rerun the installer.' }
}

function Install-Core {
    $archive = "kiseki-$tag-$target.zip"
    $archivePath = Join-Path $tmpDir $archive
    try {
        Save-Download "$baseUrl/checksums.txt" $checksumsPath
        Save-Download "$baseUrl/$archive" $archivePath $archive -ShowProgress
    } catch {
        Write-Warning $_.Exception.Message
        return $false
    }
    Assert-Sha256 $archivePath (Get-ReleaseChecksum $archive)
    Write-Host (Msg "sha_ok" @($okMark)) -ForegroundColor Green
    $extractDir = Join-Path $tmpDir "extracted"
    Assert-ZipSupport
    [System.IO.Compression.ZipFile]::ExtractToDirectory($archivePath, $extractDir)
    $binPath = Join-Path $extractDir "kiseki-$tag-$target\kiseki.exe"
    if (-not (Test-Path -LiteralPath $binPath -PathType Leaf)) { $binPath = Join-Path $extractDir "kiseki.exe" }
    $verOut = & $binPath --version
    if ($LASTEXITCODE -ne 0) { throw "Extracted binary failed health check (--version exited with $LASTEXITCODE)." }
    Install-File $binPath $destPath | Out-Null
    $receipt = Join-Path $tmpDir "core.receipt"
    Set-Content -LiteralPath $receipt -Value "$tag`t$(Get-Sha256 $binPath)" -Encoding Ascii
    Install-File $receipt $receiptPath | Out-Null
    Write-Host (Msg "installed_to" @($okMark, $destPath, $verOut)) -ForegroundColor Green
    return $true
}

function Get-InstalledRelease([string]$RequestedTag) {
    if (-not (Test-Path -LiteralPath $receiptPath -PathType Leaf)) { return }
    $installedTag, $installedHash = (Get-Content -LiteralPath $receiptPath -TotalCount 1) -split "`t", 2
    if ($installedTag -notmatch '^v[0-9A-Za-z.+-]+$' -or ($RequestedTag -and $RequestedTag -ne $installedTag)) { return }
    Assert-Sha256 $destPath $installedHash
    & $destPath --version | Out-Null
    if ($LASTEXITCODE -ne 0) { return }
    Write-Host (Msg "reusing_core" @($okMark, $installedTag)) -ForegroundColor Green
    return $installedTag
}

function Test-LangFlagSupport {
    try {
        & $destPath --lang $installLang --version 2>$null | Out-Null
        return ($LASTEXITCODE -eq 0)
    } catch {
        return $false
    }
}

function Invoke-Stage2Deps {
    if (Test-LangFlagSupport) {
        $depArgs = @('--lang', $installLang, 'deps', 'install', '--version', $tag, '--repo', $Repo)
        if ($langExplicit) {
            $depArgs += '--save-lang'
        }
    } else {
        $depArgs = @('deps', 'install', '--version', $tag, '--repo', $Repo)
    }
    if (Test-Path -LiteralPath $checksumsPath -PathType Leaf) {
        $depArgs += @('--checksums', $checksumsPath)
    }
    if ($Mirror) {
        $depArgs += @('--mirror', $Mirror)
    }
    if ($DownloadBase) {
        $depArgs += @('--dl-base', $DownloadBase)
    }
    if ($SkipFonts) {
        $depArgs += '--skip-fonts'
    }
    if ($Concurrency -gt 0) {
        $depArgs += @('--concurrency', "$Concurrency")
    }
    $env:KISEKI_LANG = $installLang
    & $destPath @depArgs
    if ($LASTEXITCODE -ne 0) {
        Write-Warning (Msg "deps_warn" @($remedy))
    }
    if ($channelExplicit) {
        try {
            & $destPath --quiet update channel $installChannel 2>$null | Out-Null
        } catch {}
    }
}

function Test-FileHasMotw([string]$Path) {
    if (-not $Path -or -not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $false }
    try {
        $lines = Get-Content -LiteralPath $Path -Stream 'Zone.Identifier' -ErrorAction SilentlyContinue
        foreach ($line in @($lines)) {
            if ($line -match '(?i)^\s*ZoneId\s*=\s*(\d+)\s*$') {
                if ([int]$Matches[1] -ge 3) { return $true }
            }
        }
    } catch {}
    return $false
}

function Resolve-PsPolicyState([string[]]$Lines) {
    $scopes = @{
        MachinePolicy = 'Undefined'
        UserPolicy    = 'Undefined'
        Process       = 'Undefined'
        CurrentUser   = 'Undefined'
        LocalMachine  = 'Undefined'
    }
    $reported = $null
    $parsedAny = $false
    foreach ($rawLine in @($Lines)) {
        if ($null -eq $rawLine) { continue }
        $line = $rawLine.Trim()
        if (-not $line) { continue }
        $k = $null
        $v = $null
        if ($line -match '^([A-Za-z]+)\s*=\s*([A-Za-z]+)$') {
            $k = $Matches[1]
            $v = $Matches[2]
        } elseif ($line -match '^([A-Za-z]+)\s+([A-Za-z]+)$') {
            $k = $Matches[1]
            $v = $Matches[2]
        } else {
            continue
        }
        switch -Regex ($k.ToLowerInvariant()) {
            '^machinepolicy$' { $scopes.MachinePolicy = $v; $parsedAny = $true }
            '^userpolicy$'    { $scopes.UserPolicy = $v; $parsedAny = $true }
            '^process$'       { $scopes.Process = $v; $parsedAny = $true }
            '^currentuser$'   { $scopes.CurrentUser = $v; $parsedAny = $true }
            '^localmachine$'  { $scopes.LocalMachine = $v; $parsedAny = $true }
            '^effective$'     { $reported = $v; $parsedAny = $true }
        }
    }
    if (-not $parsedAny) { return $null }

    $effective = $null
    $source = 'Default'
    foreach ($scopeName in @('MachinePolicy', 'UserPolicy', 'CurrentUser', 'LocalMachine')) {
        $val = $scopes[$scopeName]
        if ($val -and ($val -ine 'Undefined')) {
            $effective = $val
            $source = $scopeName
            break
        }
    }
    if (-not $effective -or ($effective -ieq 'Default')) {
        if ($reported -and ($reported -ine 'Undefined') -and ($reported -ine 'Default')) {
            $effective = $reported
        } else {
            $effective = 'Restricted'
        }
    }
    $blocksLocal = ($effective -ieq 'Restricted') -or ($effective -ieq 'AllSigned')
    $isGpoLocked = $blocksLocal -and (($source -eq 'MachinePolicy') -or ($source -eq 'UserPolicy'))
    $canFixCurrentUser = $blocksLocal -and (-not $isGpoLocked)
    $blocksMotw = ($effective -ieq 'RemoteSigned')
    return @{
        Effective         = $effective
        Scope             = $source
        BlocksLocal       = $blocksLocal
        IsGpoLocked       = $isGpoLocked
        CanFixCurrentUser = $canFixCurrentUser
        BlocksMotw        = $blocksMotw
    }
}

function Get-PsCandidateFiles([string]$EditionId) {
    $candidates = New-Object System.Collections.Generic.List[string]
    if ($env:KISEKI_PWSH_PROFILE) {
        $candidates.Add($env:KISEKI_PWSH_PROFILE)
    } else {
        $sub = if ($EditionId -eq 'pwsh') { 'PowerShell' } else { 'WindowsPowerShell' }
        $docRoots = New-Object System.Collections.Generic.List[string]
        try {
            $myDocs = [Environment]::GetFolderPath('MyDocuments')
            if ($myDocs) { $docRoots.Add($myDocs) }
        } catch {}
        if ($env:USERPROFILE) {
            $fallbackDocs = Join-Path $env:USERPROFILE 'Documents'
            if (-not $docRoots.Contains($fallbackDocs)) { $docRoots.Add($fallbackDocs) }
        }
        foreach ($root in $docRoots) {
            $p = Join-Path (Join-Path $root $sub) 'Microsoft.PowerShell_profile.ps1'
            if (-not $candidates.Contains($p)) { $candidates.Add($p) }
        }
    }
    $kisekiHome = if ($env:KISEKI_HOME) { $env:KISEKI_HOME } elseif ($env:USERPROFILE) { Join-Path $env:USERPROFILE '.config\kiseki' } else { $null }
    if ($kisekiHome) {
        $envPs1 = Join-Path $kisekiHome 'generated\env.ps1'
        if (-not $candidates.Contains($envPs1)) { $candidates.Add($envPs1) }
    }
    return @($candidates)
}

function Invoke-PsExecutionPolicyCheck {
    $probeScript = '$env:PSExecutionPolicyPreference=$null; Get-ExecutionPolicy -List | ForEach-Object { "{0}={1}" -f $_.Scope, $_.ExecutionPolicy }; Write-Output ("Effective=" + (Get-ExecutionPolicy))'
    $currentEdition = if ($PSVersionTable.PSEdition -eq 'Core') { 'pwsh' } else { 'powershell' }
    $editions = @(
        @{ Id = 'powershell'; Exe = 'powershell.exe'; Display = 'Windows PowerShell 5.1 (powershell.exe)'; Bypass = 'powershell.exe -ExecutionPolicy Bypass'; ExplicitSet = 'powershell.exe -Command "Set-ExecutionPolicy RemoteSigned -Scope CurrentUser"' },
        @{ Id = 'pwsh'; Exe = 'pwsh.exe'; Display = 'PowerShell 7 (pwsh.exe)'; Bypass = 'pwsh.exe -ExecutionPolicy Bypass'; ExplicitSet = 'pwsh.exe -Command "Set-ExecutionPolicy RemoteSigned -Scope CurrentUser"' }
    )
    $findings = @()
    foreach ($ed in $editions) {
        $cmd = Get-Command -Name $ed.Exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $cmd) { continue }
        $lines = $null
        try {
            $lines = & $cmd.Source -NoLogo -NoProfile -NonInteractive -Command $probeScript 2>$null
            if ($LASTEXITCODE -ne 0) { continue }
        } catch {
            continue
        }
        $state = Resolve-PsPolicyState @($lines)
        if (-not $state) { continue }
        $motwFiles = @()
        if ($state.BlocksMotw) {
            foreach ($file in (Get-PsCandidateFiles $ed.Id)) {
                if (Test-FileHasMotw $file) { $motwFiles += $file }
            }
        }
        $findings += @{
            Id                = $ed.Id
            Exe               = $ed.Exe
            Binary            = $cmd.Source
            Display           = $ed.Display
            Bypass            = $ed.Bypass
            ExplicitSet       = $ed.ExplicitSet
            Effective         = $state.Effective
            Scope             = $state.Scope
            BlocksLocal       = $state.BlocksLocal
            IsGpoLocked       = $state.IsGpoLocked
            CanFixCurrentUser = $state.CanFixCurrentUser
            MotwFiles         = $motwFiles
            IsCurrent         = ($ed.Id -eq $currentEdition)
            IsBlocked         = ($state.BlocksLocal -or ($motwFiles.Count -gt 0))
        }
    }
    if ($findings.Count -eq 0) { return }

    $currentFinding = $findings | Where-Object { $_.IsCurrent } | Select-Object -First 1
    $currentBlocked = if ($currentFinding) { [bool]$currentFinding.IsBlocked } else { (@($findings | Where-Object { -not $_.IsBlocked }).Count -eq 0) }
    $anyIssue = @($findings | Where-Object { $_.IsBlocked }).Count -gt 0
    if (-not $anyIssue) { return }

    Write-Host ""
    foreach ($f in $findings) {
        if (-not $f.IsBlocked) { continue }
        if ($f.IsGpoLocked) {
            Write-Host (Msg "ps_policy_gpo_warn" @($f.Display, $f.Effective, $f.Scope)) -ForegroundColor Yellow
            Write-Host (Msg "ps_policy_bypass" @($f.Bypass)) -ForegroundColor DarkGray
        } elseif ($f.CanFixCurrentUser) {
            if (-not $currentBlocked -and (-not $f.IsCurrent)) {
                Write-Host (Msg "ps_policy_other_note" @($f.Display, $f.Effective, $f.Scope, $f.Exe, $f.ExplicitSet)) -ForegroundColor DarkGray
            } else {
                Write-Host (Msg "ps_policy_warn" @($f.Display, $f.Effective, $f.Scope)) -ForegroundColor Yellow
                Write-Host (Msg "ps_policy_cmd") -ForegroundColor Cyan
            }
        } elseif ($f.MotwFiles.Count -gt 0) {
            Write-Host (Msg "ps_policy_motw_warn" @($f.Display, ($f.MotwFiles -join ', '))) -ForegroundColor Yellow
            Write-Host (Msg "ps_policy_motw_hint" @($f.MotwFiles[0])) -ForegroundColor DarkGray
        }
    }

    $promptTargets = @()
    if ($currentFinding) {
        if ($currentFinding.CanFixCurrentUser) {
            $promptTargets += $currentFinding
            foreach ($f in $findings) {
                if ((-not $f.IsCurrent) -and $f.CanFixCurrentUser) { $promptTargets += $f }
            }
        }
    } elseif (@($findings | Where-Object { -not $_.IsBlocked }).Count -eq 0) {
        $promptTargets = @($findings | Where-Object { $_.CanFixCurrentUser })
    }
    if ($promptTargets.Count -eq 0) { return }

    $interactive = (-not $env:CI) -and [Environment]::UserInteractive -and $(try { -not [Console]::IsInputRedirected } catch { $false })
    if (-not $interactive) {
        $bypasses = (@($promptTargets | ForEach-Object { $_.Bypass }) -join ' / ')
        Write-Host (Msg "ps_policy_bypass" @($bypasses)) -ForegroundColor DarkGray
        return
    }

    $exeList = (@($promptTargets | ForEach-Object { $_.Exe }) -join ', ')
    $ans = Read-Host (Msg "ps_policy_ask" @($exeList))
    $clean = ($ans + "").Trim().ToLowerInvariant()
    if ($clean -ne 'y' -and $clean -ne 'yes') {
        Write-Host (Msg "ps_policy_skipped" @($promptTargets[0].Bypass)) -ForegroundColor DarkGray
        return
    }

    $setScript = '$env:PSExecutionPolicyPreference=$null; Set-ExecutionPolicy -ExecutionPolicy RemoteSigned -Scope CurrentUser -Force'
    foreach ($target in $promptTargets) {
        try {
            & $target.Binary -NoLogo -NoProfile -NonInteractive -Command $setScript 2>$null | Out-Null
            if ($LASTEXITCODE -eq 0) {
                Write-Host (Msg "ps_policy_updated" @($okMark, $target.Display)) -ForegroundColor Green
            } else {
                Write-Warning (Msg "ps_policy_update_fail" @($target.Display, $target.Bypass))
            }
        } catch {
            Write-Warning (Msg "ps_policy_update_fail" @($target.Display, $target.Bypass))
        }
    }
}

if ($Version) {
    if (-not $Version.StartsWith('v')) { $Version = "v$Version" }
    if ($Version -notmatch '^v[0-9A-Za-z.+-]+$') { throw "Invalid release tag: $Version" }
}
$target = Get-RustTarget
$InstallDir = [IO.Path]::GetFullPath($InstallDir)
$destPath = Join-Path $InstallDir 'kiseki.exe'
$receiptPath = Join-Path $InstallDir '.kiseki-release'
$tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("kiseki-install-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmpDir -Force | Out-Null
$checksumsPath = Join-Path $tmpDir 'checksums.txt'

try {
    $primaryHost = $mirrorOrigins[0] -replace '^https?://', ''
    Write-Host (Msg "using_mirror" @($primaryHost)) -ForegroundColor DarkGray
    $releaseAvailable = $true
    try { $tag = Resolve-ReleaseTag -RequestedVersion $Version -SelectedChannel $installChannel -Repository $Repo -Origins $mirrorOrigins -LocalOnly $loopbackOnly }
    catch {
        $tag = Get-InstalledRelease $Version
        if (-not $tag) { throw }
        $releaseAvailable = $false
    }
    if ($tag -notmatch '^v[0-9A-Za-z.+-]+$') { throw "Invalid release tag: $tag" }
    $baseUrl = "https://github.com/$Repo/releases/download/$tag"
    if ($releaseAvailable) {
        if ($tag -like '*-*' -and $installChannel -eq 'stable' -and -not $Version) {
            Write-Host (Msg "using_channel_pre_ga" @($tag)) -ForegroundColor DarkGray
        } else {
            Write-Host (Msg "using_channel" @($installChannel)) -ForegroundColor DarkGray
        }
        Write-Host (Msg "installing" @($tag, $target)) -ForegroundColor Cyan
        if (-not (Install-Core) -and -not (Get-InstalledRelease $tag)) { throw (Msg "download_failed" @($tag)) }
    }

    # Retain a custom vendor root for generated hooks in future sessions.
    $env:KISEKI_INSTALL_DIR = $InstallDir
    if ($InstallDir -ne (Join-Path $env:LOCALAPPDATA 'Programs\kiseki')) {
        [Environment]::SetEnvironmentVariable('KISEKI_INSTALL_DIR', $InstallDir, 'User')
        $persistedCustomInstallDir = $true
    }
    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    $segments = @($userPath -split ';' | Where-Object { $_ -ne '' })
    if ($segments -notcontains $InstallDir) {
        [Environment]::SetEnvironmentVariable('Path', (($segments + $InstallDir) -join ';'), 'User')
        Write-Host (Msg "added_path" @($okMark, $InstallDir)) -ForegroundColor Green
    }
    # A previously opened PowerShell can still have an older PATH than the user registry.
    if (($env:Path -split ';') -notcontains $InstallDir) {
        $env:Path = "$InstallDir;$env:Path"
    }

    if ($releaseAvailable) {
        try { Invoke-Stage2Deps }
        catch { Write-Warning (Msg "deps_error" @($remedy, $_.Exception.Message)) }
    } else {
        Write-Warning (Msg "offline_deps" @($remedy))
    }

    Write-Host ("`n" + (Msg "next_step"))
    try {
        $env:KISEKI_LANG = $installLang
        if (Test-LangFlagSupport) {
            & $destPath --lang $installLang deps
        } else {
            & $destPath deps
        }
        if ($LASTEXITCODE -ne 0) { throw "kiseki deps exited with $LASTEXITCODE" }
    } catch { Write-Warning (Msg "deps_read_err") }
    if ($SkipFonts) { Write-Host (Msg "skip_fonts") }
    try { Invoke-PsExecutionPolicyCheck } catch {}
    $global:LASTEXITCODE = 0
} finally {
    Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
}
} finally {
    # Restore caller environment variables that were only set for child `kiseki.exe` calls.
    if ($null -eq $prevKisekiLang) {
        Remove-Item Env:KISEKI_LANG -ErrorAction SilentlyContinue
    } else {
        $env:KISEKI_LANG = $prevKisekiLang
    }
    if (-not $persistedCustomInstallDir) {
        if ($null -eq $prevKisekiInstallDir) {
            Remove-Item Env:KISEKI_INSTALL_DIR -ErrorAction SilentlyContinue
        } else {
            $env:KISEKI_INSTALL_DIR = $prevKisekiInstallDir
        }
    }
}
}
