# Run after cargo build --locked --release --workspace.
[CmdletBinding()]
param(
    [ValidateSet('debug','release','fast')][string]$Profile='release',
    [string]$Destination
)
$ErrorActionPreference='Stop'
$Root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$Build=Join-Path $Root "target/$Profile"
if (!$Destination) { $Destination=$Build }
$Packages=Join-Path $Destination 'mods'
foreach ($Name in 'focus','yandex-music','deepl') {
    $Folder=Join-Path $Packages $Name
    New-Item -ItemType Directory -Force -Path $Folder | Out-Null
    $Files=@('main.js','mod.toml')
    if ($Name -eq 'yandex-music') { $Files+='wave.js' }
    if ($Name -eq 'deepl') {
        $Files+='index.html','WebView2-LICENSE.txt','WebView2-NOTICE.txt'
        $Helper=Join-Path $Root 'mods/deepl/bin/deepl-helper.exe'
        if (!(Test-Path -LiteralPath $Helper -PathType Leaf)) {
            throw 'Build the DeepL helper with tools/deepl/build.ps1 -Sdk <path to the WebView2 SDK>.'
        }
        $Bin=Join-Path $Folder 'bin'
        New-Item -ItemType Directory -Force -Path $Bin | Out-Null
        Copy-Item -LiteralPath $Helper -Destination $Bin
    }
    foreach ($File in $Files) { Copy-Item -LiteralPath (Join-Path $Root "mods/$Name/$File") -Destination $Folder }
}
