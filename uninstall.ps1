#Requires -Version 5.1
param([switch]$Worker,[switch]$Purge)
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) 'PrintHub'))
$helper = Join-Path $root 'PrintHubAdd.exe'
if (!$Worker) {
    $choice = Read-Host '卸载页坞打印？输入 1 保留任务与设置，输入 2 同时清除数据，其他键取消'
    if ($choice -notin @('1','2')) { return }
    $params = '-NoProfile -ExecutionPolicy Bypass -File "' + $PSCommandPath + '" -Worker'
    if ($choice -eq '2') { $params += ' -Purge' }
    $result = Start-Process -FilePath "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -ArgumentList $params -Verb RunAs -PassThru -Wait
    if ($result.ExitCode -ne 0) { throw '卸载未完成，请检查管理员权限和服务状态。' }
    $key='HKCU:\Software\Classes\printhub-add'
    $entry=Get-Item -LiteralPath "$key\shell\open\command" -ErrorAction SilentlyContinue
    if ($entry -and $entry.GetValue('') -eq ('"{0}" "%1"' -f $helper)) { Remove-Item -LiteralPath $key -Recurse -Force }
    $icon=Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'PrintHub\yewu-print.ico'
    foreach ($name in @('页坞打印.url','页坞打印（本机）.url')) {
        $file=Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) $name
        if ((Test-Path -LiteralPath $file) -and (Get-Content -LiteralPath $file) -contains "IconFile=$icon") { Remove-Item -LiteralPath $file }
    }
    if (Test-Path -LiteralPath $icon) { Remove-Item -LiteralPath $icon }
    Write-Host '已卸载。保留浏览器偏好、外部网页和 Windows 打印机。'
    return
}
$registered=Get-ItemPropertyValue -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Services\PrintHub' -Name ImagePath
if ($registered -ne ('"{0}\print-hub.exe" service' -f $root)) { throw '服务路径不匹配。' }
if ((Get-Item -LiteralPath $root -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw '安装目录异常。' }
$items=@('web','listen.txt','web-root.txt','printer-add','PrintHubAdd.exe','print-hub.exe')
$items += 'previous.txt'
$items += @(Get-ChildItem -LiteralPath $root -Directory -Force | Where-Object Name -Match '^rollback-[a-f0-9]{32}$' | Select-Object -ExpandProperty Name)
if ($Purge) { $items += 'data' }
$targets=foreach ($name in $items) {
    $path=[IO.Path]::GetFullPath((Join-Path $root $name))
    if ((Split-Path -Parent $path) -ne $root) { throw '路径不匹配。' }
    if (Test-Path -LiteralPath $path) {
        $item=Get-Item -LiteralPath $path -Force
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw '目录包含链接。' }
        if ($item.PSIsContainer -and (Get-ChildItem -LiteralPath $path -Recurse -Force -Attributes ReparsePoint)) { throw '目录包含链接。' }
        $path
    }
}
Stop-Service -Name PrintHub
(Get-Service PrintHub).WaitForStatus('Stopped',[TimeSpan]::FromSeconds(30))
if (Get-NetFirewallRule -Name PrintHub-PrivateLAN -ErrorAction SilentlyContinue) { Remove-NetFirewallRule -Name PrintHub-PrivateLAN }
& "$env:SystemRoot\System32\sc.exe" delete PrintHub
if ($LASTEXITCODE -ne 0) { throw '无法删除服务。' }
foreach ($target in $targets) { Remove-Item -LiteralPath $target -Recurse -Force }
if (!(Get-ChildItem -LiteralPath $root -Force)) { Remove-Item -LiteralPath $root }
