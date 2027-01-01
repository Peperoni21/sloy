# Run from layers. Draw a click-through benchmark on a 1920x1080 Windows desktop.
[CmdletBinding()]
param(
    [ValidateRange(1,9)][int]$Passes=3,
    [ValidateRange(2,120)][int]$Seconds=6,
    [ValidateSet('motion','idle','zones')][string]$Scene='motion',
    [string[]]$Cases=@('liquid/120','smooth/120','live/120','wallpaper/120','solid/120','flat/120','liquid/400','liquid/60'),
    [string]$Output='target/graphics.csv',
    [switch]$GpuTimestamps,
    [string]$TestBinary
)
$ErrorActionPreference='Stop'
$prev=@{}
foreach ($key in 'PATH','SLOY_HOME','SMOOTH_TEST','LAYERS_METHOD','LAYERS_SCENE','LAYERS_SECONDS','LAYERS_DWM','LAYERS_HZ','LAYERS_TIMESTAMPS') {
    $prev[$key]=[Environment]::GetEnvironmentVariable($key)
}
try {
    if (Test-Path -LiteralPath $Output) { throw 'Choose a new CSV file' }
    $dir=Join-Path (Resolve-Path target).Path ('graphics-'+[guid]::NewGuid().ToString('N').Substring(0,8))
    New-Item -ItemType Directory -Path $dir | Out-Null
    $env:PATH="$(Resolve-Path target/release);$env:PATH"
    $env:SLOY_HOME=Join-Path $dir 'build'
    $env:SMOOTH_TEST='1'
    $env:LAYERS_SCENE=$Scene
    $env:LAYERS_TIMESTAMPS=if ($GpuTimestamps) {'1'} else {'0'}
    $env:LAYERS_SECONDS=$Seconds
    $session=(Get-Process -Id $PID).SessionId
    $env:LAYERS_DWM=(Get-Process -Name dwm | Where-Object SessionId -EQ $session | Select-Object -First 1).Id
    $artifact=$TestBinary
    if (!$artifact) {
        $artifact = & cargo test --offline --locked --release -p smooth-shell --no-run --message-format=json | ForEach-Object {
            $message=$_ | ConvertFrom-Json
            if ($message.executable -and $message.profile.test -and $message.target.name -eq 'layers') { $message.executable }
        }
        if ($LASTEXITCODE -ne 0 -or !$artifact) { throw 'Cannot find compiled test' }
    }
    $exe=Join-Path $dir 'workload.exe'
    Copy-Item -LiteralPath $artifact -Destination $exe
    $idx=0
    for ($pass=1; $pass -le $Passes; $pass++) {
        for ($i=0; $i -lt $Cases.Count; $i++) {
            $case=$Cases[($i + [int][Math]::Floor(($pass-1)*$Cases.Count/$Passes)) % $Cases.Count]
            if ($case -notmatch '^([a-z-]+)/(60|90|120|144|240|400)$') { throw "Invalid case $case" }
            $env:LAYERS_METHOD=$Matches[1]
            $env:LAYERS_HZ=$Matches[2]
            $env:SLOY_HOME=Join-Path $dir ([string]($idx++))
            $lines=& $exe graphics_workload --ignored --nocapture 2>&1 | ForEach-Object { "$_" }
            $code=$LASTEXITCODE
            $line=$lines | ForEach-Object { "$_" } | Where-Object { $_ -match '^GRAPHICS ' } | Select-Object -First 1
            if ($code -ne 0 -or !$line) { throw "Failed $case, exit $code. $lines" }
            $result=$line.Substring(9) | ConvertFrom-Json
            if ($GpuTimestamps -and $Scene -eq 'motion' -and $result.method -in 'liquid','smooth','quality','balanced','capture' -and
                ($result.gpu_samples -lt 10 -or $result.gpu_render_p95 -le 0)) {throw "Missing D3D11 frame timestamps for $case"}
            # Keep the CSV portable across comma and dot decimal locales.
            foreach ($field in $result.PSObject.Properties) {
                if ($field.Value -is [double]) {
                    $field.Value = $field.Value.ToString('R',[cultureinfo]::InvariantCulture)
                }
            }
            $result | Add-Member -NotePropertyName pass -NotePropertyValue $pass
            $result | Export-Csv -LiteralPath $Output -Append -Encoding utf8
            $line
        }
    }
} finally {
    foreach ($key in $prev.Keys) { [Environment]::SetEnvironmentVariable($key,$prev[$key]) }
}
