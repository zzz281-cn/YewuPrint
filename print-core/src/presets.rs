//! Saved workbench values use strings (the YewuPrint-1 interchange format).
//! Only named print preferences are imported. Batch receipts, notification
//! switches, open files and local session credentials are outside this schema.
use crate::media::{Form, change};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

const LIMIT: usize = 30;
const MAX_CONFIG: usize = 512 * 1024;
type Fields = BTreeMap<String, String>;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Settings {
    pub shared: Vec<String>,
    pub default: Option<String>,
}
impl Settings {
    pub fn normalize(&mut self, queues: &[&str]) -> Result<(), &'static str> {
        self.shared.sort();
        self.shared.dedup();
        if self
            .shared
            .iter()
            .chain(self.default.iter())
            .any(|q| !queues.contains(&q.as_str()))
        {
            return Err("设置包含已移除的 Windows 队列。");
        }
        Ok(())
    }
}

fn number(value: &str) -> Option<f64> {
    value.parse::<f64>().ok().filter(|v| v.is_finite())
}
fn decimal(value: &str, min: f64, max: f64) -> bool {
    number(value)
        .is_some_and(|v| (min..=max).contains(&v) && (v * 10. - (v * 10.).round()).abs() < 1e-6)
}
fn acceptable(key: &str, value: &str) -> bool {
    if value.encode_utf16().count() > 256 || value.chars().any(char::is_control) {
        return false;
    }
    match key {
        "name" | "media" => !value.trim().is_empty(),
        "width" => decimal(value, 20., 104.),
        "height" => decimal(value, 20., 200.),
        "formWidth" | "formHeight" => value.is_empty() || number(value).is_some_and(|v| v >= 0.),
        "rotation" => matches!(value, "0" | "90" | "180" | "270"),
        "gap" => matches!(value, "1" | "2" | "3"),
        "x" | "y" => decimal(value, -50., 50.),
        "scaling" => matches!(value, "fit" | "fill" | "actual"),
        "mode" => matches!(value, "auto" | "office" | "label"),
        "orientation" => matches!(value, "landscape" | "portrait"),
        "color" | "duplex" => matches!(value, "" | "true" | "false"),
        "trim" | "auto" => matches!(value, "true" | "false"),
        "nup" => matches!(value, "1" | "2" | "4"),
        _ => false,
    }
}
fn validate(fields: &Fields, named: bool) -> Result<(), String> {
    if !fields.contains_key("media") || named && !fields.contains_key("name") {
        return Err("方案缺少名称或纸型。".into());
    }
    for (key, v) in fields {
        if !acceptable(key, v) {
            return Err(format!("方案参数无效，请核对 {key}。"));
        }
    }
    if get(fields, "media") == "custom" {
        if !crate::label_size(
            number(get(fields, "width")).unwrap_or_default(),
            number(get(fields, "height")).unwrap_or_default(),
        ) {
            return Err("标签尺寸不可用。".into());
        }
        if matches!(get(fields, "nup"), "2" | "4") {
            return Err("自定义标签不支持合并排版。".into());
        }
    }
    if matches!(get(fields, "nup"), "2" | "4") && !matches!(get(fields, "scaling"), "" | "fit") {
        return Err("合并排版仅支持适应纸张。".into());
    }
    Ok(())
}
fn get<'a>(fields: &'a Fields, key: &str) -> &'a str {
    fields.get(key).map_or("", String::as_str)
}
fn changed(fields: &Fields, form: &Form) -> String {
    if let (Some(width), Some(height)) = (
        number(get(fields, "formWidth")),
        number(get(fields, "formHeight")),
    ) {
        return change(
            &Form {
                id: form.id.clone(),
                width,
                height,
                name: String::new(),
            },
            Some(form),
        );
    }
    String::new()
}

