# Package a clean build. Always select a new distribution name for a new build.
[CmdletBinding()]
param([string]$Name)
$ErrorActionPreference='Stop'
$Root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Push-Location $Root
try {
    if (!$Name) {
        $Version=(Select-String -Path Cargo.toml -Pattern '^version = "([^"]+)"$' | Select-Object -First 1).Matches.Groups[1].Value
        $Name="Layers-$Version-Win11-x64"
    }
    if ($Name -notmatch '^[A-Za-z0-9][A-Za-z0-9.-]+$') { throw 'Invalid release name' }
    $Dest=Join-Path $Root "out/$Name"
    if ((Test-Path -LiteralPath $Dest) -or (Test-Path -LiteralPath "$Dest.zip")) { throw "Use a fresh name instead of $Name" }
    New-Item -ItemType Directory -Path $Dest | Out-Null
    Copy-Item -LiteralPath 'target/release/layers.exe','packaging/LIQUID-RELEASE.md','CHANGELOG.md','README.md','LICENSE','YANDEX-MUSIC.md','AGENTS.md','crates/compose/fonts/Onest-OFL.txt' -Destination $Dest
    Copy-Item -LiteralPath 'crates/compose/fonts/LICENSE.txt' -Destination (Join-Path $Dest 'Inter-LICENSE.txt')
    if (Test-Path -LiteralPath 'target/release/WebView2Loader.dll') { Copy-Item -LiteralPath 'target/release/WebView2Loader.dll' -Destination $Dest }
    & ./packaging/Stage-Mods.ps1 -Profile release -Destination $Dest
    New-Item -ItemType Directory -Path "$Dest/docs" | Out-Null
    Copy-Item -LiteralPath 'docs/README.ru.md','docs/MODS.en.md','docs/MODS.md','docs/MODS-PLAN.md','docs/smooth-mod.d.ts','docs/RELEASE-1.0.md','docs/LIQUID-GLASS.md','docs/PERFORMANCE.md','docs/USER-GUIDE.md','docs/MENU.ru.md','docs/HEADLESS.md' -Destination "$Dest/docs"
    New-Item -ItemType Directory -Path "$Dest/docs/images" | Out-Null
    Copy-Item -LiteralPath 'docs/images/features','docs/images/1.7' -Destination "$Dest/docs/images" -Recurse
    Copy-Item -LiteralPath 'crates/shell/res/start-prism.png' -Destination "$Dest/docs/images"
    Copy-Item -LiteralPath 'docs/START-PRISM.md','docs/graphics-methods.csv','docs/graphics-motion.csv','docs/graphics-idle.csv','docs/graphics-sources.csv','docs/graphics-timestamps.csv' -Destination "$Dest/docs"
    Copy-Item -LiteralPath 'docs/images/layers-demo.gif','docs/images/download.png','docs/images/download-en.png','docs/images/guide-en.png','docs/images/api.png','docs/images/api-en.png','docs/images/examples.png','docs/images/deepl.png' -Destination "$Dest/docs/images"
    Copy-Item -LiteralPath 'docs/images/layers-desktop.jpg','docs/images/resources-settings.png','docs/images/resources-welcome.png' -Destination "$Dest/docs/images"
    foreach ($Example in 'counter','web-example','window-tools','stopwatch') {
        $Folder=Join-Path $Dest "examples/mods/$Example"
        New-Item -ItemType Directory -Path $Folder | Out-Null
        $Files=@('main.js','mod.toml')
        if ($Example -eq 'counter') { $Files+='index.html' }
        foreach ($File in $Files) { Copy-Item -LiteralPath "examples/mods/$Example/$File" -Destination $Folder }
    }
    Copy-Item -LiteralPath 'examples/scene.json' -Destination "$Dest/examples"
    # Keep profiles, build trees, credentials, binaries and non-distributed mods out of source.zip.
    $Top=@('Cargo.lock','Cargo.toml','LICENSE','AGENTS.md','README.md','CONTRIBUTING.md','CHANGELOG.md','YANDEX-MUSIC.md','LIQUID-GLASS.md','rustfmt.toml','.gitattributes','.gitignore')
    $Dirs=@('.github/workflows','crates','docs','film/src','film/win','packaging','mods/focus','mods/yandex-music','mods/layers-spotify','mods/deepl','tools/deepl','examples/mods/counter','examples/mods/web-example','examples/mods/window-tools','examples/mods/stopwatch')
    $Archive=[IO.Compression.ZipFile]::Open("$Dest/source.zip",[IO.Compression.ZipArchiveMode]::Create)
    try {
        $Sources=@(Get-Item -Force -LiteralPath $Top)
        $Sources+=Get-Item -LiteralPath 'examples/scene.json','film/README.md','film/.gitignore','film/build.sh'
        $Sources+=Get-Item -LiteralPath 'docs/graphics-methods.csv','docs/graphics-motion.csv','docs/graphics-idle.csv','docs/graphics-sources.csv','docs/graphics-timestamps.csv'
        $Sources+=Get-ChildItem -File -Recurse -Force -LiteralPath $Dirs | Where-Object {
            $Relative=[IO.Path]::GetRelativePath($Root,$_.FullName)
            $Relative -notmatch '(^|[\\/])(target|out|node_modules|\.git|__pycache__)[\\/]' -and
            $Relative -notmatch '^docs[\\/](superpowers[\\/]|UX-REVIEW\.ru\.md$)' -and
            $_.Name -match '(\.(rs|cs|toml|ttf|txt|hlsl|ico|manifest|md|ts|js|html|py|jpg|png|gif|wav|webp|sh|glsl|yml|cmd|ps1)|^LICENSE-APACHE|^LICENSE-MIT|^\.gitignore)$'
        }
        foreach ($File in $Sources) {
            if ($File.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Link in source tree $File" }
            $Relative=[IO.Path]::GetRelativePath($Root,$File.FullName).Replace('\','/')
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($Archive,$File.FullName,$Relative) | Out-Null
        }
    } finally { $Archive.Dispose() }
    if (Get-ChildItem -LiteralPath $Dest -File -Force -Recurse -Filter 'sloy.exe') {
        throw 'Unexpected sloy.exe in distribution. Ship only layers.exe as the shell.'
    }
    [IO.Compression.ZipFile]::CreateFromDirectory($Dest,"$Dest.zip",[IO.Compression.CompressionLevel]::Optimal,$true)
    Get-FileHash -LiteralPath "$Dest.zip"
} finally { Pop-Location }
