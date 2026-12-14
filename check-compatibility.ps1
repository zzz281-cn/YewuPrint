#Requires -Version 5.1
param([ValidateRange(1,65535)][int]$Port = 8631)
$ErrorActionPreference = 'Stop'
if (!$PSBoundParameters.ContainsKey('Port')) {
    $configured = Get-ItemPropertyValue -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Services\PrintHub' -Name YewuPort -ErrorAction SilentlyContinue
    if ($configured) { $Port = [int]$configured }
}
$base = "http://127.0.0.1:$Port"
function Get-DeskJson([string]$Uri) {
    $deadline = (Get-Date).AddSeconds(95)
    do {
        try {
            $result = Invoke-WebRequest -Uri $Uri -UseBasicParsing -TimeoutSec 15
            break
        } catch {
            if ([int]$_.Exception.Response.StatusCode -ne 503 -or (Get-Date) -ge $deadline) { throw }
            Write-Host '等待 Windows 驱动响应…'
            Start-Sleep -Seconds 4
        }
    } while ($true)
    [Text.Encoding]::UTF8.GetString($result.RawContentStream.ToArray()) | ConvertFrom-Json
}
$boot = Get-DeskJson "$base/api/bootstrap"
Write-Host "页坞打印 $($boot.version) · 只读检查，不提交打印作业"
if (!$boot.queues) { throw '没有已安装的队列。' }
$failures=0
foreach ($queue in $boot.queues) {
    $encoded = [uri]::EscapeDataString($queue.name)
    try {
        $caps=Get-DeskJson "$base/api/printers/$encoded"
        if ($caps.papers.id -contains 9) {
            foreach ($direction in @('false','true')) {
                $layout=Get-DeskJson "$base/api/printers/$encoded/layout?paper=9&landscape=$direction"
                if ($layout.printable_width -le 0 -or $layout.printable_height -le 0 -or
                    (($layout.width -gt $layout.height) -ne ($direction -eq 'true'))) { throw 'A4 方向或可打印区异常' }
            }
        }
        # IPP Get-Printer-Attributes, operation 0x000B.
        $packet=[byte[]](1,1,0,11,0,0,0,1,1,3)
        $response=Invoke-WebRequest -Uri "$base/printers/$encoded" -Method Post -ContentType application/ipp -Body $packet -UseBasicParsing -TimeoutSec 12
        $bytes=$response.Content
        if ($bytes.Length -lt 9 -or $bytes[2] -ne 0 -or $bytes[3] -ne 0) { throw 'IPP 状态接口未返回成功' }
        $state = if ($caps.offline) { $caps.reason } else { '队列未报告异常' }
        Write-Host "$($queue.name) · $state · IPP 正常 · 在队 $($caps.queued) · Q5 RAW $($caps.manual_gap)"
    } catch {
        $failures++
        Write-Warning "$($queue.name) · $($_.Exception.Message)"
    }
}
if ($failures) { throw "$failures 个队列需要复核，请检查驱动和连接后重试。" }
