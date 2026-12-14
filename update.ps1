#Requires -Version 5.1
$ErrorActionPreference='Stop'
$port=Get-ItemPropertyValue -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Services\PrintHub' -Name YewuPort
$current=[version](Invoke-RestMethod -UseBasicParsing -Uri "http://127.0.0.1:$port/api/bootstrap" -TimeoutSec 12).version
$headers=@{'User-Agent'='YewuPrint-Updater'}
$release=Invoke-RestMethod -UseBasicParsing -Headers $headers -Uri 'https://api.github.com/repos/zzz281-cn/YewuPrint/releases/latest' -TimeoutSec 20
if ($release.tag_name -cnotmatch '^v(\d+\.\d+\.\d+)$' -or $release.prerelease -or $release.draft) { throw '没有匹配的稳定版。' }
$version=[version]$Matches[1]
if ($version -le $current) { Write-Host "本机 $current 已是最新版或高于公开版本。";return }
$name="YewuPrint-v$version-windows-x64.zip"
$asset=@($release.assets | Where-Object name -CEQ $name)
if ($asset.Count -ne 1 -or $asset[0].digest -notmatch '^sha256:([a-fA-F0-9]{64})$') {throw '缺少唯一的 Windows 安装包或 SHA-256 摘要，已停止。'}
$expected=$Matches[1]
$tmp=Join-Path ([IO.Path]::GetTempPath()) ('YewuPrint-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -Path $tmp -ItemType Directory)
$zip=Join-Path $tmp $name
Write-Host "从 zzz281-cn/YewuPrint 下载 v$version，并校验 SHA-256…"
Invoke-WebRequest -UseBasicParsing -Headers $headers -Uri "https://github.com/zzz281-cn/YewuPrint/releases/download/v$version/$name" -OutFile $zip -TimeoutSec 180
if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $expected) {throw '安装包校验失败。'}
Expand-Archive -LiteralPath $zip -DestinationPath $tmp
$installer=Join-Path $tmp '页坞打印/install.ps1'
if (!(Test-Path -LiteralPath $installer -PathType Leaf)) {throw '安装包结构不匹配。'}
& $installer -OpenBrowser
