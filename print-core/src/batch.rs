//! Batch receipts are stored in the browser. No file content or browser handles
//! cross this boundary. Old snapshots retain the 2.1 storage format so that an
//! upgrade during a partially submitted batch does not create fresh job IDs.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Receipt {
    group: String,
    identity: String,
    id: String,
    #[serde(default)]
    printer: String,
    #[serde(default)]
    order: usize,
    #[serde(default)]
    copies: Option<u16>,
    #[serde(default)]
    item_copies: Option<u16>,
    #[serde(default)]
    pages: Vec<u32>,
    #[serde(default)]
    crop: Value,
    #[serde(default, rename = "page_crops")]
    page_crops: Value,
    #[serde(default, rename = "page_copies")]
    page_copies: Value,
    #[serde(default)]
    options: Value,
    #[serde(default)]
    ui: Value,
    snapshot: String,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    uncertain: bool,
    #[serde(default)]
    job: Option<String>,
}
impl Receipt {
    fn key(&self) -> String {
        json!([self.group, self.identity]).to_string()
    }
    fn matches(&self, snapshot: &Value) -> bool {
        // Old JS and Rust serialize object keys in different orders.
        serde_json::from_str::<Value>(&self.snapshot).is_ok_and(|v| v == *snapshot)
    }
    fn accept(&mut self, job: Option<String>) {
        self.job = job;
        self.done = true;
        self.uncertain = false;
    }
}
#[derive(Deserialize)]
struct Item {
    identity: String,
    name: String,
    #[serde(default)]
    pages: Vec<u32>,
    #[serde(default)]
    copies: Option<u16>,
    #[serde(default)]
    crop: Value,
    #[serde(default, rename = "page_crops")]
    page_crops: Value,
    #[serde(default, rename = "page_copies")]
    page_copies: Value,
    #[serde(default)]
    selected: bool,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    nonce: String,
}
impl Item {
    fn prior<'a>(&self, rows: &'a [Receipt]) -> Option<&'a Receipt> {
        rows.iter().rev().find(|r| {
            r.identity == self.identity
                && (!self.selected || self.group.as_deref() == Some(&r.group))
        })
    }
    fn settings(&self, settings: &Value, trial: bool) -> Result<Value, String> {
        let mut args = settings.clone();
        let map = args.as_object_mut().ok_or("打印设置缺失")?;
        map.remove("ui");
        if trial {
            map.insert("copies".into(), json!(1));
        } else if let Some(copies) = self.copies {
            map.insert("copies".into(), json!(copies));
        }
        if !matches!(args["copies"].as_u64(), Some(1..=99)) {
            return Err("打印份数必须在 1 到 99 之间。".into());
        }
        if !crate::valid_selection(&self.pages, 200) {
            return Err("页码无效或重复。".into());
        }
        if !args["options"].is_object() {
            return Err("打印选项缺失".into());
        }
        args["options"]["pages"] = json!(self.pages);
        args["options"]["crop"] = self.crop.clone();
        if !trial && self.page_copies.is_object() {
            args["copies"] = json!(1);
            args["options"]["page_copies"] = self.page_copies.clone();
            args["options"]["collate"] = json!(false);
        }
        if self.page_crops.is_object() {
            args["options"]["page_crops"] = self.page_crops.clone();
        }
        Ok(args)
    }
}

#[derive(Deserialize)]
struct Job {
    #[serde(default)]
    request_id: Option<String>,
    id: String,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Action {
    Restore {
        items: Vec<Item>,
        printer: Option<String>,
    },
    Plan {
        items: Vec<Item>,
        settings: Value,
        group: String,
        #[serde(default)]
        fresh: bool,
        jobs: Option<Vec<Job>>,
    },
    Transition {
        key: String,
        event: Event,
        job: Option<String>,
    },
    Finish {
        group: String,
    },
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Event {
    Sending,
    Accepted,
    Rejected,
    Unknown,
}

#[derive(Deserialize)]
struct Command {
    rows: Vec<Receipt>,
    #[serde(flatten)]
    action: Action,
}

fn restore(rows: &[Receipt], items: &[Item], printer: Option<&str>) -> Value {
    let candidates = items.iter().flat_map(|item| {
        rows.iter()
            .filter(move |r| r.identity == item.identity && !r.done)
    });
    let Some(first) = candidates
        .clone()
        .find(|r| Some(r.printer.as_str()) == printer)
        .or_else(|| candidates.into_iter().next())
    else {
        return Value::Null;
    };
    let mut order: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let old = rows
                .iter()
                .find(|r| r.identity == item.identity && r.group == first.group);
            (old.map(|r| r.order).unwrap_or(usize::MAX), index, old)
        })
        .collect();
    order.sort_by_key(|r| r.0);
    let entries: Vec<_> = order
        .into_iter()
        .map(|(_, index, old)| {
            let fields = old.map(|r| {
                json!({
                    "range":r.pages.iter().map(u32::to_string).collect::<Vec<_>>().join(","),
                    "crop":r.crop,"page_copies":r.page_copies,"page_crops":r.page_crops,
                    "copies":r.item_copies
                })
            });
            json!({"index":index,"fields":fields})
        })
        .collect();
    json!({"first":first,"entries":entries})
}

