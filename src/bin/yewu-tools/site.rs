//! Vite deployment keeps the active and the immediately preceding generation.
//! Cleanup considers only versioned files that belonged to an older manifest.
use super::{files, host::plain};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeSet, VecDeque},
    fs,
    io::Read,
    path::Path,
};

const PREVIOUS: &str = "previous-assets.txt";
const MAX_ASSET: u64 = 32 * 1024 * 1024;
type Names = BTreeSet<String>;

fn recognized(name: &str) -> bool {
    let Some((base, ext)) = name.rsplit_once('.') else {
        return false;
    };
    if !matches!(ext, "js" | "mjs" | "css" | "svg" | "png" | "webp" | "wasm") {
        return false;
    }
    [
        "index-",
        "documents-",
        "geometry-",
        "photo-worker-",
        "print_core-",
        "pdf.worker.min-",
        "yewu-print-",
        "paperbridge-",
        "labels-",
        "es-",
        "read-excel-file-",
    ]
    .into_iter()
    .any(|prefix| {
        base.strip_prefix(prefix).is_some_and(|hash| {
            hash.len() == 8
                && hash
                    .bytes()
                    .all(|v| v.is_ascii_alphanumeric() || v == b'_' || v == b'-')
        })
    })
}
fn valid_name(name: &str) -> bool {
    !name.starts_with('.')
        && !name.ends_with('.')
        && name.len() <= 240
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && name.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(ext, "js" | "css" | "mjs" | "svg" | "png" | "webp" | "wasm")
        })
}

fn read_text(file: &Path) -> Result<String> {
    files::regular(file)?;
    ensure!(
        file.metadata()?.len() <= MAX_ASSET,
        "网页文件过大 {}",
        file.display()
    );
    Ok(fs::read_to_string(file)?)
}

pub struct Site {
    pub index: String,
    pub assets: Names,
}
impl Site {
    pub fn load(root: &Path, version: Option<&str>) -> Result<Self> {
        plain(root)?;
        let index = read_text(&root.join("index.html"))?;
        if let Some(current) = version {
            ensure!(
                index.contains(&format!("yewu-{current}\"")),
                "网页版本应为 {current}"
            );
        }
        let dir = root.join("assets");
        plain(&dir)?;
        let mut pool = Names::new();
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !valid_name(&name) {
                continue;
            }
            files::regular(&entry.path())?;
            pool.insert(name);
        }
        let mut assets = Names::new();
        let mut sources = VecDeque::from([index.clone()]);
        // Traverse dynamic imports and module workers too. External assets
        // present in the directory but unreachable from index are not copied.
        while let Some(body) = sources.pop_front() {
            for token in body.split(|c: char| !c.is_ascii_alphanumeric() && !"._-".contains(c)) {
                if recognized(token) {
                    ensure!(pool.contains(token), "缺少网页资源 {token}");
                }
            }
            for file in &pool {
                if assets.contains(file) || !body.contains(file) {
                    continue;
                }
                let path = dir.join(file);
                ensure!(path.metadata()?.len() <= MAX_ASSET, "网页资源过大 {file}");
                if file.ends_with(".js") || file.ends_with(".mjs") || file.ends_with(".css") {
                    sources.push_back(read_text(&path)?);
                }
                if file.ends_with(".wasm") {
                    let mut header = [0; 8];
                    fs::File::open(&path)?.read_exact(&mut header)?;
                    ensure!(header == *b"\0asm\x01\0\0\0", "WASM 文件头无效 {file}");
                }
                assets.insert(file.clone());
            }
        }
        for suffix in [".js", ".css"] {
            ensure!(
                assets
                    .iter()
                    .any(|n| n.starts_with("index-") && n.ends_with(suffix)),
                "缺少网页入口 index-*{suffix}"
            );
        }
        if version.is_some() {
            for prefix in [
                "print_core-",
                "documents-",
                "pdf.worker.min-",
                "photo-worker-",
                "geometry-",
            ] {
                ensure!(
                    assets.iter().any(|name| name.starts_with(prefix)),
                    "网页缺少 {prefix} 资源"
                );
            }
        }
        Ok(Self { index, assets })
    }
    pub fn bundle(&self, source: &Path, destination: &Path) -> Result<()> {
        files::directory(destination)?;
        let target = destination.join("assets");
        files::directory(&target)?;
        for name in &self.assets {
            files::copy_new(&source.join("assets").join(name), &target.join(name))?;
        }
        files::atomic_write(&destination.join("index.html"), self.index.as_bytes())
    }
}

