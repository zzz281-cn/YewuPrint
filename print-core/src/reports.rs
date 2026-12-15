//! Workbench reporting uses the already-authorized jobs returned by the API.
//! Local dates and display names are supplied by the browser, never by the host.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Copy, Clone, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
enum State {
    Receiving,
    Queued,
    Held,
    Delivering,
    HandedOff,
    Canceled,
    Failed,
    Uncertain,
    #[default]
    #[serde(other)]
    Unknown,
}
impl State {
    fn label(self) -> &'static str {
        match self {
            Self::Receiving => "等待文件",
            Self::Queued => "等待打印",
            Self::Held => "已暂停",
            Self::Delivering => "交付中",
            Self::HandedOff => "已交给 Windows",
            Self::Canceled => "已请求取消",
            Self::Failed => "提交失败",
            Self::Uncertain => "输出待确认",
            Self::Unknown => "未知状态",
        }
    }
    fn active(self) -> bool {
        matches!(
            self,
            Self::Receiving | Self::Queued | Self::Held | Self::Delivering
        )
    }
    fn issue(self) -> bool {
        matches!(self, Self::Failed | Self::Uncertain)
    }
    fn terminal(self) -> bool {
        !self.active() && self != Self::Unknown
    }
}

#[derive(Default, Debug, Deserialize)]
#[serde(default)]
struct Usage {
    pages: u32,
    sheets: u32,
    sides: u32,
    width: Option<f64>,
    height: Option<f64>,
}
#[derive(Default, Debug, Deserialize)]
#[serde(default)]
struct Job {
    id: Value,
    printer: String,
    filename: String,
    created: u64,
    status: State,
    windows_id: Option<u32>,
    copies: u16,
    usage: Option<Usage>,
    error: Option<String>,
    pages: Vec<u32>,
    trial: bool,
    nup: u8,
    retained: Option<bool>,
}
impl Job {
    fn matches(&self, since: u64, query: &str) -> bool {
        if self.created < since {
            return false;
        }
        if query.is_empty() {
            return true;
        }
        let windows = self.windows_id.map(|v| v.to_string()).unwrap_or_default();
        format!(
            "{} {} {} {windows}",
            self.printer,
            self.filename,
            self.status.label()
        )
        .to_lowercase()
        .contains(query)
    }
    fn actions(&self) -> Vec<[&'static str; 2]> {
        let cancel = ["取消", "cancel"];
        let mut actions = match self.status {
            State::Receiving | State::HandedOff => vec![cancel],
            State::Queued => vec![["暂停", "pause"], cancel],
            State::Held => vec![["继续", "resume"], cancel],
            State::Uncertain if self.windows_id.is_some_and(|v| v != 0) => vec![cancel],
            _ => vec![],
        };
        if self.status.terminal() && self.retained != Some(false) {
            actions.push(["重打", "reprint"])
        }
        actions
    }
    fn range(&self) -> String {
        let mut text = String::new();
        if self.trial {
            text.push_str("试打 · ")
        }
        if self.pages.is_empty() {
            text.push_str("全部页")
        } else {
            let pages = self
                .pages
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            text.push_str(&format!("第 {pages} 页"));
        }
        if self.nup > 1 {
            text.push_str(&format!(" · 每面 {} 页", self.nup))
        }
        text
    }
    fn issue_text(&self) -> String {
        match self.error.as_deref() {
            Some(e) if !e.is_empty() => format!("{e} {}", diagnose(e)),
            _ => String::new(),
        }
    }
    fn view(&self, index: usize) -> Value {
        json!({"index":index,"label":self.status.label(),"active":self.status.active(),
            "actions":self.actions(),"range":self.range(),"issue":self.issue_text()})
    }
}

pub fn diagnose(text: &str) -> &'static str {
    let upper = text.to_ascii_uppercase();
    let any = |patterns: &[&str]| patterns.iter().any(|part| upper.contains(part));
    if any(&["卡纸", "纸张堵塞", "PAPER JAM"]) {
        "按设备面板提示清除卡纸，合盖后刷新状态。"
    } else if any(&["缺纸", "纸张用尽", "OUT OF PAPER"]) {
        "补充匹配的纸张，检查纸盒与进纸方向。"
    } else if any(&["Q5", "USB"]) {
        "检查 USB 原端口、标签方向与上盖，换纸后可到维护页校准间隙。"
    } else if any(&["脱机", "离线", "连接", "端口", "OFFLINE"]) {
        "检查电源和连接，确认 Windows 队列未设置为脱机。"
    } else if any(&["未应用", "双面", "纸型", "纸张", "驱动"]) {
        "先在维护页查看支持的纸型和双面能力，尝试驱动默认设置。"
    } else if any(&["文件", "PDF", "图片", "页码"]) {
        "核对文件、页码和密码保护，必要时重新导出 PDF。"
    } else if any(&["暂停", "PAUSED"]) {
        "请在 Windows 打印队列中恢复打印。"
    } else {
        "请先核对 Windows 队列与实际出纸，再决定是否重打。"
    }
}