fn change_prompt(items: &[Item], prior: &[Option<&Receipt>], printer: &str) -> Option<Value> {
    let first = prior.iter().flatten().next()?;
    let mixed = prior
        .iter()
        .any(|row| row.is_none_or(|r| r.group != first.group || r.printer != printer));
    if !mixed && prior.iter().flatten().any(|r| !r.done) {
        return None;
    }
    let mut names = Vec::new();
    for row in prior.iter().flatten() {
        if !names.contains(&row.printer.as_str()) {
            names.push(row.printer.as_str())
        }
    }
    let lines = items
        .iter()
        .zip(prior)
        .map(|(item, old)| {
            let label = match old {
                Some(r) if r.done => "原任务已接收",
                Some(_) => "原批次未完成",
                None => "新增",
            };
            format!("{} · {label}", item.name)
        })
        .collect::<Vec<_>>()
        .join("\n");
    let names = names.join("、");
    let text = format!(
        "原打印机「{names}」 → 当前「{printer}」\n{lines}\n作为新任务会重新提交所选全部文件。请先确认没有重复出纸。"
    );
    Some(json!({"choose":text,"printer":first.printer}))
}
fn same_name_conflict(rows: &[Receipt], item: &Item, trial: bool) -> bool {
    rows.iter().any(|row| {
        if row.identity == item.identity {
            return false;
        }
        serde_json::from_str::<(bool, String, Value)>(&row.identity)
            .is_ok_and(|(test, name, _)| test == trial && name == item.name)
    })
}

#[derive(Serialize)]
struct Submission {
    index: usize,
    key: String,
    args: Value,
}

#[derive(Default)]
struct Summary {
    skipped: Vec<String>,
    details: Vec<String>,
    changed: usize,
    custom_copies: bool,
    retried: bool,
}
impl Summary {
    fn prompt(&self, trial: bool, settings: &Value) -> Option<String> {
        if trial
            || self.details.is_empty()
            || (!self.custom_copies
                && !self.retried
                && self.details.len() + self.skipped.len() <= 1)
        {
            return None;
        }
        let mut text = String::new();
        if !self.skipped.is_empty() {
            text.push_str(&format!(
                "跳过已接收的 {} 个文件（{}）。",
                self.skipped.len(),
                self.skipped.join("、")
            ));
        }
        if self.changed > 0 {
            text.push_str(&format!("有 {} 个文件的参数已变更。", self.changed));
        }
        let printer = settings["printer"].as_str().unwrap_or_default();
        let nup = settings["options"]["nup"].as_u64().unwrap_or(1).max(1);
        text.push_str(&format!(
            "向「{printer}」提交 {} 个文件，每面 {nup} 页？\n{}",
            self.details.len(),
            self.details.join("\n")
        ));
        Some(text)
    }
    fn record(&mut self, item: &Item, old: Option<&Receipt>, settings: &Value, snapshot: &Value) {
        self.retried |= old.is_some();
        self.changed += usize::from(old.is_some_and(|r| !r.matches(snapshot)));
        self.custom_copies |= item.copies.is_some() && settings["copies"] != snapshot["copies"];
        let pages = if item.pages.is_empty() {
            "全部页".to_owned()
        } else {
            format!(
                "第 {} 页",
                item.pages
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            )
        };
        self.details.push(format!(
            "{} · {} 份 · {pages}",
            item.name, snapshot["copies"]
        ));
    }
}

