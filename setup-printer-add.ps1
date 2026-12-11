#Requires -RunAsAdministrator
param([Parameter(Mandatory)] [string] $Executable)

$ErrorActionPreference = 'Stop'
$root = Join-Path $env:ProgramData 'PrintHub'
$requests = Join-Path $root 'printer-add'
$helper = Join-Path $root 'PrintHubAdd.exe'
if ((Get-Item -LiteralPath $root -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw 'Unexpected Print Hub installation directory.'
}
if (!(Test-Path -LiteralPath $requests)) { New-Item -Path $requests -ItemType Directory | Out-Null }
$directory = Get-Item -LiteralPath $requests -Force
if (!$directory.PSIsContainer -or ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Unexpected request directory.'
}
if ((Test-Path -LiteralPath $helper) -and ((Get-Item -LiteralPath $helper -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Unexpected printer add executable.'
}

$admins = [Security.Principal.SecurityIdentifier]::new('S-1-5-32-544')
$permissions = @{
    'S-1-5-18' = 'FullControl'
    'S-1-5-32-544' = 'FullControl'
    'S-1-5-19' = 'Modify'
    'S-1-5-4' = 'ReadAndExecute'
}
$directoryAcl = [Security.AccessControl.DirectorySecurity]::new()
$directoryAcl.SetOwner($admins)
$directoryAcl.SetAccessRuleProtection($true, $false)
foreach ($entry in $permissions.GetEnumerator()) {
    $sid = [Security.Principal.SecurityIdentifier]::new($entry.Key)
    $rule = if ($entry.Key -eq 'S-1-5-4') {
        [Security.AccessControl.FileSystemAccessRule]::new($sid, 'ReadAndExecute', 'ObjectInherit', 'InheritOnly', 'Allow')
    } else {
        [Security.AccessControl.FileSystemAccessRule]::new($sid, $entry.Value, 'ContainerInherit,ObjectInherit', 'None', 'Allow')
    }
    $directoryAcl.AddAccessRule($rule)
}
Set-Acl -LiteralPath $requests -AclObject $directoryAcl

$staged = Join-Path $root ('PrintHubAdd-' + [guid]::NewGuid().ToString('n') + '.tmp')
Copy-Item -LiteralPath $Executable -Destination $staged
try {
    $fileAcl = [Security.AccessControl.FileSecurity]::new()
    $fileAcl.SetOwner($admins)
    $fileAcl.SetAccessRuleProtection($true, $false)
    $permissions['S-1-5-19'] = 'ReadAndExecute'
    foreach ($entry in $permissions.GetEnumerator()) {
        $sid = [Security.Principal.SecurityIdentifier]::new($entry.Key)
        $rule = [Security.AccessControl.FileSystemAccessRule]::new($sid, $entry.Value, 'Allow')
        $fileAcl.AddAccessRule($rule)
    }
    Set-Acl -LiteralPath $staged -AclObject $fileAcl
    Move-Item -LiteralPath $staged -Destination $helper -Force
} finally {
    if (Test-Path -LiteralPath $staged) { Remove-Item -LiteralPath $staged }
}