#[derive(Default, Serialize, Debug, PartialEq)]
struct Totals {
    jobs: usize,
    handed: usize,
    issues: usize,
    pages: u64,
    sheets: u64,
    missing: usize,
}
impl Totals {
    fn add(&mut self, j: &Job) {
        self.jobs += 1;
        if j.status.issue() {
            self.issues += 1;
        }
        if j.status != State::HandedOff {
            return;
        }
        self.handed += 1;
        if let Some(u) = &j.usage {
            self.pages += u64::from(u.pages);
            self.sheets += u64::from(u.sheets);
        } else {
            self.missing += 1;
        }
    }
}
fn report(items: &[Job], since: u64, query: &str, recent: &[Value]) -> Value {
    let query = query.trim().to_lowercase();
    let mut totals = Totals::default();
    let mut matches = Vec::new();
    let mut summaries = Vec::new();
    let mut review = false;
    for (index, j) in items.iter().enumerate() {
        if j.matches(since, &query) {
            totals.add(j);
            matches.push(j.view(index));
        }
        if recent.contains(&j.id) {
            review |= j.status.issue();
            let mut line = format!("{} · {}", j.filename, j.status.label());
            if j.error.as_ref().is_some_and(|v| !v.is_empty()) {
                line.push_str(&format!(" · {}", j.issue_text()))
            }
            summaries.push(line);
        }
    }
    let mut note="统计筛选结果中的进行中和历史任务，最多 100 条。按 Windows 交付记录估算，含试打，实际用量以设备为准。".to_string();
    if totals.missing > 0 {
        note.push_str(&format!("有 {} 个旧任务缺少用纸数据。", totals.missing))
    }
    json!({"totals":totals,"matches":matches,"recent":summaries,"review":review,"note":note})
}

fn notifications(jobs: &[Job], watch: &[Value]) -> Value {
    let mut indices = Vec::new();
    let mut pending = Vec::new();
    let mut states = Vec::new();
    for (index, job) in jobs.iter().enumerate() {
        if !watch.contains(&job.id) {
            continue;
        }
        if job.status.terminal() {
            indices.push(index);
            states.push(job.status);
        } else {
            pending.push(&job.id)
        }
    }
    let summary = [
        State::Failed,
        State::Uncertain,
        State::HandedOff,
        State::Canceled,
    ]
    .into_iter()
    .filter_map(|s| {
        let count = states.iter().filter(|&&event| event == s).count();
        (count > 0).then(|| format!("{count} 项{}", s.label()))
    })
    .collect::<Vec<_>>()
    .join(" · ");
    json!({"indices":indices,"pending":pending,"summary":summary})
}