fn plan(
    mut rows: Vec<Receipt>,
    items: Vec<Item>,
    settings: Value,
    group: String,
    fresh: bool,
    jobs: Option<Vec<Job>>,
) -> Result<Value, String> {
    if !(1..=20).contains(&items.len()) {
        return Err("每批请选择 1 到 20 个文件。".into());
    }
    let mut unique = HashSet::new();
    if items.iter().any(|item| !unique.insert(&item.identity)) {
        return Err("存在内容和名称都相同的文件，请用份数控制重复打印。".into());
    }
    let printer = settings["printer"].as_str().unwrap_or_default();
    let trial = settings["options"]["trial"].as_bool().unwrap_or(false);
    let prior: Vec<_> = items
        .iter()
        .map(|i| if fresh { None } else { i.prior(&rows) })
        .collect();
    if let Some(prompt) = change_prompt(&items, &prior, printer) {
        return Ok(prompt);
    }
    let group = prior
        .iter()
        .flatten()
        .next()
        .map_or(group, |r| r.group.clone());
    let conflicts = items
        .iter()
        .zip(&prior)
        .filter(|(i, r)| r.is_none() && same_name_conflict(&rows, i, trial))
        .map(|(i, _)| i.name.as_str())
        .collect::<Vec<_>>();
    let conflict = (!conflicts.is_empty()).then(|| {
        format!(
            "以下文件与未完成批次同名，但内容不同，将作为新文件打印。确认继续？\n{}",
            conflicts.join("\n")
        )
    });
    if prior.iter().flatten().any(|r| r.uncertain) && jobs.is_none() {
        return Ok(json!({"lookup":true}));
    }
    let mut ids = Vec::new();
    let mut todo = Vec::new();
    let mut summary = Summary::default();
    for (index, item) in items.iter().enumerate() {
        let pos = rows
            .iter()
            .position(|r| r.group == group && r.identity == item.identity);
        if let Some(p) = pos {
            let old = &mut rows[p];
            if old.uncertain
                && let Some(job) = jobs
                    .as_ref()
                    .and_then(|jobs| jobs.iter().find(|j| j.request_id.as_ref() == Some(&old.id)))
            {
                old.accept(Some(job.id.clone()));
            }
            if old.done {
                if let Some(id) = &old.job {
                    ids.push(id.clone());
                }
                summary.skipped.push(item.name.clone());
                continue;
            }
        }
        let old = pos.map(|p| &rows[p]);
        let snapshot = item.settings(&settings, trial)?;
        let same = old.filter(|r| r.matches(&snapshot));
        if old.is_some_and(|r| r.uncertain) && same.is_none() {
            return Err(format!(
                "「{}」接收结果未知，请先核对任务，再恢复原参数或清除待核对回执。",
                item.name
            ));
        }
        summary.record(item, old, &settings, &snapshot);
        let id = same.map_or_else(|| item.nonce.clone(), |r| r.id.clone());
        let receipt = Receipt {
            id: id.clone(),
            identity: item.identity.clone(),
            group: group.clone(),
            printer: printer.into(),
            order: old.map_or(index, |r| r.order),
            copies: settings["copies"].as_u64().map(|v| v as u16),
            item_copies: item.copies,
            pages: item.pages.clone(),
            crop: item.crop.clone(),
            page_crops: item.page_crops.clone(),
            page_copies: item.page_copies.clone(),
            ui: settings["ui"].clone(),
            options: snapshot["options"].clone(),
            snapshot: snapshot.to_string(),
            uncertain: same.is_some_and(|r| r.uncertain),
            done: false,
            job: None,
        };
        let mut args = snapshot;
        args["request_id"] = id.into();
        todo.push(Submission {
            index,
            key: receipt.key(),
            args,
        });
        if let Some(p) = pos {
            rows[p] = receipt
        } else {
            rows.push(receipt)
        }
    }
    Ok(
        json!({"group":group,"conflict":conflict,"confirm":summary.prompt(trial,&settings),
        "todo":todo,"ids":ids,"rows":rows}),
    )
}