fn previous_generation(target: &Path) -> Result<Names> {
    let path = target.join(PREVIOUS);
    if !path.try_exists()? {
        return Ok(Names::new());
    }
    let names = read_text(&path)?
        .lines()
        .filter(|s| recognized(s))
        .map(str::to_owned)
        .collect();
    Ok(names)
}

struct Deployment {
    current: Names,
    previous: Names,
    copy: Names,
    retire: Names,
}
impl Deployment {
    fn inspect(source: &Path, target: &Path, site: &Site) -> Result<Self> {
        if target.try_exists()? {
            plain(target)?;
            ensure!(target.is_dir(), "发布位置不是目录");
        }
        let dir = target.join("assets");
        if dir.try_exists()? {
            plain(&dir)?;
            ensure!(dir.is_dir(), "资源目录异常");
        }
        let current = if target.join("index.html").try_exists()? {
            Site::load(target, None)?.assets
        } else {
            Names::new()
        };
        let previous = previous_generation(target)?;
        let mut copy = Names::new();
        for name in &site.assets {
            let dest = dir.join(name);
            if !dest.try_exists()? {
                copy.insert(name.clone());
                continue;
            }
            let old = files::file_hash(&dest)?;
            let new = files::file_hash(&source.join("assets").join(name))?;
            ensure!(old == new, "同名网页资源内容不一致 {name}，请重新构建网页");
        }
        let retire = previous
            .iter()
            .filter(|n| !current.contains(*n) && !site.assets.contains(*n))
            .cloned()
            .collect();
        Ok(Self {
            current,
            previous,
            copy,
            retire,
        })
    }
    fn apply(self, source: &Path, target: &Path, site: Site) -> Result<()> {
        let dir = target.join("assets");
        files::directory(&dir)?;
        let staging = files::Stage::new(target)?;
        for name in &self.copy {
            let src = source.join("assets").join(name);
            let tmp = staging.0.join(name);
            files::copy_new(&src, &tmp)?;
            ensure!(
                files::file_hash(&tmp)? == files::file_hash(&src)?,
                "拷贝过程中资源已更改 {name}"
            );
            let dest = dir.join(name);
            ensure!(!dest.try_exists()?, "发布时出现同名文件 {name}");
            fs::rename(tmp, dest)?;
        }
        // The entry point is the sole switch between generations. A failed
        // resource copy above cannot replace the working entry point.
        files::atomic_write(&target.join("index.html"), site.index.as_bytes())?;
        if self.current == site.assets {
            return Ok(());
        }
        let keep = self
            .current
            .iter()
            .filter(|n| recognized(n))
            .cloned()
            .collect::<Vec<_>>()
            .join("\r\n");
        files::atomic_write(&target.join(PREVIOUS), keep.as_bytes())?;
        for name in self.retire {
            let path = dir.join(&name);
            if !self.previous.contains(&name) || !recognized(&name) || !path.try_exists()? {
                continue;
            }
            files::regular(&path)?;
            if let Err(e) = fs::remove_file(&path) {
                eprintln!("保留旧资源 {name}，{e}");
            }
        }
        Ok(())
    }
}