pub fn csv_field(value: &str) -> String {
    let first =
        value.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}' || c.is_control());
    let guard = if first.starts_with(['=', '+', '-', '@']) {
        "'"
    } else {
        ""
    };
    format!("\"{guard}{}\"", value.replace('"', "\"\""))
}
fn csv_row(fields: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    fields
        .into_iter()
        .map(|field| csv_field(field.as_ref()))
        .collect::<Vec<_>>()
        .join(",")
}
fn export(jobs: &[Job], dates: &[String]) -> Result<String, String> {
    if jobs.len() != dates.len() {
        return Err("任务时间与报表记录数量不一致。".into());
    }
    let mut text = String::from("\u{feff}");
    text.push_str(&csv_row([
        "时间",
        "文件",
        "打印机",
        "状态",
        "份数",
        "交付页数",
        "面数",
        "预计用纸",
        "纸宽 mm",
        "纸高 mm",
        "故障",
    ]));
    for (job, date) in jobs.iter().zip(dates) {
        let u = job.usage.as_ref();
        let field = |f: fn(&Usage) -> u32| u.map(|v| f(v).to_string()).unwrap_or_default();
        let mm = |f: fn(&Usage) -> Option<f64>| {
            u.and_then(f).map(|v| format!("{v:.1}")).unwrap_or_default()
        };
        text.push_str("\r\n");
        text.push_str(&csv_row([
            date.clone(),
            job.filename.clone(),
            job.printer.clone(),
            job.status.label().to_owned(),
            job.copies.to_string(),
            field(|v| v.pages),
            field(|v| v.sides),
            field(|v| v.sheets),
            mm(|v| v.width),
            mm(|v| v.height),
            job.error.clone().unwrap_or_default(),
        ]));
    }
    Ok(text)
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Action {
    Report {
        items: Vec<Job>,
        #[serde(default)]
        since: u64,
        #[serde(default)]
        query: String,
        #[serde(default)]
        recent: Vec<Value>,
    },
    Csv {
        items: Vec<Job>,
        dates: Vec<String>,
    },
    Notifications {
        items: Vec<Job>,
        watch: Vec<Value>,
    },
    Diagnose {
        text: String,
    },
    Field {
        text: String,
    },
}
pub fn dispatch(data: Value) -> Result<Value, String> {
    let action = serde_json::from_value(data).map_err(|_| "作业记录格式无效。")?;
    Ok(match action {
        Action::Report {
            items,
            since,
            query,
            recent,
        } => report(&items, since, &query, &recent),
        Action::Csv { items, dates } => Value::String(export(&items, &dates)?),
        Action::Notifications { items, watch } => notifications(&items, &watch),
        Action::Diagnose { text } => diagnose(&text).into(),
        Action::Field { text } => csv_field(&text).into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Vec<Job> {
        serde_json::from_value(json!([
            {"id":"a","created":9,"status":"failed","filename":"result","usage":{"pages":5}},
            {"id":"b","created":10,"status":"handed_off","printer":"Office","usage":{"pages":12,"sides":6,"sheets":3}},
            {"id":"c","created":11,"status":"handed_off","printer":"offICE"},
            {"id":"d","created":12,"status":"uncertain","windows_id":31,"error":"USB 缺纸"},
            {"id":"e","created":13,"status":"receiving"}
        ])).unwrap()
    }
    #[test]
    fn filters_do_not_hide_recent_exceptions() {
        let jobs = example();
        let r = report(&jobs, 10, " OFFICE ", &[json!("d")]);
        assert_eq!(
            r["totals"],
            json!({"jobs":2,"handed":2,"issues":0,"pages":12,"sheets":3,"missing":1})
        );
        assert_eq!(r["review"], true);
        assert_eq!(r["matches"][0]["index"], 1);
        assert_eq!(r["recent"].as_array().unwrap().len(), 1);
        assert!(r["recent"][0].as_str().unwrap().contains("补充匹配"));
        assert_eq!(report(&jobs, 0, "31", &[])["totals"]["issues"], 1);
        assert_eq!(report(&jobs, 11, "已交给", &[])["totals"]["jobs"], 1);
    }
    #[test]
    fn actions_depend_on_retention_and_spooler_id() {
        let mut job = Job {
            status: State::Uncertain,
            retained: Some(false),
            ..Job::default()
        };
        assert!(job.actions().is_empty());
        job.windows_id = Some(19);
        assert_eq!(job.actions(), vec![["取消", "cancel"]]);
        job.retained = Some(true);
        assert_eq!(job.actions().last().unwrap()[1], "reprint");
        job.status = State::Delivering;
        assert!(job.actions().is_empty());
    }
    #[test]
    fn export_quotes_formula_prefixes_quotes_and_newlines() {
        let job = Job {
            filename: "\t=SUM(1,2)".into(),
            printer: "A\"B".into(),
            error: Some("一\n二".into()),
            usage: Some(Usage {
                width: Some(100.),
                height: Some(12.25),
                ..Usage::default()
            }),
            ..Job::default()
        };
        let text = export(&[job], &["昨天".into()]).unwrap();
        assert!(text.starts_with("\u{feff}\"时间\""));
        assert!(text.contains("\"'\t=SUM(1,2)\""));
        assert!(text.contains("\"A\"\"B\""));
        assert!(text.contains("\"100.0\""));
        assert!(text.ends_with("\"一\n二\""));
        assert!(export(&example(), &[]).is_err());
    }
    #[test]
    fn only_watched_jobs_are_notified() {
        let update = notifications(
            &example(),
            &[json!("a"), json!("c"), json!("e"), json!("expired")],
        );
        assert_eq!(update["indices"], json!([0, 2]));
        assert_eq!(update["pending"], json!(["e"]));
        assert_eq!(update["summary"], "1 项提交失败 · 1 项已交给 Windows");
    }
}