pub fn dispatch(data: Value) -> Result<Value, String> {
    let Command { mut rows, action } =
        serde_json::from_value(data).map_err(|_| "批次参数或回执无效，请先核对历史任务。")?;
    match action {
        Action::Restore { items, printer } => Ok(restore(&rows, &items, printer.as_deref())),
        Action::Plan {
            items,
            settings,
            group,
            fresh,
            jobs,
        } => plan(rows, items, settings, group, fresh, jobs),
        Action::Transition { key, event, job } => {
            let row = rows
                .iter_mut()
                .find(|r| r.key() == key)
                .ok_or("未找到当前批次的任务回执。")?;
            if row.done {
                return Err("此文件已接收，请勿重复提交。".into());
            }
            match event {
                Event::Sending => row.uncertain = true,
                Event::Accepted => row.accept(job),
                Event::Rejected => row.uncertain = false,
                Event::Unknown => row.uncertain = true,
            }
            Ok(json!(rows))
        }
        Action::Finish { group } => {
            if rows.iter().all(|r| r.group != group || r.done) {
                rows.retain(|r| r.group != group)
            }
            Ok(json!(rows))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> Value {
        json!({"rows":[],"kind":"plan","settings":{"printer":"前台","copies":2,"options":{"nup":1}},
            "group":"batch","items":[
                {"identity":"[false,\"a\",\"aaa\"]","name":"a","pages":[1],"nonce":"first"},
                {"identity":"[false,\"b\",\"bbb\"]","name":"b","pages":[2],"nonce":"second","copies":4}]})
    }

    fn event(rows: &Value, task: &Value, kind: &str) -> Value {
        dispatch(
            json!({"rows":rows,"kind":"transition","event":kind,"key":task["key"],"job":"job-1"}),
        )
        .unwrap()
    }

    #[test]
    fn old_snapshot_order_preserves_the_original_request_id() {
        let mut req = request();
        let plan = dispatch(req.clone()).unwrap();
        req["rows"] = plan["rows"].clone();
        req["rows"][0]["snapshot"] =
            json!(r#"{"printer":"前台","copies":2,"options":{"pages":[1],"crop":null,"nup":1}}"#);
        req["items"][0]["nonce"] = json!("new");
        req["items"][1]["copies"] = json!(9);
        req["items"][1]["nonce"] = json!("changed");
        let retry = dispatch(req).unwrap();
        assert_eq!(retry["todo"][0]["args"]["request_id"], "first");
        assert_eq!(retry["todo"][1]["args"]["request_id"], "changed");
        assert!(retry["confirm"].as_str().unwrap().contains("有 1 个文件"));
    }

    #[test]
    fn unknown_delivery_requires_reconciliation_before_replanning() {
        let mut req = request();
        let plan = dispatch(req.clone()).unwrap();
        let rows = event(&plan["rows"], &plan["todo"][0], "sending");
        req["rows"] = event(&rows, &plan["todo"][0], "unknown");
        req["items"][0]["copies"] = json!(5);
        assert_eq!(dispatch(req.clone()).unwrap()["lookup"], true);
        req["jobs"] = json!([]);
        assert!(dispatch(req.clone()).unwrap_err().contains("接收结果未知"));
        req["jobs"] =
            json!([{"id":"another-user","request_id":null},{"id":"job-1","request_id":"first"}]);
        let retry = dispatch(req).unwrap();
        assert_eq!(retry["ids"], json!(["job-1"]));
        assert_eq!(retry["todo"].as_array().unwrap().len(), 1);
        assert_eq!(retry["todo"][0]["args"]["copies"], 4);
    }

    #[test]
    fn group_cleanup_cannot_remove_a_pending_tail() {
        let plan = dispatch(request()).unwrap();
        let rows = event(&plan["rows"], &plan["todo"][0], "accepted");
        let cleanup =
            |rows: &Value| dispatch(json!({"kind":"finish","rows":rows,"group":"batch"})).unwrap();
        assert_eq!(cleanup(&rows), rows);
        let done = event(&rows, &plan["todo"][1], "accepted");
        assert_eq!(cleanup(&done), json!([]));
    }

    #[test]
    fn new_destination_requires_confirmation_and_new_ids() {
        let mut req = request();
        req["rows"] = dispatch(req.clone()).unwrap()["rows"].clone();
        req["settings"]["printer"] = json!("仓库");
        req["items"][0]["nonce"] = json!("new-id");
        req["group"] = json!("another");
        assert_eq!(dispatch(req.clone()).unwrap()["printer"], "前台");
        req["fresh"] = json!(true);
        let plan = dispatch(req).unwrap();
        assert_eq!(plan["todo"][0]["args"]["request_id"], "new-id");
        assert_eq!(plan["rows"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn duplicates_and_invalid_page_sets_are_rejected_before_sending() {
        let mut req = request();
        req["items"][1]["identity"] = req["items"][0]["identity"].clone();
        assert!(dispatch(req).unwrap_err().contains("名称都相同"));
        for bad in [json!([0]), json!([2, 2]), json!([10, 1]), json!([201])] {
            let mut req = request();
            req["items"][1]["pages"] = bad;
            assert!(dispatch(req).is_err());
        }
    }

    #[test]
    fn same_name_with_new_content_never_inherits_an_old_id() {
        let mut req = request();
        let plan = dispatch(req.clone()).unwrap();
        req["rows"] = plan["rows"].clone();
        req["items"].as_array_mut().unwrap().truncate(1);
        req["items"][0]["identity"] = json!("[false,\"a\",\"new\"]");
        req["items"][0]["nonce"] = json!("new");
        let plan = dispatch(req).unwrap();
        assert!(plan["conflict"].is_string());
        assert_eq!(plan["todo"][0]["args"]["request_id"], "new");
    }
}
