#Requires -Version 5.1
param([string] $Source = (Join-Path $PSScriptRoot 'web/dist'))

$ErrorActionPreference = 'Stop'
$sourcePath = (Resolve-Path -LiteralPath $Source).Path
$index = Get-Item -LiteralPath (Join-Path $sourcePath 'index.html')
$assets = @(Get-ChildItem -LiteralPath (Join-Path $sourcePath 'assets') -File)
if ($index.PSIsContainer -or !$assets.Count) { throw '网页构建产物不完整。' }

$target = Join-Path (Split-Path -Parent $PSScriptRoot) '正式网页'
$targetAssets = Join-Path $target 'assets'
foreach ($path in @($target, $targetAssets)) {
    if (!(Test-Path -LiteralPath $path)) { New-Item -Path $path -ItemType Directory | Out-Null }
    $directory = Get-Item -LiteralPath $path -Force
    if (!$directory.PSIsContainer -or ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "发布路径必须是普通目录。$path"
    }
}

. (Join-Path $PSScriptRoot 'web-assets.ps1')
$previous = @(Get-PrintHubAssetSet -SiteRoot $target)
foreach ($asset in $assets) {
    $path = Join-Path $targetAssets $asset.Name
    if (!(Test-Path -LiteralPath $path)) {
        Copy-Item -LiteralPath $asset.FullName -Destination $path
    } elseif ((Get-FileHash -LiteralPath $asset.FullName).Hash -ne (Get-FileHash -LiteralPath $path).Hash) {
        throw "同名网页资源内容不一致，请重新构建网页。$($asset.Name)"
    }
}

$targetIndex = Join-Path $target 'index.html'
$tag = [guid]::NewGuid().ToString('n')
$staged = Join-Path $target "index-$tag.tmp"
$backup = Join-Path $target "index-$tag.backup"
Copy-Item -LiteralPath $index.FullName -Destination $staged
try {
    if (Test-Path -LiteralPath $targetIndex) {
        [IO.File]::Replace($staged, $targetIndex, $backup)
        Remove-Item -LiteralPath $backup
    } else {
        [IO.File]::Move($staged, $targetIndex)
    }
} finally {
    if (Test-Path -LiteralPath $staged) { Remove-Item -LiteralPath $staged }
}
try { Remove-ExpiredPrintHubAssets -SiteRoot $target -Previous $previous }
catch { Write-Warning "保留了旧网页资源。$_" }
Write-Output "网页已发布到 $target"
