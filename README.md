# 页坞打印 · YewuPrint

<img src="yewu-print.png" alt="页坞打印图标" width="88">

**把 Windows 办公打印机和标签机接到同一个网页。**

页坞打印在连接打印机的 Windows 主机上运行 Rust 服务。主机用户在网页打开共享开关，同一局域网的电脑和手机就能预览文件、设置纸张并提交打印。

## 功能

| 功能 | 可做的事 |
| --- | --- |
| 网页打印 | 选择、拖入 PDF、PNG、JPEG，也可粘贴图片。支持多页预览、放大、位置微调和份数。驱动支持的色彩、单双面选项直接显示。 |
| 局域网共享 | 主机逐台开启共享。其他设备仅能使用已共享的队列，无法修改主机设置。 |
| 设备发现 | 扫描本机 USB 和通告 IPP、IPPS 或 WSD 的局域网设备，显示在线、离线或待确认。选中设备后由 Windows 添加驱动和队列，完成后刷新列表。 |
| 汉印 HPRT Q5 | 使用现有 USB 队列发送 TSPL RAW 标签，支持 1、2、3 mm 间隙、上下左右微调和自动间隙校准。 |
| 本机维护 | 查看各 Windows 队列的状态和驱动能力，设置工作台默认打印机，并为支持 A4 的设备预览测试页。 |
| 打印任务 | 查看作业状态和历史，根据状态进行暂停、继续、取消或重打。 |
| 系统打印 | 已共享的队列提供 IPP 地址，可在支持的系统客户端中手动添加。 |

## 快速开始

[下载 Windows x64 安装包](releases/v0.1.3/YewuPrint-v0.1.3-windows-x64.zip) · [查看 v0.1.3 发布说明](releases/v0.1.3/RELEASE_NOTES.md)

需要一台 **Windows 10 或 11 x64** 主机，并先在 Windows 中安装打印机驱动和队列。使用 Windows x64 安装包时，解压后运行 `安装.cmd`，再双击桌面上的 **页坞打印**。也可以按下文从源码构建和安装。

1. 在主机的 [本机工作台](http://127.0.0.1:8631/) 选择文件和打印机，确认预览后提交。
2. 需要共享时，在主机打开「局域网」，打开相应的打印机开关，然后把页面上显示的地址发给同一网络的设备。
3. Windows 配置为「专用网络」时，安装程序添加的防火墙规则允许本地子网访问 TCP `8631`。需要仅本机访问时，用安装脚本的 `-LocalOnly` 参数。

## 兼容范围

- 办公打印机使用 Windows 驱动。彩色、双面和可选纸型取决于驱动能力。按 Windows 用户单独安装的共享队列还需要授予服务访问权限，或改装为本机队列。
- 在「维护」页可选任一已安装的打印机，查看队列状态、端口及驱动报告的纸型、彩色和自动双面能力。支持 A4 的设备可以先预览测试页，再按需要提交打印。喷嘴检查和清洁等功能在 Windows 打印首选项或厂商工具中操作。
- Q5 选择「自定义标签」时，默认卷宽 **100 mm**、走纸长度 **30 mm**、间隙 **2 mm**。上下左右微调每次 **0.5 mm**，也可直接输入。换纸后可到「维护」校准间隙，校准会走纸。
- 浏览器支持 PDF、PNG、JPEG。IPP 也接收八位灰度或 RGB PWG Raster，系统客户端能否接入取决于驱动和支持的文档格式。
- 「已交给 Windows」表示 Windows 打印后台已经接收作业。具体出纸结果以打印机和纸面为准。Q5 的验证方法见 [实机验证与校准](docs/q5-verification.md)。

## 从源码构建

使用 Windows x64、Rust stable（MSVC 工具链和 C++ Build Tools）和 Node.js **22.12+**。在仓库根目录运行：

```powershell
cargo build --release --locked --bins
npm --prefix web ci
npm --prefix web run build
.\install.ps1 -Executable .\target\release\print-hub.exe -Web .\web\dist
```

Windows 服务名为 `PrintHub`，以 `LocalService` 运行。安装目录为 `%ProgramData%\PrintHub`，其中的 `data` 存放作业记录和待打印文件。更新安装会保留设置和作业数据。用桌面快捷方式打开主机网页即可更改共享、设置默认打印机及校准 Q5，局域网设备可以向已共享的打印机提交作业。

开发时可用 `npm --prefix web run dev` 独立预览网页。运行 `cargo test --locked` 和 `npm --prefix web test` 执行测试。

## 项目结构

| 路径 | 用途 |
| --- | --- |
| `src/bin/print-hub/` | Windows 服务、HTTP 和 IPP 接口、队列调度、打印与设备发现 |
| `src/bin/print-hub-add.rs` | 网页触发的 Windows 打印机添加组件 |
| `src/main.rs` | Q5 RAW 和 USB 重连验证工具 |
| `web/` | 网页工作台、PDF.js 预览和前端测试 |
| `install.ps1` | 安装 Windows 服务、局域网防火墙规则和桌面快捷方式 |