pub fn publish(source: &Path, target: &Path, check: bool) -> Result<()> {
    let site = Site::load(source, Some(env!("CARGO_PKG_VERSION")))?;
    if target.try_exists()? {
        ensure!(
            fs::canonicalize(source)? != fs::canonicalize(target)?,
            "不能向构建源目录发布"
        );
    }
    let _guard = if check {
        None
    } else {
        files::directory(target)?;
        Some(files::lock(target)?)
    };
    let plan = Deployment::inspect(source, target, &site)?;
    println!(
        "资源 {} 项，需复制 {} 项，保留上一版，过期 {} 项。",
        site.assets.len(),
        plan.copy.len(),
        plan.retire.len()
    );
    if !check {
        plan.apply(source, target, site)
            .context("网页发布未完全完成")?;
        println!("网页已发布到 {}", target.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use files::Stage;
    fn fixture(root: &Path, id: &str) -> Result<()> {
        let dir = root.join("assets");
        files::directory(&dir)?;
        fs::write(
            root.join("index.html"),
            format!(
                r#"<meta content="yewu-{}"><link href="./assets/index-{id}.css"><script src="./assets/index-{id}.js"></script>"#,
                env!("CARGO_PKG_VERSION")
            ),
        )?;
        for (base, body) in [
            (
                format!("index-{id}.js"),
                format!("print_core-{id}.wasm documents-{id}.js photo-worker-{id}.js"),
            ),
            (
                format!("documents-{id}.js"),
                format!("pdf.worker.min-{id}.mjs"),
            ),
            (format!("photo-worker-{id}.js"), format!("geometry-{id}.js")),
            (format!("geometry-{id}.js"), format!("print_core-{id}.wasm")),
            (format!("pdf.worker.min-{id}.mjs"), "pdf".into()),
            (format!("index-{id}.css"), "body{}".into()),
        ] {
            fs::write(dir.join(base), body)?;
        }
        fs::write(
            dir.join(format!("print_core-{id}.wasm")),
            b"\0asm\x01\0\0\0",
        )?;
        Ok(())
    }
    #[test]
    fn retention_across_repeated_publishes() -> Result<()> {
        let temp = Stage::new(&std::env::temp_dir())?;
        let src = temp.0.join("dist");
        let target = temp.0.join("out");
        let assets = target.join("assets");
        fixture(&src, "abc-1234")?;
        fs::write(src.join("assets/unused.js"), "private")?;
        publish(&src, &target, true)?;
        assert!(!target.exists());
        publish(&src, &target, false)?;
        assert!(!assets.join("unused.js").exists());
        fs::write(assets.join("index-unowned1.js"), "not ours")?;
        fixture(&src, "def_5678")?;
        publish(&src, &target, false)?;
        publish(&src, &target, false)?;
        assert!(assets.join("geometry-abc-1234.js").exists());
        fixture(&src, "xyz01111")?;
        publish(&src, &target, false)?;
        assert!(!assets.join("geometry-abc-1234.js").exists());
        assert!(assets.join("index-unowned1.js").exists());
        assert!(assets.join("print_core-def_5678.wasm").exists());
        Ok(())
    }
    #[test]
    fn collision_or_missing_worker_never_replaces_index() -> Result<()> {
        let temp = Stage::new(&std::env::temp_dir())?;
        let src = temp.0.join("dist");
        let target = temp.0.join("out");
        fixture(&src, "aaaaaaaa")?;
        publish(&src, &target, false)?;
        let old = fs::read(target.join("index.html"))?;
        fixture(&src, "bbbbbbbb")?;
        fs::write(target.join("assets/geometry-bbbbbbbb.js"), "conflict")?;
        assert!(publish(&src, &target, false).is_err());
        fixture(&src, "cccccccc")?;
        fs::remove_file(src.join("assets/pdf.worker.min-cccccccc.mjs"))?;
        assert!(publish(&src, &target, false).is_err());
        assert_eq!(fs::read(target.join("index.html"))?, old);
        Ok(())
    }
    #[test]
    fn only_hashed_asset_names_are_eligible_for_retirement() {
        for name in [
            "../index-abcdefgh.js",
            "index-abcdefg.js",
            "index-abcdefgh.exe",
            "unrelated-12345678.wasm",
            "index-abcdefgh.js:stream",
        ] {
            assert!(!recognized(name), "{name}");
        }
        assert!(recognized("pdf.worker.min-9b_4-Yz7.mjs"));
    }
}
