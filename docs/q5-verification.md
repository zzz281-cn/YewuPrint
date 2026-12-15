# 汉印 Q5 实机验证与校准

验证服务使用现有本机 HPRT Q5 队列，以 Windows LocalService 账户提交 TSPL RAW 样张。每次打印控制请求最多提交一张，日志记录 USB 连接状态、样张编号及 Windows 作业编号。纸面检查决定实际出纸是否通过。

## 构建

在本目录用已配置 Windows 链接器的 Rust 工具链运行 `cargo build --release --locked` 和 `cargo test --locked`。可执行文件的 `status` 命令只读取原队列端口、Q5 USB 设备及作业数量。

使用 Windows GNU 目标构建时，可执行文件位于 `target\x86_64-pc-windows-gnu\release\print-hub-q5.exe`，可用 `--exe` 指定这个文件。

## 注册与验证

先用 `--check` 只读核对程序和目录。注册服务和发送控制命令需要管理员权限。Rust 工具把二进制和日志目录放进 `%ProgramData%\PrintHubQ5Probe`，注册手动启动的验证服务。

```powershell
.\target\release\yewu-tools.exe install-probe --check
.\target\release\yewu-tools.exe install-probe
```

1. 量出单张白色标签的宽、走纸长度和标签间隙，单位为毫米。用这三个值替换下面的示例，保持 Q5 已装纸、已开机，原队列现有作业已结束。

   ```powershell
   sc.exe start PrintHubQ5Probe 100 30 3
   sc.exe control PrintHubQ5Probe 128
   Get-Content -LiteralPath "$env:ProgramData\PrintHubQ5Probe\data\probe.log" -Tail 12
   ```

2. 核对纸面只出一张，记录纸面的 `Q5-...` 编号与日志中的 Windows 作业编号。宽度至少 60 mm 时，样张上的横线应为 50 mm，较窄时应为 12.5 mm。确认纸面结果及 Windows 作业状态后，用 `sc.exe control PrintHubQ5Probe 129` 结束本次验证。
3. 保持服务运行。拔下 Q5 的 USB 线，等日志出现 `usb_present=false`。插回原 USB 插口，等**原队列**出现 `usb_present=true` 且 `queue_blocked=false`。再次发送 `128`，核对新编号的一张标签出纸，再发送 `129`。记录拔插前后端口、两个样张及作业编号。
4. 若在交付中断开 USB，保留 `pending-probe.txt`，记录 Windows 是否仍挂着该作业。插回后先核对 Windows 作业和纸面，确认结果后再发送 `129`。服务只在收到 `128` 时提交新样张，Windows 打印后台可继续处理它已接手的作业。

验证结束后可用 `sc.exe stop PrintHubQ5Probe` 停止服务，再用 `sc.exe delete PrintHubQ5Probe` 删除这项验证服务的注册。日志和待核对记录保存在原目录。

## Q5 间隙校准

验证服务在使用带间隙的标签纸时提供 `130` 和 `131`。校准使用汉印 TSPL 的无参数 `GAPDETECT`，由设备实际走纸学习标签长度和间隙。 [适用机型与校准指令](https://www.zkh.com/zkhweb/donwFiles/%E4%BA%A7%E5%93%81%E8%AF%B4%E6%98%8E.pdf?target=%2Fgoods%2FdownLoadFileByPath%2FAA3432276%3FfileName%3D%E4%BA%A7%E5%93%81%E8%AF%B4%E6%98%8E.pdf%26relativePath%3DPRODUCT%252FPSD%252FPSD_AA3432276_01.pdf#page=11)

1. 装好带间隙的新纸卷、合盖，等队列空闲。在管理员 PowerShell 执行 `sc.exe control PrintHubQ5Probe 130`，观察走纸直到停稳。
2. 核对纸张定位，执行 `sc.exe control PrintHubQ5Probe 129`，将这次操作标记为已核对。Windows 接收作业编号和现场检查分别记录。
3. 执行 `sc.exe control PrintHubQ5Probe 131` 试打一张。此样张沿用打印机的纸张尺寸和间隙设置。纸面结果核对完再执行 `129`。

更新已有服务时，在原验收记录保存后停止 `PrintHubQ5Probe`，用新编译的 `print-hub-q5.exe` 替换 `%ProgramData%\PrintHubQ5Probe\print-hub-q5.exe`，保留 `data` 目录，然后以当前纸卷的宽、长和间隙启动。若更换了规格，用新规格启动后再校准。网页「维护 → 标签间隙校准」从日志显示就绪状态，提供对应的管理员操作命令。

