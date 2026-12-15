use crate::{
    enrollment_client::{Completion, Outcome, Target, Ticket},
    printing, store,
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

const REQUEST_TIMEOUT: u64 = 75;
const INSTALL_TIMEOUT: u64 = 150;

pub struct Enrollment {
    directory: PathBuf,
    port: u16,
    requests: Mutex<HashMap<String, Attempt>>,
}

struct Attempt {
    owner: String,
    deadline: u64,
    original: HashSet<String>,
    state: Status,
}

#[derive(Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Status {
    Waiting,
    Installing,
    Verifying,
    Added { queue: String },
    Incomplete,
    Canceled,
    Failed { message: String },
    Expired,
}

impl Enrollment {
    pub fn open(root: &Path, port: u16) -> Option<Self> {
        let directory = root.join("printer-add");
        if !directory.is_dir() || !root.join("PrintHubAdd.exe").is_file() {
            return None;
        }
        if let Ok(entries) = fs::read_dir(&directory) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if entry.file_type().is_ok_and(|kind| kind.is_file())
                    && name
                        .to_str()
                        .is_some_and(|s| valid_id(s.strip_prefix("claimed-").unwrap_or(s)))
                {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        Some(Self {
            directory,
            port,
            requests: Mutex::new(HashMap::new()),
        })
    }

    pub fn begin(&self, owner: String, target: Target) -> io::Result<String> {
        let original = printing::list()?
            .into_iter()
            .map(|queue| queue.name)
            .collect();
        let mut requests = self.requests.lock().unwrap();
        let now = store::now();
        requests.retain(|id, attempt| {
            if attempt.deadline >= now {
                return true;
            }
            let _ = fs::remove_file(self.directory.join(id));
            false
        });
        if requests.len() >= 24
            || requests.values().any(|attempt| {
                matches!(
                    attempt.state,
                    Status::Waiting | Status::Installing | Status::Verifying
                )
            })
        {
            return Err(io::Error::other("已有添加请求，请等待完成后重试。"));
        }
        let id = store::token()?;
        let expires = now + REQUEST_TIMEOUT;
        let record = Ticket {
            port: self.port,
            expires,
            target,
        };
        fs::write(
            self.directory.join(&id),
            serde_json::to_vec(&record).map_err(io::Error::other)?,
        )?;
        requests.insert(
            id.clone(),
            Attempt {
                owner,
                deadline: expires,
                original,
                state: Status::Waiting,
            },
        );
        Ok(id)
    }

    pub fn status(&self, id: &str, owner: &str) -> Option<Status> {
        let requests = self.requests.lock().unwrap();
        let attempt = requests.get(id).filter(|attempt| attempt.owner == owner)?;
        Some(if attempt.deadline < store::now() {
            Status::Expired
        } else {
            attempt.state.clone()
        })
    }

    pub fn claim(&self, id: &str) -> bool {
        let mut requests = self.requests.lock().unwrap();
        let Some(attempt) = requests.get_mut(id) else {
            return false;
        };
        if !matches!(attempt.state, Status::Waiting) || attempt.deadline < store::now() {
            return false;
        }
        // Keep the service-issued target available for a single UAC retry.
        if fs::rename(
            self.directory.join(id),
            self.directory.join(format!("claimed-{id}")),
        )
        .is_err()
        {
            return false;
        }
        attempt.deadline = store::now() + INSTALL_TIMEOUT;
        attempt.state = Status::Installing;
        true
    }

    pub fn complete(&self, id: &str, completion: Completion) -> Option<HashSet<String>> {
        let mut requests = self.requests.lock().unwrap();
        let attempt = requests.get_mut(id)?;
        if !matches!(attempt.state, Status::Installing) || attempt.deadline < store::now() {
            return None;
        }
        let _ = fs::remove_file(self.directory.join(format!("claimed-{id}")));
        attempt.deadline = store::now() + 120;
        attempt.state = match completion.outcome {
            Outcome::Added => Status::Verifying,
            Outcome::Canceled => Status::Canceled,
            Outcome::Failed => Status::Failed {
                message: completion
                    .message
                    .chars()
                    .filter(|char| !char.is_control())
                    .take(240)
                    .collect(),
            },
        };
        Some(attempt.original.clone())
    }

    pub fn verify(&self, id: &str, queue: Option<String>) {
        if let Some(attempt) = self.requests.lock().unwrap().get_mut(id)
            && matches!(attempt.state, Status::Verifying)
        {
            attempt.state = queue.map_or(Status::Incomplete, |queue| Status::Added { queue });
        }
    }
}

fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_consumer_can_claim_and_return_an_add_result() {
        let path =
            std::env::temp_dir().join(format!("print-hub-enroll-{}", store::token().unwrap()));
        fs::create_dir(&path).unwrap();
        let enrollment = Enrollment {
            directory: path.clone(),
            port: 8631,
            requests: Mutex::new(HashMap::new()),
        };
        let token = enrollment
            .begin(
                "tester".into(),
                Target::Ipp {
                    url: "ipp://192.0.2.5/ipp/print".into(),
                },
            )
            .unwrap();
        assert!(matches!(
            enrollment.status(&token, "tester"),
            Some(Status::Waiting)
        ));
        assert!(enrollment.status(&token, "other").is_none());
        assert!(enrollment.claim(&token));
        assert!(!enrollment.claim(&token));
        assert!(!path.join(&token).exists());
        assert!(path.join(format!("claimed-{token}")).is_file());
        enrollment
            .complete(
                &token,
                Completion {
                    outcome: Outcome::Added,
                    message: String::new(),
                },
            )
            .unwrap();
        assert!(matches!(
            enrollment.status(&token, "tester"),
            Some(Status::Verifying)
        ));
        enrollment.verify(&token, Some("Test printer".into()));
        assert!(
            matches!(enrollment.status(&token, "tester"), Some(Status::Added { queue }) if queue == "Test printer")
        );
        fs::remove_dir(path).unwrap();
    }
}
