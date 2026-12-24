<p align="center">
  <img src="web/yewu-print.svg" width="80" alt="YewuPrint logo">
</p>

<h1 align="center">YewuPrint</h1>

<p align="center"><strong>Share USB printers and label printers from a Windows PC over your local network.</strong></p>

<p align="center">
  English · <a href="README.md">简体中文</a>
</p>

<p align="center">
  <a href="https://github.com/zzz281-cn/YewuPrint/releases/download/v3.0.0/YewuPrint-v3.0.0-windows-x64.zip"><strong>Download for Windows x64</strong></a> ·
  <a href="https://github.com/zzz281-cn/YewuPrint/releases/tag/v3.0.0">v3.0.0 release notes</a> ·
  <a href="releases/v3.0.0/SHA256SUMS.txt">SHA-256 checksums</a>
</p>

You can print from a phone even if your printer has no Wi-Fi. Install YewuPrint on the Windows PC connected to the printer, choose which queues to share, and scan the QR code from your phone. Anyone on the same network with access to the shared page can preview and print files from a browser without installing a printer driver on their device.

![Desktop workspace with a two-page report on the left and A4 color and duplex settings on the right](docs/images/en/office.png)

*This two-page report uses one sheet with long-edge duplex printing. These screenshots show the English workspace from the main branch with sample files and simulated printers.*

