use crate::{document::MAX_FILE, printing::Options};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{self, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

const MAX_QUEUED: usize = 20;
const HISTORY: usize = 100;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Receiving,
    Queued,
    Held,
    Delivering,
    HandedOff,
    Canceled,
    Failed,
    Uncertain,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub owner: String,
    pub request_id: String,
    pub filename: String,
    pub printer: String,
    pub options: Options,
    pub copies: u16,
    pub status: Status,
    pub windows_id: Option<u32>,
    pub created: u64,
    pub error: Option<String>,
}

impl Job {
    pub fn title(&self) -> String {
        format!("Print Hub {} - {}", &self.id[..8], self.filename)
    }
    pub fn ipp_id(&self) -> u32 {
        u32::from_str_radix(&self.id[..8], 16).unwrap_or(0) % 0x7fff_ffff + 1
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Settings {
    pub shared: Vec<String>,
    pub default: Option<String>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Data {
    settings: Settings,
    jobs: Vec<Job>,
}

pub struct Store {
    root: PathBuf,
    data: Mutex<Data>,
}

impl Store {
    pub fn open(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(root.join("jobs"))?;
        let data: Data = match fs::read(root.join("desk.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Data::default(),
            Err(error) => return Err(error),
        };
        if data
            .jobs
            .iter()
            .any(|job| job.id.len() != 32 || !job.id.bytes().all(|byte| byte.is_ascii_hexdigit()))
        {
            return Err(io::Error::other("作业记录包含无效标识。"));
        }
        let store = Self {
            root,
            data: Mutex::new(data),
        };
        store.transaction(|data| {
            let mut changed = false;
            for job in &mut data.jobs {
                if job.status == Status::Delivering {
                    job.status = Status::Uncertain;
                    job.error =
                        Some("上次服务退出时作业正在交付。请核对 Windows 队列及纸面。".into());
                    changed = true;
                }
            }
            Ok(((), changed))
        })?;
        Ok(store)
    }

    pub fn document(&self, id: &str) -> PathBuf {
        self.root.join("jobs").join(id)
    }

    pub fn settings(&self) -> Settings {
        self.data.lock().unwrap().settings.clone()
    }
    pub fn jobs(&self, owner: &str, all: bool) -> Vec<Job> {
        self.data
            .lock()
            .unwrap()
            .jobs
            .iter()
            .rev()
            .filter(|job| all || job.owner == owner)
            .cloned()
            .collect()
    }

    pub fn set_settings(&self, settings: Settings) -> io::Result<Settings> {
        self.transaction(|data| {
            data.settings = settings.clone();
            Ok((settings, true))
        })
    }

    pub fn set_default(&self, default: Option<String>) -> io::Result<Settings> {
        self.transaction(|data| {
            let changed = data.settings.default != default;
            data.settings.default = default;
            Ok((data.settings.clone(), changed))
        })
    }

    pub fn set_shared(&self, printer: &str, enabled: bool) -> io::Result<Settings> {
        self.transaction(|data| {
            let shared = &mut data.settings.shared;
            let was_shared = shared.iter().any(|name| name == printer);
            let changed = was_shared != enabled;
            if changed {
                if enabled {
                    shared.push(printer.to_owned());
                    shared.sort();
                } else {
                    shared.retain(|name| name != printer);
                }
            }
            Ok((data.settings.clone(), changed))
        })
    }

    pub fn add(&self, job: Job, bytes: &[u8]) -> io::Result<Job> {
        if (bytes.is_empty() && job.status != Status::Receiving) || bytes.len() > MAX_FILE {
            return Err(io::Error::other("上传文件为空或超过 48 MB。"));
        }
        let mut file_to_remove = None;
        let mut new_file = false;
        let path = self.document(&job.id);
        let result = self.transaction(|data| {
            if let Some(previous) = data
                .jobs
                .iter()
                .find(|old| old.owner == job.owner && old.request_id == job.request_id)
            {
                return Ok((previous.clone(), false));
            }
            let in_progress = |entry: &Job| {
                matches!(
                    entry.status,
                    Status::Receiving | Status::Queued | Status::Held | Status::Delivering
                )
            };
            if data.jobs.iter().filter(|job| in_progress(job)).count() >= MAX_QUEUED {
                return Err(io::Error::other("等待中的任务已满，请稍后重试。"));
            }
            if data.jobs.len() >= HISTORY {
                if let Some(index) = data.jobs.iter().position(|entry| !in_progress(entry)) {
                    file_to_remove = Some(self.document(&data.jobs.remove(index).id));
                } else {
                    return Err(io::Error::other("打印历史已满。"));
                }
            }
            let mut file = File::create_new(&path)?;
            new_file = true;
            file.write_all(bytes)?;
            file.sync_all()?;
            data.jobs.push(job.clone());
            Ok((job, true))
        });
        if result.is_ok() {
            if let Some(old) = file_to_remove {
                let _ = fs::remove_file(old);
            }
        } else if new_file {
            let _ = fs::remove_file(path);
        }
        result
    }

    pub fn claim(&self) -> io::Result<Option<Job>> {
        self.transaction(|data| {
            let mut changed = false;
            for job in &mut data.jobs {
                if job.status == Status::Receiving && now().saturating_sub(job.created) > 900 {
                    job.status = Status::Canceled;
                    job.error = Some("IPP 客户端未完成文件传输。".into());
                    changed = true;
                }
            }
            let Some(job) = data
                .jobs
                .iter_mut()
                .find(|job| job.status == Status::Queued)
            else {
                return Ok((None, changed));
            };
            job.status = Status::Delivering;
            Ok((Some(job.clone()), true))
        })
    }

    pub fn receive(&self, id: &str, bytes: &[u8], last: bool) -> io::Result<Job> {
        self.change(id, |job| {
            if job.status != Status::Receiving {
                return Err(io::Error::other("该 IPP 任务已接收文件。"));
            }
            let path = self.document(id);
            let existing = fs::metadata(&path)?.len();
            if !bytes.is_empty() {
                if existing > 0 {
                    return Err(io::Error::other("一个 IPP 任务只能包含一个文档。"));
                }
                atomic_write(&path, bytes)?;
            } else if existing == 0 {
                return Err(io::Error::other("IPP 文档为空。"));
            }
            if last {
                job.status = Status::Queued;
            }
            Ok(())
        })
    }

    pub fn change(
        &self,
        id: &str,
        change: impl FnOnce(&mut Job) -> io::Result<()>,
    ) -> io::Result<Job> {
        self.transaction(|data| {
            let job = data
                .jobs
                .iter_mut()
                .find(|job| job.id == id)
                .ok_or_else(|| io::Error::other("找不到打印任务。"))?;
            change(job)?;
            Ok((job.clone(), true))
        })
    }

    fn transaction<T>(
        &self,
        update: impl FnOnce(&mut Data) -> io::Result<(T, bool)>,
    ) -> io::Result<T> {
        let mut data = self.data.lock().unwrap();
        let mut next = data.clone();
        let (result, changed) = update(&mut next)?;
        if changed {
            atomic_write(
                &self.root.join("desk.json"),
                &serde_json::to_vec(&next).map_err(io::Error::other)?,
            )?;
            *data = next;
        }
        Ok(result)
    }
}

pub fn token() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = path.with_extension("tmp");
    let mut file = File::create(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    let wide = |entry: &OsStr| entry.encode_wide().chain([0]).collect::<Vec<u16>>();
    let temp = wide(temp.as_os_str());
    let target = wide(path.as_os_str());
    if unsafe {
        MoveFileExW(
            temp.as_ptr(),
            target.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_retried_submission_is_returned_without_creating_a_second_job() {
        let root = std::env::temp_dir().join(format!("print-hub-test-{}", token().unwrap()));
        let store = Store::open(root.clone()).unwrap();
        let make_job = || Job {
            id: token().unwrap(),
            owner: "test".into(),
            request_id: "first".into(),
            filename: "test.pdf".into(),
            printer: "Test".into(),
            options: Options::default(),
            copies: 1,
            status: Status::Queued,
            windows_id: None,
            created: now(),
            error: None,
        };
        let first = store.add(make_job(), b"%PDF-").unwrap();
        let retry = store.add(make_job(), b"%PDF-").unwrap();
        assert_eq!(retry.id, first.id);
        assert_eq!(store.claim().unwrap().unwrap().status, Status::Delivering);
        let restarted = Store::open(root.clone()).unwrap();
        assert_eq!(restarted.jobs("test", false)[0].status, Status::Uncertain);
        fs::remove_file(root.join("desk.json")).unwrap();
        fs::remove_file(root.join("jobs").join(first.id)).unwrap();
        fs::remove_dir(root.join("jobs")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
