#Requires -Version 5.1
param(
    [string] $Executable = (Join-Path $PSScriptRoot 'print-hub.exe'),
    [string] $Web = (Join-Path $PSScriptRoot 'web'),
    [ValidateRange(1,65535)] [int] $Port = 8631,
    [switch] $LocalOnly,
    [switch] $ElevatedWorker
)

$ErrorActionPreference = 'Stop'
function Install-UserEntryPoints {
    $add = Join-Path $env:ProgramData 'PrintHub/PrintHubAdd.exe'
    if (Test-Path -LiteralPath $add -PathType Leaf) {
        & (Join-Path $PSScriptRoot 'register-printer-add.ps1')
    }
    try { & (Join-Path $PSScriptRoot 'create-shortcut.ps1') -Port $Port }
    catch { Write-Warning "工作台已安装，无法创建桌面快捷方式：$_" }
}
$user = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if (!$user.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    if ($ElevatedWorker) { throw 'Windows 未授予安装所需的管理员权限。' }
    # Resolve paths before elevation, so the installer can start in any working directory.
    $exePath = (Resolve-Path -LiteralPath $Executable).Path.Replace("'", "''")
    $webPath = (Resolve-Path -LiteralPath $Web).Path.Replace("'", "''")
    $scriptPath = $PSCommandPath.Replace("'", "''")
    $command = "& '$scriptPath' -Executable '$exePath' -Web '$webPath' -Port $Port -ElevatedWorker"
    if ($LocalOnly) { $command += ' -LocalOnly' }
    $command = "try { $command } catch { Write-Host $_; Start-Sleep -Seconds 3; exit 1 }"
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($command))
    $powershell = Join-Path $env:SystemRoot 'System32/WindowsPowerShell/v1.0/powershell.exe'
    $process = Start-Process -FilePath $powershell -ArgumentList @(
        '-NoProfile', '-ExecutionPolicy', 'Bypass', '-EncodedCommand', $encoded
    ) -Verb RunAs -PassThru -Wait
    if ($process.ExitCode -eq 0) { Install-UserEntryPoints }
    exit $process.ExitCode
}
$serviceName = 'PrintHub'
$root = Join-Path $env:ProgramData $serviceName
$source = Get-Item -LiteralPath $Executable
$site = Get-Item -LiteralPath $Web
if ($source.PSIsContainer -or $source.Name -ne 'print-hub.exe' -or
    !$site.PSIsContainer -or !(Test-Path -LiteralPath (Join-Path $site.FullName 'index.html') -PathType Leaf)) {
    throw '请选择 print-hub.exe 和已构建的网页目录。'
}

function Protect-Directory {
    param([string] $Path, [string] $LocalServiceRights)
    $security = [System.Security.AccessControl.DirectorySecurity]::new()
    $security.SetAccessRuleProtection($true, $false)
    $security.SetOwner([System.Security.Principal.SecurityIdentifier]::new('S-1-5-32-544'))
    $rights = @{
        'S-1-5-18' = 'FullControl'
        'S-1-5-32-544' = 'FullControl'
        'S-1-5-19' = $LocalServiceRights
    }
    foreach ($entry in $rights.GetEnumerator()) {
        $sid = [System.Security.Principal.SecurityIdentifier]::new($entry.Key)
        $rule = [System.Security.AccessControl.FileSystemAccessRule]::new(
            $sid, $entry.Value, 'ContainerInherit,ObjectInherit', 'None', 'Allow'
        )
        $security.AddAccessRule($rule)
    }
    Set-Acl -LiteralPath $Path -AclObject $security
}

function Invoke-Sc {
    param([string[]] $Arguments)
    $info = [System.Diagnostics.ProcessStartInfo]::new((Join-Path $env:SystemRoot 'System32/sc.exe'))
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.Arguments = ($Arguments | ForEach-Object {
        $escaped = ($_ -replace '(\\*)"', '$1$1\"') -replace '(\\+)$', '$1$1'
        '"' + $escaped + '"'
    }) -join ' '
    $process = [System.Diagnostics.Process]::Start($info)
    try {
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { throw "sc.exe 失败，退出码 $($process.ExitCode)。" }
    } finally { $process.Dispose() }
}

$installed = Join-Path $root 'print-hub.exe'
$imagePath = '"{0}" service' -f $installed
$existing = Get-Service -Name $serviceName -ErrorAction SilentlyContinue
if ($existing) {
    $registered = Get-ItemPropertyValue -LiteralPath "HKLM:\SYSTEM\CurrentControlSet\Services\$serviceName" -Name ImagePath
    if ($registered -ne $imagePath) { throw '已存在同名服务，为保护现有程序，停止安装。' }
    if ($existing.Status -ne 'Stopped') {
        Stop-Service -Name $serviceName
        $existing.WaitForStatus('Stopped', [TimeSpan]::FromSeconds(30))
    }
}

foreach ($directory in @($root, (Join-Path $root 'data'), (Join-Path $root 'web'))) {
    if (!(Test-Path -LiteralPath $directory)) { New-Item -Path $directory -ItemType Directory | Out-Null }
    if ((Get-Item -LiteralPath $directory -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "安装目录不是普通目录：$directory"
    }
    Protect-Directory -Path $directory -LocalServiceRights $(if ($directory -eq (Join-Path $root 'data')) { 'Modify' } else { 'ReadAndExecute' })
}

Copy-Item -LiteralPath $source.FullName -Destination $installed -Force
$localAdd = Join-Path $source.DirectoryName 'print-hub-add.exe'
if (Test-Path -LiteralPath $localAdd -PathType Leaf) {
    & (Join-Path $PSScriptRoot 'setup-printer-add.ps1') -Executable $localAdd
}
$targetSite = Join-Path $root 'web'
Get-ChildItem -LiteralPath $site.FullName | ForEach-Object {
    Copy-Item -LiteralPath $_.FullName -Destination $targetSite -Recurse -Force
}
& $installed init $root
if ($LASTEXITCODE -ne 0) { throw '初始化失败。' }
$bind = if ($LocalOnly) { '127.0.0.1' } else { '0.0.0.0' }
[IO.File]::WriteAllText((Join-Path $root 'listen.txt'), ('{0}:{1}' -f $bind, $Port))

if (!$existing) {
    Invoke-Sc -Arguments @('create', $serviceName, 'binPath=', $imagePath, 'start=', 'auto',
        'obj=', 'NT AUTHORITY\LocalService', 'depend=', 'Spooler')
}
$rule = 'PrintHub-PrivateLAN'
$oldRule = Get-NetFirewallRule -Name $rule -ErrorAction SilentlyContinue
if ($LocalOnly) {
    if ($oldRule) { Disable-NetFirewallRule -Name $rule | Out-Null }
} elseif ($oldRule) {
    Set-NetFirewallRule -Name $rule -Enabled True -Profile Private -RemoteAddress LocalSubnet -LocalPort $Port | Out-Null
} else {
    $firewallArguments = @{
        Name = $rule; DisplayName = '页坞打印 · 局域网'; Direction = 'Inbound'; Action = 'Allow'
        Profile = 'Private'; RemoteAddress = 'LocalSubnet'; Protocol = 'TCP'; LocalPort = $Port; Program = $installed
    }
    New-NetFirewallRule @firewallArguments | Out-Null
}
Start-Service -Name $serviceName
(Get-Service -Name $serviceName).WaitForStatus('Running', [TimeSpan]::FromSeconds(20))
Write-Output "本机工作台 http://127.0.0.1:$Port/"
if (!$ElevatedWorker) { Install-UserEntryPoints }
