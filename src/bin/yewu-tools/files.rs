use super::host::plain;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;

pub fn directory(path: &Path) -> Result<()> {
    if !path.try_exists()? {
        fs::create_dir_all(path)?;
    }
    plain(path)?;
    ensure!(path.is_dir(), "不是目录 {}", path.display());
    Ok(())
}

pub fn regular(path: &Path) -> Result<()> {
    plain(path)?;
    ensure!(path.is_file(), "缺少普通文件 {}", path.display());
    Ok(())
}

// Request exclusive access using the kernel, so a crashed process cannot
// permanently block publishing. Never reuse or delete an unrelated lock file.
pub fn lock(dir: &Path) -> Result<File> {
    let file = dir.join(".yewu.lock");
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(file)
        .context("目录正在更新或不可写")
}
pub fn file_hash(path: &Path) -> Result<String> {
    regular(path)?;
    digest(File::open(path)?)
}
pub fn digest(mut input: impl Read) -> Result<String> {
    let mut hasher = Sha256::new();
    io::copy(&mut input, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn copy_new(source: &Path, destination: &Path) -> Result<()> {
    regular(source)?;
    let mut input = File::open(source)?;
    let mut output =
        File::create_new(destination).with_context(|| destination.display().to_string())?;
    io::copy(&mut input, &mut output)?;
    output.sync_all()?;
    Ok(())
}
pub fn token() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("无法创建临时文件名"))?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}
pub fn atomic_write(path: &Path, contents: &[u8]) -> Result<()> {
    let parent = path.parent().context("目标文件缺少目录")?;
    plain(parent)?;
    if path.try_exists()? {
        regular(path)?;
    }
    let tmp = parent.join(format!(".yewu-{}.tmp", token()?));
    let mut file = File::create_new(&tmp)?;
    let update = (|| -> Result<()> {
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if update.is_err() {
        let _ = fs::remove_file(tmp);
    }
    update
}

pub fn windows_x64(path: &Path) -> Result<()> {
    use std::io::{Seek, SeekFrom};
    regular(path)?;
    let mut file = File::open(path)?;
    let mut dos = [0; 64];
    file.read_exact(&mut dos)?;
    ensure!(
        dos.starts_with(b"MZ"),
        "不是 Windows 程序 {}",
        path.display()
    );
    let offset = u32::from_le_bytes(dos[60..64].try_into().unwrap());
    file.seek(SeekFrom::Start(offset.into()))?;
    let mut header = [0; 26];
    file.read_exact(&mut header)?;
    ensure!(
        header.starts_with(b"PE\0\0\x64\x86") && header[24..] == [0x0b, 2],
        "不是 Windows x64 程序 {}",
        path.display()
    );
    Ok(())
}

// Reject junctions and other non-regular entries even inside license trees.
pub fn list(root: &Path) -> Result<Vec<PathBuf>> {
    plain(root)?;
    let mut queue = vec![PathBuf::new()];
    let mut files = Vec::new();
    while let Some(parent) = queue.pop() {
        for entry in fs::read_dir(root.join(&parent))? {
            let entry = entry?;
            let relative = parent.join(entry.file_name());
            plain(&entry.path())?;
            if entry.file_type()?.is_dir() {
                queue.push(relative);
            } else {
                ensure!(entry.file_type()?.is_file(), "目录包含非常规文件");
                files.push(relative);
            }
        }
    }
    files.sort();
    Ok(files)
}
pub struct Stage(pub PathBuf);
impl Stage {
    pub fn new(parent: &Path) -> Result<Self> {
        let path = parent.join(format!("yewu-stage-{}", token()?));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        if list(&self.0).is_ok() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lock_is_exclusive_and_release_is_automatic() -> Result<()> {
        let stage = Stage::new(&std::env::temp_dir())?;
        let guard = lock(&stage.0)?;
        assert!(lock(&stage.0).is_err());
        drop(guard);
        let _next = lock(&stage.0)?;
        Ok(())
    }
    #[test]
    fn atomic_replacement_preserves_other_files() -> Result<()> {
        let stage = Stage::new(&std::env::temp_dir())?;
        let index = stage.0.join("index.html");
        let note = stage.0.join("notes");
        fs::write(&note, b"keep")?;
        atomic_write(&index, b"old")?;
        atomic_write(&index, b"new")?;
        assert_eq!(fs::read(&index)?, b"new");
        assert_eq!(fs::read(&note)?, b"keep");
        assert_eq!(list(&stage.0)?.len(), 2);
        Ok(())
    }
}
