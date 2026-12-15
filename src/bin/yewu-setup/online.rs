use super::*;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
const LIMIT: u64 = 128 * 1024 * 1024;

pub fn version(s: &str) -> Result<[u32; 3]> {
    let parts = s
        .split('.')
        .map(|x| {
            ensure!(
                !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()),
                "版本号无效"
            );
            Ok(x.parse::<u32>()?)
        })
        .collect::<Result<Vec<_>>>()?;
    parts.try_into().map_err(|_| anyhow::anyhow!("版本号无效"))
}
fn fetch(url: &str, ipp: bool) -> Result<Vec<u8>> {
    let mut cmd = platform::system("curl.exe")?;
    cmd.args([
        "-q",
        "-fsS",
        "--user-agent",
        "YewuPrint-Updater",
        "--max-filesize",
        "134217728",
    ]);
    if url.starts_with("http://127.0.0.1:") {
        let timeout = if url.contains("/api/printers/") {
            "185"
        } else {
            "15"
        };
        cmd.args(["--noproxy", "*", "--max-time", timeout]);
    } else {
        cmd.args([
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--location",
            "--max-time",
            "180",
        ]);
    }
    if ipp {
        cmd.args(["-H", "Content-Type: application/ipp", "--data-binary", "@-"])
            .stdin(Stdio::piped());
    }
    let mut child = cmd
        .arg(url)
        .stdout(Stdio::piped())
        .spawn()
        .context("无法运行 Windows curl.exe")?;
    if ipp {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&[1, 1, 0, 11, 0, 0, 0, 1, 1, 3])?;
    }
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .unwrap()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    let result = child.wait()?;
    ensure!(
        result.success() && bytes.len() as u64 <= LIMIT,
        "请求失败 {url}，请检查网络和服务状态"
    );
    Ok(bytes)
}
fn desk(url: &str, seconds: u64) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        match fetch(url, false) {
            Ok(bytes) => return Ok(serde_json::from_slice(&bytes)?),
            Err(e) if Instant::now() >= deadline => return Err(e),
            _ => std::thread::sleep(Duration::from_secs(1)),
        }
    }
}
pub fn bootstrap(port: u16) -> Result<Value> {
    desk(&format!("http://127.0.0.1:{port}/api/bootstrap"), 20)
}
fn queue_check(base: &str, name: &str) -> Result<String> {
    let id: String = name.bytes().map(|b| format!("%{b:02X}")).collect();
    let api = format!("{base}/api/printers/{id}");
    let caps = desk(&api, 95)?;
    if caps["papers"]
        .as_array()
        .is_some_and(|v| v.iter().any(|p| p["id"] == 9))
    {
        for landscape in [false, true] {
            let layout = desk(&format!("{api}/layout?paper=9&landscape={landscape}"), 95)?;
            let size = |k: &str| layout[k].as_f64().unwrap_or(0.);
            ensure!(
                size("printable_width") > 0.
                    && size("printable_height") > 0.
                    && (size("width") > size("height")) == landscape,
                "A4 方向或可打印区异常"
            );
        }
    }
    let ipp = fetch(&format!("{base}/printers/{id}"), true)?;
    ensure!(ipp.len() >= 9 && ipp[2..4] == [0, 0], "IPP 状态异常");
    Ok(format!(
        "{} · IPP 正常 · 在队 {} · Q5 RAW {}",
        caps["reason"].as_str().unwrap_or("队列未报告异常"),
        caps["queued"],
        caps["manual_gap"]
    ))
}
pub fn check(p: u16) -> Result<()> {
    let base = format!("http://127.0.0.1:{p}");
    let boot = desk(&format!("{base}/api/bootstrap"), 95)?;
    let mut report = String::from("只读检查，未提交打印作业。\n");
    let mut failed = false;
    for q in boot["queues"]
        .as_array()
        .filter(|v| !v.is_empty())
        .context("未发现队列")?
    {
        let name = q["name"].as_str().context("无效的队列名称")?;
        let result = queue_check(&base, name).unwrap_or_else(|e| {
            failed = true;
            format!("{e:#}")
        });
        report.push_str(&format!("\n{name} · {result}"));
    }
    ensure!(!failed, "{report}");
    dialog(&report, MB_ICONINFORMATION);
    Ok(())
}
fn asset(release: &Value) -> Result<(String, String, String)> {
    ensure!(
        release["prerelease"] == false && release["draft"] == false,
        "没有稳定版本"
    );
    let v = release["tag_name"]
        .as_str()
        .and_then(|v| v.strip_prefix('v'))
        .context("无效的版本标签")?;
    version(v)?;
    let name = format!("YewuPrint-v{v}-windows-x64.zip");
    let mut assets = release["assets"]
        .as_array()
        .context("缺少安装包")?
        .iter()
        .filter(|a| a["name"] == name);
    let digest = assets
        .next()
        .and_then(|a| a["digest"].as_str())
        .and_then(|d| d.strip_prefix("sha256:"))
        .context("缺少 SHA-256 校验值")?;
    ensure!(
        assets.next().is_none()
            && digest.len() == 64
            && digest.bytes().all(|b| b.is_ascii_hexdigit()),
        "安装包重复或摘要无效"
    );
    Ok((v.into(), name, digest.to_ascii_lowercase()))
}
fn unpack(bytes: Vec<u8>, dir: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
    ensure!(zip.len() < 4096, "压缩包文件过多");
    let mut remaining = LIMIT * 2;
    fs::create_dir_all(dir.join("web/assets"))?;
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let Some(name) = entry.name().strip_prefix("页坞打印/") else {
            continue;
        };
        if !matches!(
            name,
            "YewuPrint-Setup.exe" | "print-hub.exe" | "print-hub-add.exe" | "web/index.html"
        ) {
            let Some(file) = name.strip_prefix("web/assets/") else {
                continue;
            };
            ensure!(
                !file.is_empty()
                    && !file.starts_with('.')
                    && !file.ends_with('.')
                    && file
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
                "网页资源名称无效"
            );
        }
        let mut out = fs::File::create_new(dir.join(name))?;
        let n = std::io::copy(&mut entry.take(remaining + 1), &mut out)?;
        remaining = remaining.checked_sub(n).context("解压大小超出限制")?;
    }
    Ok(())
}
pub fn update() -> Result<()> {
    let current = bootstrap(port()?)?;
    let v = version(current["version"].as_str().context("无法读取当前版本")?)?;
    let release: Value = serde_json::from_slice(&fetch(
        "https://api.github.com/repos/zzz281-cn/YewuPrint/releases/latest",
        false,
    )?)?;
    let (latest, name, digest) = asset(&release)?;
    if version(&latest)? <= v {
        dialog("当前版本已是最新或高于公开版本。", MB_ICONINFORMATION);
        return Ok(());
    }
    if dialog(
        &format!("下载并验证页坞打印 v{latest}？"),
        MB_YESNO | MB_ICONQUESTION,
    ) != IDYES
    {
        return Ok(());
    }
    let bytes = fetch(
        &format!("https://github.com/zzz281-cn/YewuPrint/releases/download/v{latest}/{name}"),
        false,
    )?;
    ensure!(
        format!("{:x}", Sha256::digest(&bytes)) == digest,
        "安装包 SHA-256 校验失败"
    );
    let mut id = [0u8; 16];
    getrandom::fill(&mut id).map_err(|_| anyhow::anyhow!("无法生成临时目录名"))?;
    let dir = env::temp_dir().join(format!("YewuPrint-{:032x}", u128::from_le_bytes(id)));
    fs::create_dir(&dir)?;
    let result = unpack(bytes, &dir).and_then(|_| {
        let code = Command::new(dir.join("YewuPrint-Setup.exe"))
            .arg("install")
            .creation_flags(0x08000000)
            .status()?;
        ensure!(code.success(), "更新未完成");
        Ok(())
    });
    let _ = fs::remove_dir_all(dir);
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_checks() {
        let mut r = serde_json::json!({"tag_name":"v2.10.0","draft":false,"prerelease":false,"assets":[{"name":"YewuPrint-v2.10.0-windows-x64.zip","digest":format!("sha256:{}","a".repeat(64))}]});
        assert!(version(&asset(&r).unwrap().0).unwrap() > version("2.9.9").unwrap());
        let duplicate = r["assets"][0].clone();
        r["assets"].as_array_mut().unwrap().push(duplicate);
        assert!(asset(&r).is_err());
        r["tag_name"] = "v2.10.0-beta".into();
        assert!(asset(&r).is_err());
    }
}
