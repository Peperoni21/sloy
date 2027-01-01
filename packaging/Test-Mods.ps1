# Run in an interactive Windows 11 session after building and staging the packages.
[CmdletBinding()]
param(
    [ValidateSet('debug','release','fast')][string]$Profile='release',
    [string]$Distribution
)
$ErrorActionPreference='Stop'
$Root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (!$Distribution) { $Distribution=Join-Path $Root "target/$Profile" }
$Distribution=(Resolve-Path -LiteralPath $Distribution).Path
$Variables=@('SMOOTH_TEST_MODS','SLOY_HOME','SMOOTH_HOME','SMOOTH_TEST','SMOOTH_TEST_BRIDGE','SMOOTH_TEST_WORKER','PATH')
$Before=@{}
foreach ($Key in $Variables) { $Before[$Key]=[Environment]::GetEnvironmentVariable($Key) }
Push-Location $Root
try {
    $Temp=Join-Path $Root ('target/t'+[guid]::NewGuid().ToString('N').Substring(0,8))
    New-Item -ItemType Directory -Path $Temp | Out-Null
    $env:SMOOTH_TEST='1'
    $env:SMOOTH_TEST_MODS=(Resolve-Path (Join-Path $Distribution 'mods')).Path
    $env:SMOOTH_TEST_WORKER=(Resolve-Path (Join-Path $Distribution 'layers.exe')).Path
    $env:SMOOTH_TEST_BRIDGE=Join-Path $Temp 'fake.exe'
    $env:PATH="$Distribution;$env:PATH"
    & rustc --edition 2021 -C opt-level=s -C strip=debuginfo packaging/fixtures/mod-bridge.rs -o $env:SMOOTH_TEST_BRIDGE
    if ($LASTEXITCODE -ne 0) { throw 'Fixture build failed' }
    $CargoProfile=if ($Profile -eq 'debug') { 'dev' } else { $Profile }
    $env:SMOOTH_HOME=Join-Path $Temp 'window'
    $env:SLOY_HOME=$env:SMOOTH_HOME
    $Output=& cargo test --offline --locked --profile $CargoProfile -p smooth-platform mod_window_layout_moves -- --ignored --nocapture
    $ExitCode=$LASTEXITCODE
    $Output | Write-Output
    if ($ExitCode -ne 0 -or !($Output -match 'test result: ok\. 1 passed')) { throw 'Test failed or missing (mod_window_layout_moves)' }
    $Index=0
    foreach ($Case in 'wizard_splash_advances','setup_wizard_reuses','practice_mouse_buttons_and_progress','practice_drag_cancellation_and_edges','practice_keyboard_hints_and_navigation','mod_gallery_live_cycle','mods_live_toggle','mods_hover_and_native','mod_web_local','mod_worker_timeout','music_live_frames_move','music_webview_keeps','two_monitor_transitions','interface_size_keeps','player_drag_crosses') {
        $env:SMOOTH_HOME=Join-Path $Temp ([string]($Index++))
        $env:SLOY_HOME=$env:SMOOTH_HOME
        $Output=& cargo test --offline --locked --profile $CargoProfile -p smooth-shell $Case -- --ignored --nocapture
        $ExitCode=$LASTEXITCODE
        $Output | Write-Output
        if ($ExitCode -ne 0 -or !($Output -match 'test result: ok\. 1 passed')) { throw "Test failed or missing ($Case)" }
    }
} finally {
    foreach ($Key in $Variables) { [Environment]::SetEnvironmentVariable($Key,$Before[$Key]) }
    Pop-Location
}
