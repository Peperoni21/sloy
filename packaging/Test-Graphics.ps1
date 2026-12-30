# Validate paired release measurements. See docs/PERFORMANCE.md for the workload.
[CmdletBinding()]
param(
    [string]$Motion = "docs/graphics-motion.csv",
    [string]$Idle = "docs/graphics-idle.csv",
    [string]$Timestamps
)
$ErrorActionPreference = 'Stop'
function Get-GraphicsMedian($Rows, $Column) {
    $values = @($Rows | ForEach-Object {
        if ([string]::IsNullOrWhiteSpace($_.$Column)) { throw "Missing $Column" }
        $number = [double]::Parse($_.$Column.Replace(',','.'),[cultureinfo]::InvariantCulture)
        if (![double]::IsFinite($number) -or $number -lt 0) { throw "Invalid $Column" }
        $number
    } | Sort-Object)
    ($values[[int][math]::Floor(($values.Count-1)/2)] + $values[[int][math]::Floor($values.Count/2)]) / 2
}
$activeRows = @(Import-Csv -LiteralPath $Motion)
$idleRows = @(Import-Csv -LiteralPath $Idle)
if (@(($activeRows+$idleRows).target | Sort-Object -Unique).Count -ne 1) {throw 'Use one target rate across all profiles'}
$profiles = @{}
foreach ($name in 'quality','balanced','performance','super-performance') {
    $active = @($activeRows | Where-Object method -EQ $name)
    $rest = @($idleRows | Where-Object method -EQ $name)
    if ($active.Count -lt 3 -or $rest.Count -lt 3 -or @($active | Where-Object active -NE 'true').Count -or @($rest | Where-Object active -NE 'false').Count) {
        throw "$name requires three active and three idle samples"
    }
    foreach ($set in @($active,$rest)) {
        if (@($set.pass | Sort-Object -Unique).Count -ne $set.Count) {throw "$name has duplicate passes"}
    }
    $m = @{}
    foreach ($field in 'fps','paint_fps','cpu_p95','cpu','ram','gpu','vram','shared','interval_p95') {
        $m[$field]=Get-GraphicsMedian $active $field
    }
    $target = [double]$active[0].target
    if ($m.fps -lt $target * 0.95 -or $m.interval_p95 -gt 1500/$target -or $m.cpu_p95 -gt 1000/$target) {
        throw "$name missed the CPU frame budget"
    }
    if ((Get-GraphicsMedian $rest 'paint_fps') -gt 0 -or (Get-GraphicsMedian $rest 'gpu') -gt 0.1) {
        throw "$name did not settle on the static scene"
    }
    $profiles[$name]=$m
}
$ref = $profiles.quality
if ($ref.paint_fps -lt 1) {throw 'Liquid Glass never rendered'}
foreach ($name in 'performance','super-performance') {
    $m = $profiles[$name]
    if ($m.gpu -ge $ref.gpu -or $m.cpu -gt $ref.cpu + 0.1 -or $m.ram -ge $ref.ram -or ($m.vram + $m.shared) -gt ($ref.vram + $ref.shared)) {
        throw "$name did not reduce the rendering cost on this adapter"
    }
}
if ($target -gt 120 -and $profiles.balanced.gpu -ge $ref.gpu) {throw 'No GPU benefit from the Balanced limit'}
'Passed four rendering profiles, idle budgets and frame pacing'
if ($Timestamps) {
    $rows = @(Import-Csv -LiteralPath $Timestamps)
    if (!$rows.Count) {throw 'Empty D3D11 trace'}
    foreach ($row in $rows) {
        $p50 = Get-GraphicsMedian $row 'gpu_render_p50'
        $p95 = Get-GraphicsMedian $row 'gpu_render_p95'
        $count = Get-GraphicsMedian $row 'gpu_samples'
        $frames = (Get-GraphicsMedian $row 'paint_fps') * (Get-GraphicsMedian $row 'seconds')
        $hz = Get-GraphicsMedian $row 'target'
        if ($count -lt 10 -or $count -lt $frames * 0.9 -or $p50 -le 0 -or $p95 -lt $p50 -or $p95 -gt 1000/$hz) {
            throw "D3D11 time or coverage out of bounds for $($row.method) pass $($row.pass)"
        }
    }
    "Passed D3D11 time and coverage for $($rows.Count) runs"
}
