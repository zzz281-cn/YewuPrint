//! Build a portable Windows package from the exact Cargo and Vite outputs.
//! Never include the build tree, session state or unrelated local documents.
use super::{files, host::plain, site::Site};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const ROOT: &str = "页坞打印/";
const SUMS: &str = "SHA256SUMS.txt";
const MAX_DOWNLOAD: u64 = 128 * 1024 * 1024;
const BINARIES: [(&str, &str); 3] = [
    ("print-hub.exe", "print-hub.exe"),
    ("print-hub-add.exe", "print-hub-add.exe"),
    ("yewu-setup.exe", "YewuPrint-Setup.exe"),
];
const SUPPORT: [(&str, &str); 9] = [
    ("Install-PrintHub.cmd", "安装.cmd"),
    ("Check-PrintHub.cmd", "兼容性检查.cmd"),
    ("Update-PrintHub.cmd", "一键更新.cmd"),
    ("Rollback-PrintHub.cmd", "回退版本.cmd"),
    ("Uninstall-PrintHub.cmd", "卸载.cmd"),
    ("install.ps1", "install.ps1"),
    ("LICENSE", "LICENSE"),
    ("yewu-print.ico", "yewu-print.ico"),
    ("docs/windows-v3.md", "使用说明.md"),
];

fn archive_name() -> String {
    format!("YewuPrint-v{VERSION}-windows-x64.zip")
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}
#[derive(Deserialize)]
struct Package {
    name: String,
    version: String,
    source: Option<String>,
    manifest_path: PathBuf,
    license: Option<String>,
    license_file: Option<String>,
}

fn dependencies() -> Result<Vec<Package>> {
    let toolchain = Command::new("rustc").arg("-vV").output()?;
    ensure!(toolchain.status.success(), "无法读取 Rust 构建工具链");
    let version = String::from_utf8(toolchain.stdout)?;
    let host = version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .context("无法识别 Rust 目标平台")?;
    ensure!(
        host.starts_with("x86_64-pc-windows-"),
        "请使用 Windows x64 工具链"
    );
    let output = Command::new("cargo")
        .args([
            "metadata",
            "--offline",
            "--locked",
            "--format-version",
            "1",
            "--filter-platform",
            host,
        ])
        .output()?;
    ensure!(
        output.status.success(),
        "无法读取依赖许可信息 {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut metadata: Metadata = serde_json::from_slice(&output.stdout)?;
    ensure!(
        metadata
            .packages
            .iter()
            .any(|p| p.name == "print-hub-q5" && p.version == VERSION && p.source.is_none()),
        "Rust 工具与当前仓库版本不一致，请重新构建"
    );
    metadata.packages.retain(|pkg| pkg.source.is_some());
    metadata
        .packages
        .sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok(metadata.packages)
}
fn license_entry(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    ["LICENSE", "LICENCE", "COPYING", "UNLICENSE", "NOTICE"]
        .iter()
        .any(|key| name.starts_with(key))
}
fn include_license(src: &Path, dest: &Path) -> Result<()> {
    plain(src)?;
    if src.is_file() {
        return files::copy_new(src, dest);
    }
    files::directory(dest)?;
    for name in files::list(src)? {
        let target = dest.join(&name);
        files::directory(target.parent().unwrap())?;
        files::copy_new(&src.join(name), &target)?;
    }
    Ok(())
}
fn licenses(out: &Path) -> Result<()> {
    let target = out.join("licenses");
    files::directory(&target)?;
    files::copy_new(
        Path::new("docs/qrcode-license.txt"),
        &target.join("qrcode-generator.txt"),
    )?;
    files::copy_new(
        Path::new("web/node_modules/pdfjs-dist/LICENSE"),
        &target.join("pdfjs-dist.txt"),
    )?;
    for folder in ["standard_fonts", "cmaps", "wasm"] {
        for entry in fs::read_dir(Path::new("web/node_modules/pdfjs-dist").join(folder))? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("LICENSE") {
                fs::copy(
                    entry.path(),
                    target.join(format!("pdfjs-{folder}-{name}.txt")),
                )?;
            }
        }
    }
    let mut list =
        format!("YewuPrint v{VERSION}\r\nPDF.js (Apache-2.0)\r\nqrcode-generator (MIT)\r\n\r\n");
    for package in dependencies()? {
        let id = format!("{}-{}", package.name, package.version);
        let root = package.manifest_path.parent().context("依赖目录无效")?;
        let dest = target.join(&id);
        files::directory(&dest)?;
        let mut count = 0;
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let name = entry.file_name();
            if !license_entry(&name.to_string_lossy())
                && package.license_file.as_deref() != name.to_str()
            {
                continue;
            }
            include_license(&entry.path(), &dest.join(&name))?;
            count += 1;
        }
        ensure!(count > 0, "未找到 {id} 的许可文件");
        let terms = package
            .license
            .or(package.license_file)
            .context("依赖缺少许可标识")?;
        list.push_str(&format!("{id}  {terms}\r\n"));
    }
    files::atomic_write(&target.join("README.txt"), list.as_bytes())
}

