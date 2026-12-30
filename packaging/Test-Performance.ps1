# Run in an interactive Windows session after staging a release.
[CmdletBinding()]
param(
    [switch]$CheckIdle,
    [double]$MaxCpuMsPerSec = 20,
    [double]$MaxPrivateMiB = 128
)
$ErrorActionPreference = 'Stop'
$previous = @{}
foreach ($key in 'SLOY_HOME','SMOOTH_HOME','SMOOTH_TEST','SMOOTH_TEST_MODS','SMOOTH_TEST_WORKER','PATH') {
    $previous[$key] = [Environment]::GetEnvironmentVariable($key)
}
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $release = (Resolve-Path 'target/release').Path
    $env:PATH = "$release;$env:PATH"
    $env:SMOOTH_TEST = '1'
    $env:SMOOTH_TEST_MODS = (Resolve-Path 'target/release/mods').Path
    $env:SMOOTH_TEST_WORKER = (Resolve-Path 'target/release/layers.exe').Path
    $root = Join-Path (Resolve-Path 'target').Path ('perf-' + [guid]::NewGuid().ToString('N').Substring(0,8))
    # A cached Direct2D bitmap can crash a process at exit even after writing a valid PNG.
    New-Item -ItemType Directory -Path $root | Out-Null
    $env:SLOY_HOME = Join-Path $root 'render'
    $env:SMOOTH_HOME = $env:SLOY_HOME
    $image = Join-Path $root 'prism.png'
    $render = Start-Process -FilePath $env:SMOOTH_TEST_WORKER -WindowStyle Hidden -PassThru -Wait -ArgumentList '--render','bar',('"{0}"' -f $image),'liquid','prism'
    if ($render.ExitCode -ne 0 -or !(Test-Path -LiteralPath $image) -or !(Get-Item -LiteralPath $image).Length) {
        throw "Prism render failed (exit $($render.ExitCode))"
    }
    Write-Output 'Prism render and shutdown passed'
    $index = 0
    foreach ($case in 'resource_timer_budgets','resource_comparison_samples','resource_title_changes','resource_parked_webview','perf_hidden_indicators','bar_workload','middle_click_detaches','two_monitor_transitions') {
        $env:SLOY_HOME = Join-Path $root ([string]($index++))
        $env:SMOOTH_HOME = $env:SLOY_HOME
        $output = & cargo test --locked --offline --release -p smooth-shell $case -- --ignored --nocapture
        $code = $LASTEXITCODE
        $output | Write-Output
        if ($code -ne 0 -or !($output -match 'test result: ok\. 1 passed')) {
            throw "Test failed or missing ($case)"
        }
    }
    if ($CheckIdle) {
        $runs = foreach ($pass in 1,2,3) {
            & ./packaging/Measure-Idle.ps1 -Mode performance -Counters
        }
        $runs | Write-Output
        $cpu = ($runs.CpuMsPerSec | Sort-Object)[1]
        $memory = ($runs.PrivateMiB | Sort-Object)[1]
        if ($cpu -gt $MaxCpuMsPerSec -or $memory -gt $MaxPrivateMiB) {
            throw "Idle budget exceeded ($cpu ms CPU/s, $memory MiB private)"
        }
    }
} finally {
    foreach ($key in $previous.Keys) {
        [Environment]::SetEnvironmentVariable($key, $previous[$key])
    }
    Pop-Location
}
