# Compatibility entry for the 2.x updater and existing scripted installs.
[CmdletBinding()]
param([string]$Executable,[string]$Web,[ValidateRange(1,65535)][int]$Port,
      [switch]$OpenBrowser,[switch]$Rollback,[switch]$LocalOnly,[switch]$EnableLan)
$ErrorActionPreference = 'Stop'
if ($LocalOnly -and $EnableLan) { throw 'Conflicting network options.' }
$setup = Join-Path $PSScriptRoot 'YewuPrint-Setup.exe'
if ($Executable -or $Web) {
    if (!$Web -or !$Executable) { throw 'Specify both -Web and -Executable.' }
    $bin = Split-Path (Resolve-Path -LiteralPath $Executable).Path
    $site = (Resolve-Path -LiteralPath $Web).Path
    Push-Location -LiteralPath $PSScriptRoot
    try {
        & (Join-Path $bin 'yewu-tools.exe') package --bin $bin --web $site --folder-only
        if ($LASTEXITCODE) { throw 'Package build failed.' }
    } finally { Pop-Location }
    $setup = Join-Path $PSScriptRoot 'release/windows/YewuPrint-Setup.exe'
}
$options = @(if ($Rollback) { 'rollback' } else { 'install' })
if ($Port) { $options += "--port=$Port" }
if ($LocalOnly) { $options += '--local' }
if ($EnableLan) { $options += '--lan' }
& $setup @options | Out-Null
if ($LASTEXITCODE) { throw 'YewuPrint setup failed.' }