fn verify_folder(dir: &Path) -> Result<()> {
    for (_, name) in BINARIES {
        files::windows_x64(&dir.join(name))?;
    }
    for (_, name) in SUPPORT {
        files::regular(&dir.join(name))?;
    }
    files::regular(&dir.join("licenses/README.txt"))?;
    Site::load(&dir.join("web"), Some(VERSION))?;
    Ok(())
}
fn prepare(bin: &Path, web: &Path, dir: &Path) -> Result<()> {
    let site = Site::load(web, Some(VERSION))?;
    files::directory(dir)?;
    for (source, name) in BINARIES {
        let exe = bin.join(source);
        files::windows_x64(&exe)?;
        files::copy_new(&exe, &dir.join(name))?;
    }
    for (source, name) in SUPPORT {
        files::copy_new(Path::new(source), &dir.join(name))?;
    }
    site.bundle(web, &dir.join("web"))?;
    licenses(dir)?;
    verify_folder(dir)?;
    // Run the newly built setup's non-interactive, read-only preflight.
    let setup = dir.join("YewuPrint-Setup.exe");
    let code = Command::new(&setup)
        .arg("verify")
        .creation_flags(0x08000000)
        .status()?;
    ensure!(code.success(), "安装器自检失败，请核对网页和程序版本");
    Ok(())
}

// Use slash-separated UTF-8 paths even on Windows. ZIP entries have a stable
// timestamp so that rebuilding the same bytes produces the same SHA-256.
fn entry_name(relative: &Path) -> Result<String> {
    let name = relative
        .to_str()
        .context("文件名不是 UTF-8")?
        .replace('\\', "/");
    ensure!(
        !name.contains(':')
            && name
                .split('/')
                .all(|s| !s.is_empty() && s != "." && s != ".." && !s.ends_with(['.', ' '])),
        "非法安装包路径 {name}"
    );
    Ok(format!("{ROOT}{name}"))
}
fn archive(folder: &Path, dest: &Path) -> Result<()> {
    let entries = files::list(folder)?;
    ensure!(entries.len() < 4096, "安装包文件过多");
    let mut zip = ZipWriter::new(File::create_new(dest)?);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default())
        .unix_permissions(0o644);
    let mut total = 0;
    for path in entries {
        let name = entry_name(&path)?;
        zip.start_file(name, options)?;
        let mut file = File::open(folder.join(path))?;
        total += io::copy(&mut file, &mut zip)?;
        ensure!(total <= 2 * MAX_DOWNLOAD, "安装包超过更新器解压上限");
    }
    zip.finish()?.sync_all()?;
    ensure!(
        dest.metadata()?.len() <= MAX_DOWNLOAD,
        "安装包超过更新器下载上限"
    );
    Ok(())
}

fn compare(folder: &Path, archive: &Path) -> Result<usize> {
    files::regular(archive)?;
    ensure!(archive.metadata()?.len() <= MAX_DOWNLOAD, "压缩包过大");
    let mut zip = ZipArchive::new(File::open(archive)?)?;
    let mut required = BTreeMap::new();
    let mut names = BTreeSet::new();
    for path in files::list(folder)? {
        let name = entry_name(&path)?;
        ensure!(
            names.insert(name.to_lowercase()),
            "Windows 文件名冲突 {name}"
        );
        required.insert(name, folder.join(path));
    }
    let count = required.len();
    ensure!(zip.len() == count && count < 4096, "安装包文件数量不一致");
    let mut remaining = 2 * MAX_DOWNLOAD;
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        let name = entry.name().to_owned();
        let expected = required
            .remove(&name)
            .with_context(|| format!("压缩包存在意外路径 {name}"))?;
        let size = expected.metadata()?.len();
        ensure!(
            size <= remaining && entry.size() == size,
            "文件大小不匹配 {name}"
        );
        remaining -= size;
        ensure!(
            files::digest(entry.take(size + 1))? == files::file_hash(&expected)?,
            "内容校验失败 {name}"
        );
    }
    ensure!(required.is_empty(), "压缩包缺少文件");
    Ok(count)
}
fn checksums(dir: &Path) -> Result<BTreeMap<String, String>> {
    let path = dir.join(SUMS);
    let mut all = BTreeMap::new();
    if path.try_exists()? {
        files::regular(&path)?;
        for line in fs::read_to_string(path)?
            .lines()
            .filter(|l| !l.trim().is_empty())
        {
            let (hash, name) = line.split_once("  ").context("SHA256SUMS.txt 格式无效")?;
            ensure!(
                hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && !name.is_empty(),
                "校验值格式错误"
            );
            ensure!(
                all.insert(name.to_owned(), hash.to_ascii_lowercase())
                    .is_none(),
                "清单内存在重名包 {name}"
            );
        }
    }
    Ok(all)
}
pub fn verify(out: &Path) -> Result<()> {
    plain(out)?;
    let name = archive_name();
    let zip = out.join(&name);
    let folder = out.join("windows");
    let digest = files::file_hash(&zip)?;
    ensure!(
        checksums(out)?.get(&name) == Some(&digest),
        "安装包与 SHA256SUMS.txt 不一致"
    );
    verify_folder(&folder)?;
    let count = compare(&folder, &zip)?;
    println!("{name} · {count} 个文件校验通过\n{digest}");
    Ok(())
}

