#Requires -Version 5.1
$ErrorActionPreference = 'Stop'
$helper = Join-Path $env:ProgramData 'PrintHub/PrintHubAdd.exe'
if (!(Test-Path -LiteralPath $helper -PathType Leaf)) { throw 'Print Hub printer add component is missing.' }
$path = 'Software\Classes\printhub-add'
$command = '"{0}" "%1"' -f $helper
$existing = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("$path\shell\open\command")
if ($existing) {
    try {
        if ($existing.GetValue('') -ne $command) { throw 'The printhub-add protocol is assigned to another application.' }
    } finally { $existing.Dispose() }
}
$protocol = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($path)
try {
    $protocol.SetValue('', 'URL:Print Hub Add Printer')
    $protocol.SetValue('URL Protocol', '')
    $key = $protocol.CreateSubKey('shell\open\command')
    try { $key.SetValue('', $command) } finally { $key.Dispose() }
} finally { $protocol.Dispose() }
