param(
    [Parameter(Mandatory)]
    [string]$Sdk,
    [string]$Package = (Join-Path $PSScriptRoot '..\..\mods\deepl')
)
$ErrorActionPreference = 'Stop'
$sdkRoot = (Resolve-Path -LiteralPath $Sdk).Path
$core = Join-Path $sdkRoot 'lib\net462\Microsoft.Web.WebView2.Core.dll'
$loader = Join-Path $sdkRoot 'runtimes\win-x64\native\WebView2Loader.dll'
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$bin = Join-Path $Package 'bin'
New-Item -ItemType Directory -Force -Path $bin | Out-Null
$exe = Join-Path $bin 'deepl-helper.exe'
& $compiler /nologo /target:winexe /platform:x64 /optimize+ /codepage:65001 "/out:$exe" `
    /r:System.Windows.Forms.dll /r:System.Drawing.dll /r:System.Web.Extensions.dll `
    "/r:$core" "/resource:$core,Microsoft.Web.WebView2.Core.dll" "/resource:$loader,WebView2Loader.dll" `
    "/resource:$PSScriptRoot\page.js,page.js" "$PSScriptRoot\Helper.cs"
if ($LASTEXITCODE) { throw 'Ошибка сборки помощника DeepL' }
foreach ($name in 'LICENSE.txt', 'NOTICE.txt') {
    Copy-Item -LiteralPath (Join-Path $sdkRoot "licenses\$name") -Destination (Join-Path $Package "WebView2-$name")
}
