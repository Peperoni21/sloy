$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression

# The caller has verified the archive. Only write the runtime files listed by
# Layers, never a path taken from a ZIP entry. Build-Mods wraps them in one folder.
$archive = [IO.Compression.ZipArchive]::new([Console]::OpenStandardInput(), [IO.Compression.ZipArchiveMode]::Read)
try {
    $exe = @($archive.Entries | Where-Object { $_.FullName -cmatch '^[A-Za-z0-9][A-Za-z0-9.-]+/layers\.exe$' })
    if ($exe.Count -ne 1) { throw 'Expected one Layers distribution' }
    $prefix = $exe[0].FullName.Substring(0, $exe[0].FullName.Length - 'layers.exe'.Length)
    $buffer = [byte[]]::new(65536)
    foreach ($name in $env:SLOY_UPDATE_FILES.Split('|')) {
        $key = $prefix + $name
        $entries = @($archive.Entries | Where-Object { $_.FullName -ceq $key })
        if ($entries.Count -eq 0 -and $name -eq 'WebView2Loader.dll') { continue }
        if ($entries.Count -ne 1) { throw "Missing or duplicate $name" }
        $entry = $entries[0]
        if ($entry.Length -le 0 -or $entry.Length -gt 64MB) { throw "Invalid size for $name" }
        $path = [IO.Path]::Combine($env:SLOY_UPDATE_DIR, $name)
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($path))
        $inputStream = $entry.Open()
        try {
            $outputStream = [IO.File]::Open($path, [IO.FileMode]::CreateNew)
            try {
                $left = $entry.Length
                while (($count = $inputStream.Read($buffer, 0, $buffer.Length)) -gt 0) {
                    $left -= $count
                    if ($left -lt 0) { throw "Invalid length for $name" }
                    $outputStream.Write($buffer, 0, $count)
                }
                if ($left -ne 0) { throw "Truncated $name" }
            } finally { $outputStream.Dispose() }
        } finally { $inputStream.Dispose() }
    }
} finally { $archive.Dispose() }
