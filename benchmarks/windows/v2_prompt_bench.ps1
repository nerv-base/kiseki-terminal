param(
    [int]$Runs = 3000,
    [string]$Out = "v2prompt-results.json"
)
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot "..\..\target\release\kiseki.exe"

$hook = (& $exe shell-init pwsh) -join "`n"
Invoke-Expression $hook

# Warm up the helper and the file-system paths it touches.
for ($i = 0; $i -lt 200; $i++) { _KisekiSyncHook }

$stateGen = Join-Path $env:KISEKI_HOME "state.gen"
$stateGenBytes = if (Test-Path $stateGen) { (Get-Item $stateGen).Length } else { 0 }

function Measure-Loop {
    param([scriptblock]$Body, [int]$Count)
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    for ($i = 0; $i -lt $Count; $i++) { & $Body $i }
    $sw.Stop()
    return $sw.Elapsed.TotalMilliseconds
}

$totalMs = Measure-Loop { param($i) _KisekiSyncHook } $Runs
$emptyMs = Measure-Loop { param($i) $null = $i } $Runs

$opRuns = [Math]::Min($Runs, 5000)
$readMs = Measure-Loop { param($i) $null = [System.IO.File]::ReadAllText($stateGen) } $opRuns
$testPathMs = Measure-Loop { param($i) $null = Test-Path $stateGen } $opRuns
$existsMs = Measure-Loop { param($i) $null = [System.IO.File]::Exists($stateGen) } $opRuns

[pscustomobject]@{
    runs = $Runs
    total_ms = $totalMs
    empty_loop_ms = $emptyMs
    per_prompt_us = (($totalMs - $emptyMs) * 1000.0 / $Runs)
    state_gen_bytes = $stateGenBytes
    readalltext_us = ($readMs * 1000.0 / $opRuns)
    testpath_us = ($testPathMs * 1000.0 / $opRuns)
    fileexists_us = ($existsMs * 1000.0 / $opRuns)
} | ConvertTo-Json -Depth 3 | Set-Content -Path $Out -Encoding utf8
Write-Output "wrote $Out"
