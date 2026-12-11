#Requires -Version 7.0
#Requires -RunAsAdministrator
param(
    [Parameter(Mandatory)]
    [string] $Executable
)

$ErrorActionPreference = 'Stop'
$serviceName = 'PrintHubQ5Probe'
$targetRoot = Join-Path $env:ProgramData $serviceName
$source = Get-Item -LiteralPath $Executable
if ($source.PSIsContainer -or $source.Name -ne 'print-hub-q5.exe') {
    throw 'Select the built print-hub-q5.exe file.'
}
if ((Get-Service -Name $serviceName -ErrorAction SilentlyContinue) -or
        (Test-Path -LiteralPath $targetRoot)) {
    throw "The probe service or its data directory already exists. Preserve the existing test records."
}

function Set-ProbeDirectoryAcl {
    param([string] $Directory, [System.Security.AccessControl.FileSystemRights] $ServiceRights)

    $acl = [System.Security.AccessControl.DirectorySecurity]::new()
    $acl.SetAccessRuleProtection($true, $false)
    $administrators = [System.Security.Principal.SecurityIdentifier]::new('S-1-5-32-544')
    $acl.SetOwner($administrators)
    $entries = @{
        'S-1-5-18' = 'FullControl' # SYSTEM
        'S-1-5-32-544' = 'FullControl' # Administrators
        'S-1-5-19' = $ServiceRights # LocalService
        'S-1-5-32-545' = 'ReadAndExecute' # Users can read the probe log
    }
    foreach ($entry in $entries.GetEnumerator()) {
        $sid = [System.Security.Principal.SecurityIdentifier]::new($entry.Key)
        $rule = [System.Security.AccessControl.FileSystemAccessRule]::new(
            $sid, $entry.Value, 'ContainerInherit,ObjectInherit', 'None', 'Allow'
        )
        $acl.AddAccessRule($rule)
    }
    Set-Acl -LiteralPath $Directory -AclObject $acl
}

function Invoke-ServiceControl {
    param([string[]] $Arguments)

    $start = [System.Diagnostics.ProcessStartInfo]::new((Join-Path $env:SystemRoot 'System32/sc.exe'))
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    foreach ($argument in $Arguments) { $start.ArgumentList.Add($argument) }
    $process = [System.Diagnostics.Process]::Start($start)
    try {
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { throw "sc.exe failed with exit code $($process.ExitCode)." }
    } finally { $process.Dispose() }
}

New-Item -Path $targetRoot -ItemType Directory | Out-Null
Set-ProbeDirectoryAcl -Directory $targetRoot -ServiceRights ReadAndExecute
$dataRoot = Join-Path $targetRoot 'data'
New-Item -Path $dataRoot -ItemType Directory | Out-Null
Set-ProbeDirectoryAcl -Directory $dataRoot -ServiceRights Modify
$installedExe = Join-Path $targetRoot $source.Name
Copy-Item -LiteralPath $source.FullName -Destination $installedExe

$imagePath = '"{0}" service' -f $installedExe
Invoke-ServiceControl -Arguments @('create', $serviceName, 'binPath=', $imagePath,
    'start=', 'demand', 'obj=', 'NT AUTHORITY\LocalService', 'depend=', 'Spooler')
try {
    # Only SYSTEM and administrators may start, stop, or send the print controls.
    Invoke-ServiceControl -Arguments @('sdset', $serviceName,
        'D:(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;CCLCSWLORC;;;AU)')
} catch {
    Invoke-ServiceControl -Arguments @('delete', $serviceName)
    throw
}
Write-Output "Registered $serviceName as a manual-start service. Log directory: $dataRoot"
