# Run from layers after staging a release. Only the trial shell PID is sampled.
[CmdletBinding()]
param(
    [string]$Executable = 'target/release/layers.exe',
    [ValidateSet('quality', 'balanced', 'performance','super-performance')][string]$Mode = 'balanced',
    [ValidateRange(5, 600)][int]$Seconds = 20,
    [switch]$Counters
)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$profileDir = Join-Path (Resolve-Path 'target').Path ("idle-" + [guid]::NewGuid().ToString('N'))
$oldHome, $oldTest = $env:SLOY_HOME, $env:SMOOTH_TEST
try {
    $env:SLOY_HOME = $profileDir
    $env:SMOOTH_TEST = '1'
    New-Item -ItemType Directory -Path $profileDir | Out-Null
    $hidden = if ($Counters) { '["ai"]' } else { '["disk","memory","cpu","ai"]' }
    @"
[general]
resource_mode = "$Mode"
setup_complete = true
updates = false
startup_sound = false
[bar]
hidden_islands = $hidden
"@ | Set-Content -LiteralPath (Join-Path $profileDir 'config.toml') -Encoding utf8
    $trial = Start-Process -FilePath $exe -ArgumentList '--try' -PassThru -WindowStyle Hidden
    try {
        if ($trial.WaitForExit(8000)) { throw "Trial failed during warmup (exit $($trial.ExitCode))" }
        $trial.Refresh()
        $startCpu = $trial.TotalProcessorTime
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $samples = for ($i = 0; $i -lt $Seconds; $i++) {
            if ($trial.WaitForExit(1000)) { throw 'Trial ended during measurement' }
            $trial.Refresh()
            [pscustomobject]@{ Private = $trial.PrivateMemorySize64; Resident = $trial.WorkingSet64 }
        }
        $cpu = ($trial.TotalProcessorTime - $startCpu).TotalMilliseconds
        [pscustomobject]@{
            Mode = $Mode
            Counters = $Counters.IsPresent
            DurationSec = [math]::Round($clock.Elapsed.TotalSeconds, 2)
            CpuMsPerSec = [math]::Round($cpu / $clock.Elapsed.TotalSeconds, 2)
            CpuPercent = [math]::Round($cpu / $clock.Elapsed.TotalMilliseconds * 100 / [Environment]::ProcessorCount, 3)
            PrivateMiB = [math]::Round(($samples.Private | Measure-Object -Average).Average / 1MB, 2)
            WorkingSetMiB = [math]::Round(($samples.Resident | Measure-Object -Average).Average / 1MB, 2)
            Processors = [Environment]::ProcessorCount
        }
    } finally {
        if (!$trial.HasExited) {
            Start-Process -FilePath $exe -ArgumentList '--quit' -WindowStyle Hidden -Wait
            if (!$trial.WaitForExit(5000)) { throw "Trial PID $($trial.Id) did not exit" }
        }
    }
} finally {
    $env:SLOY_HOME, $env:SMOOTH_TEST = $oldHome, $oldTest
}