#[derive(Deserialize)]
struct Device {
    forms: Vec<Form>,
    color: bool,
    duplex: bool,
}
impl Device {
    fn form(&self, item: &Fields) -> Option<&Form> {
        self.forms.iter().find(|p| p.id == get(item, "media"))
    }
    fn issue(&self, item: &Fields) -> String {
        let Some(form) = self.form(item) else {
            return "此打印机已不支持方案中的纸型，请重新选择。".into();
        };
        let notice = changed(item, form);
        if !notice.is_empty() {
            return format!("{notice}，请重新保存方案。");
        }
        if get(item, "color") == "true" && !self.color {
            return "设备不支持彩色。".into();
        }
        if get(item, "duplex") == "true" && !self.duplex {
            return "设备不支持双面。".into();
        }
        validate(item, false).err().unwrap_or_default()
    }
    fn restore(&self, mut item: Fields) -> Value {
        let Some(form) = self.form(&item) else {
            let warning = if self.forms.is_empty() {
                ""
            } else {
                "原纸张已不可用，请核对当前纸张"
            };
            return json!({"warning":warning});
        };
        let warning = changed(&item, form);
        item.retain(|k, v| acceptable(k, v));
        if !self.color {
            item.remove("color");
        }
        if !self.duplex {
            item.remove("duplex");
        }
        item.entry("mode".into())
            .or_insert_with(|| "auto".to_owned());
        item.entry("orientation".into())
            .or_insert_with(|| "portrait".to_owned());
        json!({"warning":warning,"fields":item})
    }
    fn builtin(&self) -> Vec<Fields> {
        let mut list = Vec::new();
        if let Some(a4) = self
            .forms
            .iter()
            .find(|f| f.id == "9")
            .or_else(|| self.forms.iter().find(|f| f.is_a4()))
        {
            let mut office = fields(&[
                ("media", &a4.id),
                ("name", "A4 办公单面"),
                ("orientation", "portrait"),
                ("mode", "office"),
                ("color", ""),
                ("scaling", "fit"),
                ("x", "0"),
                ("y", "0"),
                ("duplex", if self.duplex { "false" } else { "" }),
            ]);
            list.push(office.clone());
            if self.duplex {
                office.insert("duplex".into(), "true".into());
                office.insert("name".into(), "A4 双面 · 长边".into());
                list.push(office);
            }
        }
        if self.forms.iter().any(|f| f.id == "custom") {
            let mut label = template("100", "30");
            label.extend(fields(&[
                ("name", "标签 100 × 30 mm"),
                ("mode", "label"),
                ("scaling", "fit"),
                ("color", ""),
                ("duplex", ""),
            ]));
            list.push(label);
        }
        list
    }
    fn menu(&self, saved: Vec<Fields>) -> Value {
        let saved_len = saved.len();
        let mut quick = 0;
        let list = saved
            .into_iter()
            .chain(self.builtin())
            .enumerate()
            .map(|(i, item)| {
                let issue = self.issue(&item);
                let pin = issue.is_empty() && quick < 2;
                if pin {
                    quick += 1;
                }
                json!({"item":item,"issue":issue,"saved":i<saved_len,"quick":pin})
            })
            .collect::<Vec<_>>();
        json!(list)
    }
}

fn fields(pairs: &[(&str, &str)]) -> Fields {
    pairs
        .iter()
        .map(|(key, val)| (key.to_string(), val.to_string()))
        .collect()
}
fn template(width: &str, height: &str) -> Fields {
    let name = format!("{width} × {height} mm");
    fields(&[
        ("name", &name),
        ("media", "custom"),
        ("width", width),
        ("height", height),
        ("gap", "2"),
        ("x", "0"),
        ("y", "0"),
        ("rotation", "0"),
    ])
}
fn named_items(value: Value) -> Vec<Fields> {
    // A damaged individual local record should not disable the entire page.
    let Value::Array(list) = value else {
        return vec![];
    };
    list.into_iter()
        .filter_map(|v| serde_json::from_value::<Fields>(v).ok())
        .filter(|v| !get(v, "name").trim().is_empty())
        .take(LIMIT)
        .collect()
}
fn save(mut item: Fields, mut saved: Vec<Fields>, is_template: bool) -> Result<Value, String> {
    let name = get(&item, "name").trim().to_string();
    if is_template && get(&item, "media") != "custom" {
        return Err("请先选择自定义标签。".into());
    }
    item.insert("name".into(), name.clone());
    validate(&item, true)?;
    let old_len = saved.len();
    saved.retain(|other| get(other, "name") != name);
    let replace = saved.len() != old_len;
    saved.insert(0, item);
    saved.truncate(LIMIT);
    Ok(json!({"items":saved,"replace":replace}))
}

