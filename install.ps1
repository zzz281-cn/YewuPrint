#Requires -Version 5.1
param(
    [string] $Executable = (Join-Path $PSScriptRoot 'print-hub.exe'),
    [string] $Web = (Join-Path $PSScriptRoot 'web'),
    [ValidateRange(1,65535)] [int] $Port = 8631,
    [switch] $LocalOnly,
    [switch] $EnableLan,
    [switch] $Rollback,
    [switch] $OpenBrowser,
    [switch] $ElevatedWorker
)

$ErrorActionPreference = 'Stop'
if ($LocalOnly -and $EnableLan) { throw '请选择一种网络模式。' }
$serviceKey = 'HKLM:\SYSTEM\CurrentControlSet\Services\PrintHub'
function Install-UserEntryPoints {
    $Port = [int](Get-ItemPropertyValue -LiteralPath $serviceKey -Name YewuPort)
    $add = Join-Path $env:ProgramData 'PrintHub/PrintHubAdd.exe'
    if (Test-Path -LiteralPath $add -PathType Leaf) {
        & (Join-Path $PSScriptRoot 'register-printer-add.ps1')
    }
    try { & (Join-Path $PSScriptRoot 'create-shortcut.ps1') -Port $Port }
    catch { Write-Warning "工作台已安装，无法创建桌面快捷方式：$_" }
    if ($OpenBrowser) { Start-Process "http://127.0.0.1:$Port/" }
}
$user = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if (!$user.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    if ($ElevatedWorker) { throw 'Windows 未授予安装所需的管理员权限。' }
    # Resolve paths before elevation, so the installer can start in any working directory.
    $exePath = (Resolve-Path -LiteralPath $Executable).Path.Replace("'", "''")
    $webPath = (Resolve-Path -LiteralPath $Web).Path.Replace("'", "''")
    $scriptPath = $PSCommandPath.Replace("'", "''")
    $command = "& '$scriptPath' -Executable '$exePath' -Web '$webPath' -ElevatedWorker"
    if ($PSBoundParameters.ContainsKey('Port')) { $command += " -Port $Port" }
    if ($EnableLan) { $command += ' -EnableLan' }
    if ($Rollback) { $command += ' -Rollback' }
    if ($LocalOnly) { $command += ' -LocalOnly' }
    $command = "try { $command } catch { Write-Host `$_; Start-Sleep -Seconds 3; exit 1 }"
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($command))
    $powershell = Join-Path $env:SystemRoot 'System32/WindowsPowerShell/v1.0/powershell.exe'
    $process = Start-Process -FilePath $powershell -ArgumentList @(
        '-NoProfile', '-ExecutionPolicy', 'Bypass', '-EncodedCommand', $encoded
    ) -Verb RunAs -WindowStyle Hidden -PassThru -Wait
    if ($process.ExitCode -eq 0) { Install-UserEntryPoints }
    exit $process.ExitCode
}
$serviceName = 'PrintHub'
$root = Join-Path $env:ProgramData $serviceName
$expectedVersion = '2.2.0'
$pointer = Join-Path $root 'previous.txt'
if ($Rollback) {
    $id = [IO.File]::ReadAllText($pointer).Trim()
    if ($id -notmatch '^rollback-[a-f0-9]{32}$') { throw '找不到有效的回退版本。' }
    $previous = Join-Path $root $id
    foreach ($folder in @($root,$previous)) {
        if ((Get-Item -LiteralPath $folder -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw '回退目录异常。' }
    }
    if (Get-ChildItem -LiteralPath $previous -Recurse -Force -Attributes ReparsePoint) { throw '回退文件异常。' }
    $Executable = Join-Path $previous 'print-hub.exe'
    $Web = Join-Path $previous 'web'
    $expectedVersion = [IO.File]::ReadAllText((Join-Path $previous 'version.txt')).Trim()
    if ($expectedVersion -notmatch '^\d+\.\d+\.\d+$') { throw '无效的版本记录。' }
}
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
if ($Rollback -and !$existing) { throw '没有已安装的服务。' }
if ($existing) {
    $registered = Get-ItemPropertyValue -LiteralPath "HKLM:\SYSTEM\CurrentControlSet\Services\$serviceName" -Name ImagePath
    if ($registered -ne $imagePath) { throw '已存在同名服务，为保护现有程序，停止安装。' }
    $listener = [IO.File]::ReadAllText((Join-Path $root 'listen.txt')).Trim()
    if ($listener -notmatch '^(127\.0\.0\.1|0\.0\.0\.0):(\d+)$') { throw '请检查原服务监听配置。' }
    if (!$PSBoundParameters.ContainsKey('Port')) { $Port = [int]$Matches[2] }
    $previousPort = [int]$Matches[2]
    if (!$EnableLan -and $Matches[1] -eq '127.0.0.1') { $LocalOnly = $true }
}
if (!(Test-Path -LiteralPath (Join-Path $site.FullName 'assets') -PathType Container)) { throw '网页资源不完整。' }
foreach ($directory in @($root, (Join-Path $root 'data'), (Join-Path $root 'web'))) {
    if (!(Test-Path -LiteralPath $directory)) { New-Item -Path $directory -ItemType Directory | Out-Null }
    if ((Get-Item -LiteralPath $directory -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "安装目录不是普通目录：$directory"
    }
    Protect-Directory -Path $directory -LocalServiceRights $(if ($directory -eq (Join-Path $root 'data')) { 'Modify' } else { 'ReadAndExecute' })
}

$backup = Join-Path $root ('rollback-' + [guid]::NewGuid().ToString('N'))
$rule = 'PrintHub-PrivateLAN'
$oldRule = Get-NetFirewallRule -Name $rule -ErrorAction SilentlyContinue
$wasRunning = $existing -and $existing.Status -eq 'Running'
$preserveRule = $existing -and !$EnableLan -and !$PSBoundParameters.ContainsKey('LocalOnly') -and ($Port -eq $previousPort)
$created = $false
$changed = $false
$items = @('print-hub.exe','PrintHubAdd.exe','listen.txt','web')
function Assert-Idle {
    $deskPath = Join-Path $root 'data/desk.json'
    if (Test-Path -LiteralPath $deskPath) {
        $deskData = [IO.File]::ReadAllText($deskPath) | ConvertFrom-Json
        if ($deskData.jobs | Where-Object { $_.status -in @('receiving','queued','held','delivering') }) {
            throw '存在未完成的打印任务，请等队列空闲后重试。'
        }
    }
}
if ($existing) { Assert-Idle }
foreach ($item in $items) {
    $path = Join-Path $root $item
    if ((Test-Path -LiteralPath $path) -and ((Get-Item -LiteralPath $path -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "拒绝链接路径 $path" }
}
if ($existing) {
    $oldVersion = $null
    if ($wasRunning) {
        $oldVersion = (Invoke-RestMethod -Uri "http://127.0.0.1:$previousPort/api/bootstrap" -UseBasicParsing -TimeoutSec 15).version
    } elseif ([IO.File]::ReadAllText((Join-Path $root 'web/index.html')) -match 'yewu-(\d+\.\d+\.\d+)') {
        $oldVersion = $Matches[1]
    }
    [void](New-Item -Path $backup -ItemType Directory)
    if ($oldVersion -match '^\d+\.\d+\.\d+$') { [IO.File]::WriteAllText((Join-Path $backup 'version.txt'),$oldVersion) }
    foreach ($item in $items) {
        $path = Join-Path $root $item
        if (Test-Path -LiteralPath $path) { Copy-Item -LiteralPath $path -Destination $backup -Recurse }
    }
}
try {
if ($existing -and $existing.Status -ne 'Stopped') {
    Stop-Service -Name $serviceName
    $existing.WaitForStatus('Stopped', [TimeSpan]::FromSeconds(30))
}
if ($existing) { Assert-Idle }
$changed = $true
Copy-Item -LiteralPath $source.FullName -Destination $installed -Force
$localAdd = Join-Path $source.DirectoryName 'print-hub-add.exe'
if ($Rollback) { $localAdd = Join-Path $previous 'PrintHubAdd.exe' }
if (Test-Path -LiteralPath $localAdd -PathType Leaf) {
    & (Join-Path $PSScriptRoot 'setup-printer-add.ps1') -Executable $localAdd
}
$targetSite = Join-Path $root 'web'
. (Join-Path $PSScriptRoot 'web-assets.ps1')
$previousAssets = $null
try { $previousAssets = @(Get-PrintHubAssetSet -SiteRoot $targetSite) }
catch { Write-Warning '未能核对旧网页清单，将保留旧资源。' }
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
    $created = $true
    Invoke-Sc -Arguments @('failure',$serviceName,'reset=','86400','actions=','restart/5000/restart/15000/restart/60000')
    Invoke-Sc -Arguments @('failureflag',$serviceName,'1')
}
if ($preserveRule) {
    # Preserve the existing network configuration on a version-only upgrade.
} elseif ($LocalOnly) {
    if ($oldRule) { Disable-NetFirewallRule -Name $rule | Out-Null }
} elseif ($oldRule) {
    Set-NetFirewallRule -Name $rule -Enabled True -LocalPort $Port | Out-Null
} else {
    $firewallArguments = @{
        Name = $rule; DisplayName = '页坞打印 · 局域网'; Direction = 'Inbound'; Action = 'Allow'
        Profile = 'Private'; RemoteAddress = 'LocalSubnet'; Protocol = 'TCP'; LocalPort = $Port; Program = $installed
    }
    New-NetFirewallRule @firewallArguments | Out-Null
}
Start-Service -Name $serviceName
(Get-Service -Name $serviceName).WaitForStatus('Running', [TimeSpan]::FromSeconds(20))
$health = Invoke-RestMethod -Uri "http://127.0.0.1:$Port/api/bootstrap" -UseBasicParsing -TimeoutSec 20
if ($health.version -ne $expectedVersion) { throw '服务版本检查失败。' }
New-ItemProperty -LiteralPath $serviceKey -Name YewuPort -PropertyType DWord -Value $Port -Force | Out-Null
} catch {
    $problem = $_
    if ($changed) {
        if ($existing -or $created) { Stop-Service -Name $serviceName -ErrorAction SilentlyContinue }
        if ($created) { Invoke-Sc -Arguments @('delete',$serviceName) }
        if ($preserveRule) { } elseif (!$oldRule) { Remove-NetFirewallRule -Name $rule -ErrorAction SilentlyContinue }
        elseif ($existing) { Set-NetFirewallRule -Name $rule -Enabled $oldRule.Enabled -LocalPort $previousPort | Out-Null }
        if ($existing) {
            foreach ($item in $items) {
                $original = Join-Path $backup $item
                if (Test-Path -LiteralPath $original) {
                    if ($item -eq 'PrintHubAdd.exe') {
                        & (Join-Path $PSScriptRoot 'setup-printer-add.ps1') -Executable $original
                    } else { Copy-Item -LiteralPath $original -Destination $root -Recurse -Force }
                }
            }
        }
    }
    if ($wasRunning -and (Get-Service -Name $serviceName).Status -eq 'Stopped') { Start-Service -Name $serviceName }
    throw $problem
}
if ($existing -and $oldVersion -and $oldVersion -ne $expectedVersion) {
    $stagedPointer = Join-Path $root ('previous-' + [guid]::NewGuid().ToString('N') + '.tmp')
    [IO.File]::WriteAllText($stagedPointer,(Split-Path -Leaf $backup))
    if (Test-Path -LiteralPath $pointer) {
        $oldPointer = "$stagedPointer.bak"
        [IO.File]::Replace($stagedPointer,$pointer,$oldPointer)
        Remove-Item -LiteralPath $oldPointer -Force -ErrorAction SilentlyContinue
    }
    else { [IO.File]::Move($stagedPointer,$pointer) }
}
function Remove-OldPrintHubVersions {
    $base = [IO.Path]::GetFullPath((Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) 'PrintHub'))
    if ($base -ne $root -or !(Test-Path -LiteralPath $pointer -PathType Leaf)) { return }
    $keep = [IO.File]::ReadAllText($pointer).Trim()
    if ($keep -notmatch '^rollback-[a-f0-9]{32}$') { return }
    $last = Join-Path $base $keep
    foreach ($file in 'web/index.html','version.txt','print-hub.exe') {
        if (!(Test-Path -LiteralPath (Join-Path $last $file) -PathType Leaf)) { return }
    }
    foreach ($dir in Get-ChildItem -LiteralPath $base -Directory -Force) {
        if ($dir.Name -eq $keep -or $dir.Name -notmatch '^rollback-[a-f0-9]{32}$') { continue }
        if ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint) { continue }
        $target = (Resolve-Path -LiteralPath $dir.FullName).ProviderPath
        if ((Split-Path -Parent $target) -ne $base -or (Split-Path -Leaf $target) -ne $dir.Name) { continue }
        if (!(Test-Path -LiteralPath (Join-Path $target 'version.txt') -PathType Leaf)) { continue }
        if (Get-ChildItem -LiteralPath $target -Force | Where-Object { $_.Name -notin ($items + 'version.txt') }) { continue }
        if (Get-ChildItem -LiteralPath $target -Recurse -Force -Attributes ReparsePoint) { continue }
        Remove-Item -LiteralPath $target -Recurse -Force
    }
}
try { if ($null -ne $previousAssets) { Remove-ExpiredPrintHubAssets -SiteRoot $targetSite -Previous $previousAssets } }
catch { Write-Warning "保留了旧网页资源。$_" }
try { Remove-OldPrintHubVersions } catch { Write-Warning '旧版备份未清理，当前安装正常。' }
Write-Output "本机工作台 http://127.0.0.1:$Port/"
if (!$ElevatedWorker) { Install-UserEntryPoints }
