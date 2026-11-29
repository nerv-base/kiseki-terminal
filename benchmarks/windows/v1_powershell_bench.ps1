param(
    [int]$Runs = 15,
    [string]$Out = "v1ps-results.json",
    [string]$ThemeA = "nerv-eva",
    [string]$ThemeB = "kyoto-sakura"
)
$ErrorActionPreference = 'Stop'

$loadSw = [System.Diagnostics.Stopwatch]::StartNew()
. "$HOME\.config\kiseki-terminal\scripts\switch-theme.ps1"
$loadSw.Stop()

function Measure-Kiseki {
    param([scriptblock]$Body, [int]$Count = $Runs)
    $times = [System.Collections.Generic.List[double]]::new()
    for ($i = 0; $i -lt $Count; $i++) {
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        & $Body $i
        $sw.Stop()
        $times.Add($sw.Elapsed.TotalMilliseconds)
    }
    return $times.ToArray()
}

# Warm up the same paths the timed loops will use.
Switch-KisekiTheme $ThemeA -Quiet
Switch-KisekiTheme $ThemeB -Quiet
Set-TerminalBg 0.85 | Out-Null
Toggle-KisekiLive -State off | Out-Null

$switch = Measure-Kiseki { param($i) Switch-KisekiTheme $(if ($i % 2 -eq 0) { $ThemeA } else { $ThemeB }) -Quiet }
$bg = Measure-Kiseki { param($i) Set-TerminalBg $(if ($i % 2 -eq 0) { 0.85 } else { 0.75 }) }
$live = Measure-Kiseki { param($i) Toggle-KisekiLive -State $(if ($i % 2 -eq 0) { 'off' } else { 'on' }) }

[pscustomobject]@{
    load_ms = $loadSw.Elapsed.TotalMilliseconds
    switch_ms = @($switch)
    bg_ms = @($bg)
    live_ms = @($live)
} | ConvertTo-Json -Depth 3 | Set-Content -Path $Out -Encoding utf8
Write-Output "wrote $Out"
