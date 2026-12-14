#Requires -Version 5.1
# Only Vite-generated, versioned files in this site's assets directory are eligible.
function Get-PrintHubAssetSet {
    param([string]$SiteRoot)
    $index = Join-Path $SiteRoot 'index.html'
    if (!(Test-Path -LiteralPath $index -PathType Leaf)) { return }
    $assets = Join-Path $SiteRoot 'assets'
    foreach ($item in @($SiteRoot, $index, $assets)) {
        if ((Get-Item -LiteralPath $item -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw 'Unexpected linked site file.'
        }
    }
    $pool = @(Get-ChildItem -LiteralPath $assets -File)
    $seen = @{}
    $sources = [Collections.Generic.Queue[string]]::new()
    $sources.Enqueue($index)
    while ($sources.Count) {
        $body = [IO.File]::ReadAllText($sources.Dequeue())
        foreach ($file in $pool) {
            if ($seen.ContainsKey($file.Name) -or !$body.Contains($file.Name)) { continue }
            if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unexpected linked asset.' }
            $seen[$file.Name] = $true
            if ($file.Extension -in '.js','.css','.mjs') { $sources.Enqueue($file.FullName) }
        }
    }
    if (!($seen.Keys -like 'index-*.js') -or !($seen.Keys -like 'index-*.css')) { throw 'Incomplete site manifest.' }
    $seen.Keys
}

function Remove-ExpiredPrintHubAssets {
    param([string]$SiteRoot, [string[]]$Previous)
    $current = @(Get-PrintHubAssetSet -SiteRoot $SiteRoot)
    if (!$current.Count) { return }
    $manifest = Join-Path $SiteRoot 'previous-assets.txt'
    if (Test-Path -LiteralPath $manifest) {
        if ((Get-Item -LiteralPath $manifest -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unexpected linked manifest.' }
        if (!($Previous | Where-Object {$_ -notin $current})) { $Previous = [IO.File]::ReadAllLines($manifest) }
    }
    if ($Previous.Count) { [IO.File]::WriteAllLines($manifest, $Previous, [Text.Encoding]::ASCII) }
    $keep = $current + @($Previous)
    $assets = (Resolve-Path -LiteralPath (Join-Path $SiteRoot 'assets')).ProviderPath
    $removed = 0
    foreach ($file in Get-ChildItem -LiteralPath $assets -File) {
        if ($file.DirectoryName -ne $assets -or $file.Name -in $keep) { continue }
        if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) { continue }
        if ($file.Name -cnotmatch '^(index|documents|pdf\.worker\.min|yewu-print|paperbridge|labels|es|read-excel-file)-[A-Za-z0-9_-]{8}\.(js|mjs|css|svg)$') { continue }
        Remove-Item -LiteralPath $file.FullName -Force
        $removed++
    }
    Write-Output "Retired assets: $removed"
}