[Quick start](#quick-start) · [Mobile printing](#mobile-printing) · [Batch printing](#batch-printing) · [Label printing](#label-printing) · [Troubleshooting](#troubleshooting) · [Build from source](#build-from-source)

## Choose your language

Open the sidebar and select **English** or **简体中文** above the theme menu. On a phone, open the menu in the upper right first. Each browser remembers its own selection. The updated v3.0.0 ZIP includes both languages. If you installed an earlier v3.0.0 build, download and run the installer again to get the language switch.

## Quick start

1. On a **Windows 10 or 11 x64** PC, confirm that Windows can print to your USB or network printer.
2. Download and extract the entire ZIP archive. Run `YewuPrint-Setup.exe` and approve the Windows administrator prompt. The package includes the service and web interface.
3. Open the **页坞打印** desktop shortcut or visit the [local workspace](http://127.0.0.1:8631/) on the host PC. Drag in a PDF, PNG, or JPEG, or paste an image from the clipboard.
4. Select a printer and paper size. Under **Print range**, choose **Test one page** to check a single page. The full job will still include that page.

The workspace asks you to select a printer each time you open or refresh it, even when only one is online. Your choice applies to the workspace and leaves the Windows default printer alone.

### Find and manage printers

Open **Printers** on the host to find USB devices and network printers advertised over IPP, IPPS, or WSD. Select a device to add it through Windows. If two printers have the same model name, give them location notes such as *Reception* and *Warehouse*. Notes are saved in the current browser.

![Printers page showing an office printer and a label printer](docs/images/en/devices.png)

Open **Maintenance** to inspect ports, paper sizes, color support, and duplex settings. The main list shows confirmed online devices. **Other Windows queues** includes disconnected USB printers and WSD queues whose status is uncertain. Reconnect the device and select **Refresh status**.

![Maintenance page showing printer status, paper size, color and duplex support, software updates, and data controls](docs/images/en/maintenance.png)

## Mobile printing

On the host, open **Sharing** and enable sharing for each printer you want other people to use. You can share the office printer while keeping the label printer available only on the host.

![Sharing controls for each printer, alongside the host address and QR code](docs/images/en/sharing.png)

Connect your phone to Wi-Fi that can reach the host. Scan the QR code **on your own host screen** or enter the address shown there. Keep the PC awake and connected while sharing.

- Tap **Choose files** to open a document. For a paper receipt, tap **Camera** and adjust the four corners to straighten the photo.
- Pinch to zoom in **Preview** to inspect fine print at up to 300%. To change the printed size, use **Scale** under **Settings**.
- Choose the printer, paper, sides, and copies. Check the estimated sheet count before submitting.

<p align="center">
  <img src="docs/images/en/mobile-preview.png" width="38%" alt="Mobile document preview with page controls">
  <img src="docs/images/en/mobile-settings.png" width="38%" alt="Mobile settings for paper, orientation, color, duplex, and copies">
</p>

To print from a desktop application's print dialog, expand **Add as a system printer** and copy the queue's IPP address. Follow the instructions for Windows, macOS, or Linux. Compatibility depends on the client driver and document format.

## Batch printing

Select up to **20 files** per batch. Each file can be up to **48 MiB**, and each PDF can contain up to **200 pages**.

For example, to print two copies of the first page of two reports and three copies of a restock list, select all three files. Set the page range to `1` and copies to `2`, choose **Apply to all**, then change the restock list to three copies. The estimate should show **seven sheets** for single-sided printing.

![Three files with individual page ranges, print order, and copy counts](docs/images/en/batch.png)

- Drag thumbnails to reorder files. Enter a range such as `1,3-5` or leave it blank to print every page.
- For different quantities within one PDF, use **Per-page copies** in **Size** mode with splitting off. Set 1–99 copies per page or leave a field blank to inherit the file's copy count.
- Save paper, orientation, scaling, and position under **Presets**. Applying a preset resets the copy count to one.

If the preview warns that content extends beyond the paper, check the selected size. Choose **Fit and center** if you want to shrink the document. For barcodes or forms that must retain their original dimensions, check a single printed page first.

## Label printing

For an HPRT Q5, select **Custom label** and open your label PDF or image. The example below shows the built-in calibration sheet.

![HPRT Q5 calibration preview with a 100 mm roll width, 30 mm feed length, and 2 mm gap](docs/images/en/label.png)

| What you see | What to adjust |
| --- | --- |
| The preview has the wrong proportions | Measure across the roll for width and along the feed direction for one label's length. Enter the gap separately. The default label is 100 × 30 mm. |
| Every label is shifted by the same amount | Choose **Position** and drag the content, or use the arrow keys in 0.5 mm steps. **Pan** only moves the preview. |
| The offset grows with each label | Check the gap setting. Choose 1, 2, or 3 mm. The default is 2 mm. Gap calibration under **Maintenance** advances the paper. |
| You switch rolls frequently | Save each size under **Presets** and check orientation and barcode margins when switching presets. |

Custom Q5 labels use raw TSPL commands through the existing USB queue. Available sizes and features on other models depend on the Windows driver. See the [Q5 verification and calibration guide](docs/q5-verification.md) in Chinese.

## Troubleshooting

**My phone cannot open the workspace.** Use the address shown under **Sharing**. The loopback address `127.0.0.1` points to the device you are using. The standard installer allows TCP port 8631 from the local subnet on private Windows networks. Keep the workspace on a trusted network. For host-only access, run `YewuPrint-Setup.exe install --local`.

**Windows can print, but the printer is missing.** A queue installed for one Windows user may be inaccessible to the service. Run `兼容性检查.cmd` from the package for a read-only check. If the printer goes offline, YewuPrint keeps its sharing settings and waits for you to choose how to proceed.

**The connection dropped during a batch.** Check **Jobs** and the printed sheets before retrying. In the same browser tab, reselect the original files. YewuPrint matches files by name and content digest and skips those already accepted by default. **Sent to Windows** means the Windows spooler accepted the job. Check the printer for physical output.

**I am moving to a new PC.** Export settings under **Data management**. The export includes device preferences, templates, and sharing selections. Job history and original documents stay on the old PC. Review the printer names after importing.

## Build from source

With Rust, Cargo, Node.js, and npm installed, run these commands from the repository root on Windows.

```powershell
rustup target add wasm32-unknown-unknown
cargo build --release --locked --bins
npm --prefix web ci
npm --prefix web run build
cargo run --release --locked --bin yewu-tools -- package
cargo run --release --locked --bin yewu-tools -- verify
```

The installer files are in `release/windows/`. The ZIP archive and checksums are in `release/`. Run `cargo test --locked` and `npm --prefix web test` to test the service and web interface.

## Feedback and license

[Open an issue](https://github.com/zzz281-cn/YewuPrint/issues) for bugs or feature requests. Redact filenames, addresses, barcodes, and QR codes before sharing screenshots. Report security concerns privately using the [security policy](SECURITY.md).

YewuPrint is available under the [MIT License](LICENSE). See the [third-party notices](docs/qrcode-license.txt) for the QR code component.