fn valid_preference_key(k: &str) -> bool {
    k == "yewu:templates"
        || ["yewu:presets:", "yewu:settings:"].iter().any(|prefix| {
            k.strip_prefix(prefix)
                .is_some_and(|name| !name.is_empty() && !name.chars().any(char::is_control))
        })
}
fn validate_preferences(prefs: &BTreeMap<String, Value>) -> Result<(), String> {
    for (key, v) in prefs {
        if !valid_preference_key(key) {
            return Err("配置包含不支持的偏好键。".into());
        }
        if key.starts_with("yewu:settings:") {
            let entry: Fields =
                serde_json::from_value(v.clone()).map_err(|_| "设备偏好格式错误。")?;
            validate(&entry, false)?;
        } else {
            let list: Vec<Fields> =
                serde_json::from_value(v.clone()).map_err(|_| "模板或常用方案格式错误。")?;
            if list.len() > LIMIT {
                return Err("每个列表最多保存 30 项。".into());
            }
            let mut names = HashSet::new();
            for entry in &list {
                validate(entry, true)?;
                if key == "yewu:templates" && get(entry, "media") != "custom" {
                    return Err("标签模板需要自定义纸型。".into());
                }
                if !names.insert(get(entry, "name")) {
                    return Err("配置中存在同名方案。".into());
                }
            }
        }
    }
    Ok(())
}
#[derive(Serialize, Deserialize)]
struct Configuration {
    format: String,
    settings: Settings,
    preferences: BTreeMap<String, Value>,
}
fn import(text: &str, queues: &[String]) -> Result<Value, String> {
    if text.len() > MAX_CONFIG {
        return Err("配置文件过大。".into());
    }
    let data: Value = serde_json::from_str(text).map_err(|_| "配置不是有效的 JSON 文件。")?;
    if data["format"] != "YewuPrint-1" || data["settings"].get("default").is_none() {
        return Err("请选择有效的页坞打印配置。".into());
    }
    let mut config: Configuration =
        serde_json::from_value(data).map_err(|_| "请选择有效的页坞打印配置。")?;
    validate_preferences(&config.preferences)?;
    config
        .settings
        .normalize(&queues.iter().map(String::as_str).collect::<Vec<_>>())?;
    let default = config.settings.default.as_deref().unwrap_or("自动");
    let shared = if config.settings.shared.is_empty() {
        "无".to_string()
    } else {
        config.settings.shared.join("、")
    };
    let prompt = format!(
        "导入同名设备偏好和模板，替换默认队列及共享名单？默认队列为 {default}。共享设备为 {shared}。"
    );
    Ok(json!({"settings":config.settings,"preferences":config.preferences,"prompt":prompt}))
}
fn export(settings: Settings, preferences: BTreeMap<String, Value>) -> Result<String, String> {
    validate_preferences(&preferences)?;
    let config = Configuration {
        format: "YewuPrint-1".into(),
        settings,
        preferences,
    };
    let output = serde_json::to_string_pretty(&config).map_err(|_| "导出配置失败。")?;
    if output.len() > MAX_CONFIG {
        return Err("配置大于 512 KiB，请减少模板或方案数量。".into());
    }
    Ok(output)
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Action {
    Menu {
        device: Device,
        saved: Value,
    },
    Issue {
        device: Device,
        item: Fields,
    },
    Restore {
        device: Device,
        item: Value,
    },
    Templates {
        saved: Value,
    },
    Save {
        item: Fields,
        saved: Value,
        template: bool,
    },
    Import {
        text: String,
        queues: Vec<String>,
    },
    Export {
        settings: Settings,
        preferences: BTreeMap<String, Value>,
    },
}
pub fn dispatch(data: Value) -> Result<Value, String> {
    let action: Action = serde_json::from_value(data).map_err(|_| "方案或配置格式不正确。")?;
    match action {
        Action::Menu { device, saved } => Ok(device.menu(named_items(saved))),
        Action::Issue { device, item } => Ok(device.issue(&item).into()),
        Action::Restore { device, item } => Ok(match serde_json::from_value(item) {
            Ok(item) => device.restore(item),
            Err(_) => json!({"warning":"无法读取原设置，请重新选择纸张。"}),
        }),
        Action::Templates { saved } => {
            let mut items = named_items(saved);
            let count = items.len();
            items.extend(
                [("100", "30"), ("40", "30"), ("60", "40"), ("100", "150")]
                    .map(|(w, h)| template(w, h)),
            );
            Ok(json!({"items":items,"count":count}))
        }
        Action::Save {
            item,
            saved,
            template,
        } => save(item, named_items(saved), template),
        Action::Import { text, queues } => import(&text, &queues),
        Action::Export {
            settings,
            preferences,
        } => Ok(export(settings, preferences)?.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn device() -> Device {
        Device {
            forms: vec![
                Form {
                    name: "A4".into(),
                    id: "9".into(),
                    width: 210.,
                    height: 297.,
                },
                Form {
                    name: "标签".into(),
                    id: "custom".into(),
                    width: 100.,
                    height: 30.,
                },
            ],
            color: false,
            duplex: true,
        }
    }
    #[test]
    fn missing_forms_cannot_become_quick_presets() {
        let menu = device().menu(vec![
            fields(&[("name", "旧纸张"), ("media", "4")]),
            fields(&[("name", "彩色"), ("media", "9"), ("color", "true")]),
        ]);
        assert_eq!(menu[0]["quick"], false);
        assert_eq!(menu[1]["quick"], false);
        assert_eq!(menu[2]["quick"], true);
        assert_eq!(menu[3]["quick"], true);
        assert_eq!(menu[4]["quick"], false);
        assert_eq!(menu[3]["item"]["duplex"], "true");
    }
    #[test]
    fn save_replaces_by_name_and_caps_history() {
        let list = (0..30)
            .map(|i| fields(&[("name", &i.to_string()), ("media", "9")]))
            .collect::<Vec<_>>();
        let update = save(
            fields(&[("name", " 19 "), ("media", "9"), ("rotation", "90")]),
            list.clone(),
            false,
        )
        .unwrap();
        assert_eq!(update["replace"], true);
        assert_eq!(update["items"][0]["name"], "19");
        assert_eq!(update["items"].as_array().unwrap().len(), 30);
        let append = save(template("100", "30"), list, true).unwrap();
        assert_eq!(append["items"][29]["name"], "28");
    }
    #[test]
    fn restore_drops_unsupported_and_out_of_range_fields() {
        let result = device().restore(fields(&[
            ("media", "9"),
            ("color", "true"),
            ("x", "51"),
            ("rotation", "45"),
            ("y", "-49.5"),
        ]));
        let selected = &result["fields"];
        assert!(
            selected["color"].is_null()
                && selected["x"].is_null()
                && selected["rotation"].is_null()
        );
        assert_eq!(selected["y"], "-49.5");
        assert!(device().restore(fields(&[("media", "missing")]))["fields"].is_null());
    }
    #[test]
    fn invalid_imports_never_reach_local_storage() {
        let mut config = json!({"format":"YewuPrint-1","settings":{"default":null,"shared":[]},"preferences":{}});
        for value in [
            json!({"yewu:batch-2.1":{}}),
            json!({"yewu:templates":[{"name":"bad","media":"custom","width":"105","height":"30"}]}),
            json!({"yewu:settings:x":{"media":"9","copies":"100"}}),
            json!({"yewu:presets:p":[{"name":"bad","media":"9","nup":"4","scaling":"fill"}]}),
            json!({"yewu:settings:x":{"media":"9","x":"NaN"}}),
        ] {
            config["preferences"] = value;
            assert!(import(&config.to_string(), &[]).is_err());
        }
        assert!(import(&" ".repeat(MAX_CONFIG + 1), &[]).is_err());
    }
    #[test]
    fn config_roundtrip_and_removed_queue_guard() {
        let settings = Settings {
            shared: vec!["a".into(), "a".into()],
            default: Some("a".into()),
        };
        let prefs = BTreeMap::from([("yewu:templates".into(), json!([template("40", "30")]))]);
        let backup = export(settings, prefs).unwrap();
        assert!(import(&backup, &[]).is_err());
        let config = import(&backup, &["a".into()]).unwrap();
        assert_eq!(config["settings"]["shared"], json!(["a"]));
        assert_eq!(config["preferences"]["yewu:templates"][0]["height"], "30");
    }
}
