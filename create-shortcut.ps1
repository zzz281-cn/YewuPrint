#Requires -Version 5.1
param([ValidateRange(1,65535)] [int] $Port = 8631)

$ErrorActionPreference = 'Stop'
$desktop = [Environment]::GetFolderPath('DesktopDirectory')
if (!$desktop -or !(Test-Path -LiteralPath $desktop -PathType Container)) {
    throw '找不到当前用户的 Windows 桌面目录。'
}

$url = "http://127.0.0.1:$Port/"
$iconDirectory = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'PrintHub'
[void][IO.Directory]::CreateDirectory($iconDirectory)
$iconPath = Join-Path $iconDirectory 'yewu-print.ico'
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'yewu-print.ico') -Destination $iconPath -Force

$newline = [Environment]::NewLine
$basicContent = "[InternetShortcut]${newline}URL=$url"
$content = "$basicContent${newline}IconFile=$iconPath${newline}IconIndex=0$newline"
$legacyIcon = Join-Path $iconDirectory 'paperbridge.ico'
$legacyContent = "$basicContent${newline}IconFile=$legacyIcon${newline}IconIndex=0"
foreach ($name in @('页坞打印.url', '页坞打印（本机）.url')) {
    $path = Join-Path $desktop $name
    if (Test-Path -LiteralPath $path) {
        $item = Get-Item -LiteralPath $path -Force
        if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { continue }
        if ((Get-Content -LiteralPath $path) -notcontains "URL=$url") { continue }
        [IO.File]::WriteAllText($path, $content, [Text.Encoding]::Unicode)
    } else {
        $file = [IO.File]::Open($path, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
        try {
            $writer = [IO.StreamWriter]::new($file, [Text.Encoding]::Unicode)
            try { $writer.Write($content) } finally { $writer.Dispose() }
        } finally { $file.Dispose() }
    }

    foreach ($legacy in @('印联打印中心.url', '印联打印中心（本机）.url', '纸桥打印.url', '纸桥打印（本机）.url')) {
        $old = Get-Item -LiteralPath (Join-Path $desktop $legacy) -Force -ErrorAction SilentlyContinue
        if ($old -and !$old.PSIsContainer -and !($old.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
            @($basicContent, $legacyContent) -ccontains [IO.File]::ReadAllText($old.FullName).TrimEnd()) {
            Remove-Item -LiteralPath $old.FullName
        }
    }
    Write-Output $path
    return
}
throw '桌面快捷方式名称已被占用。'