fn replace_folder(source: &Path, out: &Path) -> Result<Option<PathBuf>> {
    let dest = out.join("windows");
    let backup = if dest.try_exists()? {
        plain(&dest)?;
        ensure!(
            dest.is_dir() && dest.join("YewuPrint-Setup.exe").is_file(),
            "目标目录已有其他内容，未覆盖"
        );
        let backups = out.join("previous");
        files::directory(&backups)?;
        let path = backups.join(files::token()?);
        fs::rename(&dest, &path)?;
        Some(path)
    } else {
        None
    };
    if let Err(e) = fs::rename(source, &dest) {
        if let Some(p) = &backup {
            fs::rename(p, &dest)?;
        }
        return Err(e.into());
    }
    Ok(backup)
}

pub fn create(bin: &Path, web: &Path, out: &Path, folder_only: bool) -> Result<()> {
    files::directory(out)?;
    let _lock = files::lock(out)?;
    let tmp = files::Stage::new(out)?;
    let stage = tmp.0.join("windows");
    prepare(bin, web, &stage)?;
    if folder_only {
        replace_folder(&stage, out)?;
        println!("已验证本地安装目录 {}", out.join("windows").display());
        return Ok(());
    }
    let name = archive_name();
    let zip = tmp.0.join(&name);
    archive(&stage, &zip)?;
    let count = compare(&stage, &zip)?;
    let hash = files::file_hash(&zip)?;
    let mut sums = checksums(out)?;
    let target = out.join(&name);
    let existing = target.try_exists()?;
    if existing && files::file_hash(&target)? != hash {
        bail!("已存在内容不同的 {name}，请用 --out 指定新的输出目录");
    }
    if let Some(previous) = sums.insert(name.clone(), hash.clone()) {
        ensure!(previous == hash, "旧版校验值不一致，未改动目录");
    }
    let contents = sums
        .into_iter()
        .map(|(file, hash)| format!("{hash}  {file}\r\n"))
        .collect::<String>();
    let backup = replace_folder(&stage, out)?;
    let mut created = false;
    let result = (|| -> Result<()> {
        if !existing {
            fs::rename(&zip, &target)?;
            created = true;
        }
        files::atomic_write(&out.join(SUMS), contents.as_bytes())
    })();
    if let Err(e) = result {
        if created {
            fs::rename(target, zip)?;
        }
        fs::rename(out.join("windows"), stage)?;
        if let Some(old) = backup {
            fs::rename(old, out.join("windows"))?;
        }
        return Err(e);
    }
    println!("{} · {count} 个文件\n{hash}", target.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zip_roundtrip_and_tamper_detection() -> Result<()> {
        let temp = files::Stage::new(&std::env::temp_dir())?;
        let dir = temp.0.join("package");
        files::directory(&dir.join("web/assets"))?;
        fs::write(dir.join("安装.cmd"), "fixture")?;
        fs::write(dir.join("web/assets/test.wasm"), b"\0asm\x01\0\0\0")?;
        let first = temp.0.join("first.zip");
        let next = temp.0.join("next.zip");
        archive(&dir, &first)?;
        archive(&dir, &next)?;
        assert_eq!(files::file_hash(&first)?, files::file_hash(&next)?);
        assert_eq!(compare(&dir, &first)?, 2);
        fs::write(dir.join("安装.cmd"), "changed")?;
        assert!(compare(&dir, &first).is_err());
        Ok(())
    }
    #[test]
    fn archives_use_the_updaters_exact_utf8_prefix() {
        assert_eq!(
            entry_name(Path::new("web/assets/index.js")).unwrap(),
            "页坞打印/web/assets/index.js"
        );
        for name in [
            "../other",
            "a:stream",
            "/absolute",
            "folder/../note",
            "bad.",
        ] {
            assert!(entry_name(Path::new(name)).is_err(), "{name}");
        }
    }
    #[test]
    fn cannot_replace_an_unrelated_directory() -> Result<()> {
        let stage = files::Stage::new(&std::env::temp_dir())?;
        let old = stage.0.join("windows");
        fs::create_dir(&old)?;
        fs::write(old.join("report.txt"), "keep")?;
        assert!(replace_folder(&stage.0.join("candidate"), &stage.0).is_err());
        assert!(old.join("report.txt").is_file());
        Ok(())
    }
    #[test]
    fn checksum_manifest_rejects_duplicates_and_truncated_digests() -> Result<()> {
        let stage = files::Stage::new(&std::env::temp_dir())?;
        let path = stage.0.join(SUMS);
        let record = format!("{}  package.zip\n", "a".repeat(64));
        fs::write(&path, record.repeat(2))?;
        assert!(checksums(&stage.0).is_err());
        fs::write(&path, "abc  file.zip\n")?;
        assert!(checksums(&stage.0).is_err());
        Ok(())
    }
}
