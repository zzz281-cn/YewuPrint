//! Decode the Q5 service journal locally. "Accepted" describes a Windows
//! spooler event; only an explicit operator verdict describes a printed label.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Sample,
    Calibration,
    Check,
}
impl Operation {
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Sample => "Q5",
            Self::Calibration => "Q5-CAL",
            Self::Check => "Q5-CAL-CHECK",
        }
    }
    pub fn job(self) -> &'static str {
        match self {
            Self::Sample => "RAW job",
            Self::Calibration => "gap calibration job",
            Self::Check => "calibration test job",
        }
    }
    pub fn review(self) -> &'static str {
        match self {
            Self::Sample => "operator reviewed paper outcome",
            Self::Calibration => "operator reviewed gap calibration outcome",
            Self::Check => "operator reviewed calibration test outcome",
        }
    }
    pub fn reference(s: &str) -> Option<Self> {
        let (prefix, id) = s.rsplit_once('-')?;
        if !digits(id) {
            return None;
        }
        [Self::Sample, Self::Calibration, Self::Check]
            .into_iter()
            .find(|op| op.prefix() == prefix)
    }
}

#[derive(Debug, Clone, Serialize)]
struct Binding {
    port: String,
    present: bool,
    blocked: bool,
    jobs: u32,
}
impl Binding {
    fn read(text: &str) -> Option<Self> {
        let lower = text.to_ascii_lowercase();
        let mut fields = lower.strip_prefix("hprt q5: ")?.split_ascii_whitespace();
        let port = fields.next()?.strip_prefix("port=")?;
        if !digits(port.strip_prefix("usb")?) {
            return None;
        }
        let present = fields.next()?.strip_prefix("usb_present=")?.parse().ok()?;
        let blocked = fields
            .next()?
            .strip_prefix("queue_blocked=")?
            .parse()
            .ok()?;
        let status = fields.next()?.strip_prefix("status=0x")?;
        u32::from_str_radix(status, 16).ok()?;
        let jobs = fields.next()?.strip_prefix("jobs=")?.parse().ok()?;
        if fields.next().is_some() {
            return None;
        }
        Some(Self {
            port: port.to_ascii_uppercase(),
            present,
            blocked,
            jobs,
        })
    }
    fn description(&self) -> &'static str {
        if !self.present {
            "已断开"
        } else if self.blocked {
            "已连接，队列不可用"
        } else {
            "已连接"
        }
    }
    fn usable(&self) -> bool {
        self.present && !self.blocked
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Sample {
    reference: String,
    id: String,
    time: u64,
}
#[derive(Debug, Serialize)]
struct Calibration {
    reference: String,
    id: String,
    reviewed: bool,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Disconnect {
    before_port: String,
    time: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    first: Option<Sample>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Reconnect {
    #[serde(flatten)]
    disconnect: Disconnect,
    after_port: String,
    reconnected_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    after: Option<Sample>,
}
#[derive(Debug, Serialize)]
struct Observation {
    time: u64,
    label: String,
    message: String,
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
#[derive(Debug)]
enum Event<'a> {
    Start,
    Stop,
    ServiceError,
    Available,
    Binding(Binding),
    LostQueue,
    Failed,
    Previous,
    Preparing(Operation, &'a str),
    Accepted(Operation, &'a str, &'a str),
    Reviewed(Operation, &'a str),
}
impl<'a> Event<'a> {
    fn read(message: &'a str) -> Option<Self> {
        if message.starts_with("service started;") {
            return Some(Self::Start);
        }
        if message == "service stopped" {
            return Some(Self::Stop);
        }
        if message.starts_with("service error:") {
            return Some(Self::ServiceError);
        }
        if message.starts_with("gap calibration available;") {
            return Some(Self::Available);
        }
        if message.starts_with("queue check failed:") {
            return Some(Self::LostQueue);
        }
        if message.starts_with("request failed:") {
            return Some(Self::Failed);
        }
        if message == "previous probe still pending physical review" {
            return Some(Self::Previous);
        }
        if let Some(binding) = Binding::read(message) {
            return Some(Self::Binding(binding));
        }
        let (reference, detail) = message.split_once(": ")?;
        let op = Operation::reference(reference)?;
        if detail == "preparing RAW submission" {
            return Some(Self::Preparing(op, reference));
        }
        if detail == op.review() {
            return Some(Self::Reviewed(op, reference));
        }
        let job = detail
            .strip_prefix("Windows accepted ")?
            .strip_prefix(op.job())?
            .strip_prefix(' ')?
            .split_once(';')?
            .0;
        digits(job).then_some(Self::Accepted(op, reference, job))
    }
}

#[derive(Default)]
struct Journal {
    service: Option<bool>,
    binding: Option<Binding>,
    disconnected: Option<Disconnect>,
    recovery: Option<Reconnect>,
    first: Option<Sample>,
    latest: Option<Sample>,
    accepted: HashSet<(String, String)>,
    pending: Option<String>,
    available: bool,
    calibration: Option<Calibration>,
    recent: VecDeque<Observation>,
}
impl Journal {
    fn queue(&mut self, next: Binding, time: u64) -> String {
        if !next.present
            && let Some(current) = self.binding.as_ref().filter(|b| b.present)
        {
            self.disconnected = Some(Disconnect {
                before_port: current.port.clone(),
                time,
                first: self.latest.clone(),
            });
        } else if next.present
            && let Some(disconnect) = self.disconnected.take()
            && time >= disconnect.time
        {
            self.recovery = Some(Reconnect {
                disconnect,
                after_port: next.port.clone(),
                reconnected_at: time,
                after: None,
            });
        }
        let label = format!("{} {}", next.port, next.description());
        self.binding = Some(next);
        label
    }
    fn accept(&mut self, op: Operation, reference: &str, id: &str, time: u64) -> Option<String> {
        match op {
            Operation::Sample => {
                if !self.accepted.insert((reference.into(), id.into())) {
                    return None;
                }
                let sample = Sample {
                    reference: reference.into(),
                    id: id.into(),
                    time,
                };
                self.first.get_or_insert_with(|| sample.clone());
                self.latest = Some(sample.clone());
                if let Some(r) = &mut self.recovery
                    && r.disconnect.first.is_some()
                    && r.after.is_none()
                    && self.binding.as_ref().is_some_and(Binding::usable)
                    && self.disconnected.is_none()
                    && time >= r.reconnected_at
                {
                    r.after = Some(sample)
                }
            }
            Operation::Calibration => {
                self.calibration = Some(Calibration {
                    reference: reference.into(),
                    id: id.into(),
                    reviewed: false,
                });
            }
            Operation::Check => {}
        }
        self.pending = Some(reference.into());
        let action = match op {
            Operation::Sample => "RAW 作业",
            Operation::Calibration => "间隙校准作业",
            Operation::Check => "校准后试打作业",
        };
        Some(format!("Windows 接收 {action} #{id}"))
    }
    fn observe(&mut self, event: Event<'_>, time: u64) -> Option<String> {
        let label = match event {
            Event::Start => {
                self.service = Some(true);
                self.binding = None;
                self.disconnected = None;
                self.recovery = None;
                self.first = None;
                self.latest = None;
                self.available = false;
                self.calibration = None;
                "验证服务启动"
            }
            Event::Stop | Event::ServiceError => {
                self.service = Some(false);
                self.binding = None;
                self.disconnected = None;
                self.available = false;
                if matches!(event, Event::Stop) {
                    "验证服务已停止"
                } else {
                    "验证服务发生错误"
                }
            }
            Event::Available => {
                self.available = true;
                "验证服务支持标签间隙校准"
            }
            Event::Binding(b) => return Some(self.queue(b, time)),
            Event::Accepted(op, r, id) => return self.accept(op, r, id, time),
            Event::Preparing(op, r) => {
                if op == Operation::Calibration {
                    self.calibration = None
                }
                self.pending = Some(r.into());
                "验证作业待纸面核对"
            }
            Event::Previous => {
                self.pending.get_or_insert_with(String::new);
                "验证作业待纸面核对"
            }
            Event::Reviewed(op, r) => {
                // A stale acknowledgement cannot unlock another pending label.
                if self
                    .pending
                    .as_deref()
                    .is_some_and(|v| !v.is_empty() && v != r)
                {
                    return None;
                }
                self.pending = None;
                match op {
                    Operation::Sample => "操作者记录已核对纸面",
                    Operation::Check => "操作者已核对校准试打",
                    Operation::Calibration => {
                        if let Some(c) = &mut self.calibration
                            && c.reference == r
                        {
                            c.reviewed = true
                        }
                        "操作者已核对校准走纸"
                    }
                }
            }
            Event::LostQueue => {
                self.binding = None;
                self.disconnected = None;
                "无法读取 Q5 队列"
            }
            Event::Failed => "验证操作失败",
        };
        Some(label.to_owned())
    }
    fn parse(text: &str) -> Self {
        let mut state = Self::default();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let Some((stamp, message)) = line.split_once(' ') else {
                continue;
            };
            if stamp.len() != 13 || !digits(stamp) {
                continue;
            }
            let Ok(time) = stamp.parse::<u64>() else {
                continue;
            };
            let Some(event) = Event::read(message) else {
                continue;
            };
            if let Some(label) = state.observe(event, time) {
                // Only the twelve most recent events are displayed. Keep the
                // counters and pairing state for the entire journal.
                if state.recent.len() == 12 {
                    state.recent.pop_front();
                }
                state.recent.push_back(Observation {
                    time,
                    label,
                    message: message.to_owned(),
                });
            }
        }
        state
    }
    fn summary(&self) -> Value {
        let ready = self.available
            && self.pending.is_none()
            && self
                .binding
                .as_ref()
                .is_some_and(|b| b.usable() && b.jobs == 0);
        let reviewed = self.calibration.as_ref().is_some_and(|c| c.reviewed);
        let gap = if !self.available {
            "此日志尚未显示校准可用，请在新版验证服务启动后重新打开日志。"
        } else if self.pending.is_some() {
            "日志里有待核对的操作。请等打印机停稳并核对结果，再运行 129。"
        } else if !ready {
            "日志未显示 Q5 在线且队列空闲。请检查连接和作业后重新读取日志。"
        } else if reviewed {
            "校准走纸已核对，可用设备当前的纸张设置试打。"
        } else {
            "日志显示队列空闲，可准备校准。"
        };
        let first = match &self.recovery {
            Some(r) => &r.disconnect.first,
            None => &self.first,
        };
        let service = match self.service {
            None => "unknown",
            Some(true) => "running",
            Some(false) => "stopped",
        };
        let mut out = json!({
            "events":self.recent,"service":service,"binding":self.binding,"accepted":self.accepted.len(),
            "first":first,"recovery":self.recovery,"after":self.recovery.as_ref().and_then(|r|r.after.as_ref()),
            "observed":self.recent.back().map(|r|r.time),"calibrationAvailable":self.available,
            "calibration":self.calibration,"pending":self.pending.is_some(),"ready":ready,
            "canVerify":ready&&reviewed,"gapStatus":gap
        });
        if let Some(fields) = out.as_object_mut() {
            fields.retain(|_, v| !v.is_null())
        }
        out
    }
}

pub fn parse(text: &str) -> Result<Value, String> {
    if text.len() > 2 * 1024 * 1024 {
        return Err("请选择不超过 2 MB 的验证日志。".into());
    }
    Ok(Journal::parse(text).summary())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    first: Option<Sample>,
    after: Option<Sample>,
    first_verdict: String,
    after_verdict: String,
}
impl Review {
    fn conclusion(&self) -> &'static str {
        match (
            self.first.is_some(),
            self.after.is_some(),
            self.first_verdict.as_str(),
            self.after_verdict.as_str(),
        ) {
            (_, _, "failed", _) | (_, _, _, "failed") => "纸面验收未通过，请核对作业和实物。",
            (true, true, "printed", "printed") => "已记录首张和拔插后样张均实际出纸。",
            (true, true, "printed", _) => "首张已出纸，拔插后样张待现场核对。",
            (true, false, "printed", _) => "首张已出纸，等待 USB 拔插和复打。",
            (true, ..) => "Windows 已接收作业，纸面结果待现场核对。",
            _ => "等待首张 RAW 作业记录。",
        }
    }
    fn line(job: &Option<Sample>, verdict: &str) -> String {
        let label = match verdict {
            "printed" => "已实际出纸",
            "failed" => "未正确出纸",
            _ => "待核对纸面",
        };
        let info = job
            .as_ref()
            .map(|j| format!("#{} {}", j.id, j.reference))
            .unwrap_or_else(|| "无作业记录".into());
        format!("{info} · {label}")
    }
}
pub fn review(data: Value) -> Result<Value, String> {
    let result: Review = serde_json::from_value(data.clone()).map_err(|_| "验收记录无效")?;
    let Some(name) = data["name"].as_str() else {
        return Ok(result.conclusion().into());
    };
    let observed = data["observed"].as_str().unwrap_or_default();
    let recovery = match (data["before"].as_str(), data["reconnected"].as_str()) {
        (Some(a), Some(b)) => format!("{a} → {b}"),
        _ => "暂无完整记录".into(),
    };
    let first = Review::line(&result.first, &result.first_verdict);
    let after = Review::line(&result.after, &result.after_verdict);
    Ok(format!("汉印 Q5 RAW 验收记录\n来源 {name}\n日志时间 {observed}\nUSB 拔插 {recovery}\n首张样张 {first}\n拔插后复打 {after}\n{}\n",result.conclusion()).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    const READY: &str =
        "HPRT Q5: port=USB004 usb_present=true queue_blocked=false status=0x00000000 jobs=0";
    fn analyze(messages: &[&str]) -> Value {
        let lines = messages
            .iter()
            .enumerate()
            .map(|(i, v)| format!("{} {v}", 1_800_000_000_000u64 + i as u64))
            .collect::<Vec<_>>();
        parse(&lines.join("\r\n")).unwrap()
    }
    #[test]
    fn confirmation_must_belong_to_the_pending_operation() {
        let mut log = vec![
            "service started; normal",
            "gap calibration available; ok",
            READY,
            "Q5-CAL-42: Windows accepted gap calibration job 7; check media",
            "Q5-CAL-20: operator reviewed gap calibration outcome",
        ];
        let pending = analyze(&log);
        assert_eq!(pending["pending"], true);
        assert_eq!(pending["ready"], false);
        log.push("Q5-CAL-42: operator reviewed gap calibration outcome");
        assert_eq!(analyze(&log)["canVerify"], true);
        log.push("service stopped");
        assert_eq!(analyze(&log)["canVerify"], false);
    }
    #[test]
    fn duplicate_log_lines_and_unknown_entries_do_not_count_twice() {
        let job = "Q5-16: Windows accepted RAW job 10; check label";
        let mut messages = vec![
            job,
            job,
            "malformed",
            "Q5-18: Windows accepted RAW job text; note",
        ];
        messages.extend([READY; 18]);
        let result = analyze(&messages);
        assert_eq!(result["accepted"], 1);
        assert_eq!(result["first"]["id"], "10");
        assert_eq!(result["events"].as_array().unwrap().len(), 12);
        assert!(parse(&"a".repeat(2 * 1024 * 1024 + 1)).is_err());
    }
    #[test]
    fn writer_and_parser_agree_on_all_three_commands() {
        for kind in [Operation::Sample, Operation::Calibration, Operation::Check] {
            let reference = format!("{}-900", kind.prefix());
            let send = format!("{reference}: Windows accepted {} 12; inspect", kind.job());
            let review = format!("{reference}: {}", kind.review());
            assert!(matches!(Event::read(&send),Some(Event::Accepted(parsed,_,_))if parsed==kind));
            assert!(matches!(Event::read(&review),Some(Event::Reviewed(parsed,_))if parsed==kind));
        }
    }
}
