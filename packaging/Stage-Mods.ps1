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
foreach ($Name in 'focus','yandex-music','layers-spotify','deepl') {
    $Folder=Join-Path $Packages $Name
    New-Item -ItemType Directory -Force -Path $Folder | Out-Null
    $Files=@('main.js','mod.toml')
    if ($Name -eq 'yandex-music') { $Files+='wave.js' }
    if ($Name -eq 'layers-spotify') {
        # Only the official x64 release. Never stage portable state or credentials.
        $Zip=Join-Path $Root 'target/spotifast-v0.19.0-x86_64-pc-windows-msvc.zip'
        if (!(Test-Path -LiteralPath $Zip)) {
            Invoke-WebRequest 'https://github.com/crmne/spotifast/releases/download/v0.19.0/spotifast-v0.19.0-x86_64-pc-windows-msvc.zip' -OutFile $Zip
        }
        if ((Get-FileHash -LiteralPath $Zip).Hash -ne '1dacb4d29346edd44ce2650008677d7d333695e129d6e8e5374a071699a73693') {
            throw "Unexpected Spotifast archive hash in $Zip"
        }
        $Archive=[IO.Compression.ZipFile]::OpenRead($Zip)
        try {
            foreach ($File in 'spotifast.exe','LICENSE') {
                $Entry=$Archive.GetEntry("spotifast-v0.19.0-x86_64-pc-windows-msvc/$File")
                [IO.Compression.ZipFileExtensions]::ExtractToFile($Entry,(Join-Path $Folder $File),$true)
            }
        } finally { $Archive.Dispose() }
    }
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
