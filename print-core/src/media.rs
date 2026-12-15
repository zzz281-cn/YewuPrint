//! Driver forms and queue selection. Driver paper IDs are numeric on the wire,
//! while saved browser presets also use "default" and "custom".
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Form {
    #[serde(default)]
    pub name: String,
    #[serde(deserialize_with = "paper_id")]
    pub id: String,
    pub width: f64,
    pub height: f64,
}
fn paper_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Id {
        Named(String),
        Driver(u16),
    }
    Ok(match Id::deserialize(d)? {
        Id::Named(s) => s,
        Id::Driver(v) => v.to_string(),
    })
}
impl Form {
    pub fn is_a4(&self) -> bool {
        self.id == "9" || a4(self.width, self.height)
    }
    pub fn dimensions(&self) -> String {
        let mm = |v: f64| (v * 10.).round() / 10.;
        format!("{} × {} mm", mm(self.width), mm(self.height))
    }
    fn default_label() -> Self {
        Self {
            id: "custom".into(),
            name: "自定义标签".into(),
            width: 100.,
            height: 30.,
        }
    }
    fn profile(&self, mode: &str, detected: &str) -> &'static str {
        if self.id == "custom" {
            return "label";
        }
        if mode == "office" {
            return "office";
        }
        if mode == "label" {
            return "label";
        }
        if self.width.min(self.height) >= 145. && self.width.max(self.height) >= 200. {
            "office"
        } else if detected == "label" {
            "label"
        } else {
            "office"
        }
    }
    fn selected(
        &self,
        label: bool,
        landscape: bool,
        width: Option<f64>,
        height: Option<f64>,
    ) -> Value {
        let custom = self.id == "custom";
        let (width, height) = if custom {
            (
                width.unwrap_or(self.width).clamp(20., 104.),
                height.unwrap_or(self.height).clamp(20., 200.),
            )
        } else if !label && landscape {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        json!({"id":self.id,"name":self.name,"width":width,"height":height,"label":label,"custom":custom})
    }
}

pub fn change(previous: &Form, selected: Option<&Form>) -> String {
    let Some(next) = selected else {
        return format!("原纸张 {} 已不可用", previous.dimensions());
    };
    if previous.id == "custom" || previous.dimensions() == next.dimensions() {
        return String::new();
    }
    format!(
        "纸张从 {} 变为 {}",
        previous.dimensions(),
        next.dimensions()
    )
}
fn a4(w: f64, h: f64) -> bool {
    (w.min(h) - 210.).abs() < 2. && (w.max(h) - 297.).abs() < 2.
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Capabilities {
    width: f64,
    height: f64,
    landscape: bool,
    manual_gap: bool,
    default_paper: u16,
    papers: Vec<Form>,
}
impl Capabilities {
    fn a4_id(&self) -> Option<&str> {
        self.papers
            .iter()
            .find(|form| form.is_a4())
            .map(|form| form.id.as_str())
            .or_else(|| {
                (self.default_paper == 9 || a4(self.width, self.height)).then_some("default")
            })
    }
    fn model(&self, name: &str, office: bool) -> Value {
        let (w, h) = if self.landscape {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        let matches_name = name.contains("标签")
            || name
                .to_ascii_lowercase()
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
                .any(|word| {
                    word.starts_with("label")
                        || word.starts_with("ql-")
                        || word.contains("-label")
                        || word.contains("-ql-")
                });
        let label = !office
            && (self.manual_gap
                || matches_name
                || self.a4_id().is_none() && w.min(h) < 145. && w.max(h) < 250.);
        let default_id = self.default_paper.to_string();
        let stored = self
            .papers
            .iter()
            .find(|p| p.id == default_id && !p.name.is_empty());
        let default = Form {
            id: "default".into(),
            width: if w > 0. { w } else { 210. },
            height: if h > 0. { h } else { 297. },
            name: stored
                .map(|p| format!("按驱动默认（{}）", p.name))
                .unwrap_or_else(|| "按驱动默认".into()),
        };
        let mut forms = vec![default];
        if label {
            let at = usize::from(!self.manual_gap);
            forms.insert(at, Form::default_label());
        }
        forms.extend(self.papers.iter().cloned());
        json!({"label":label,"forms":forms,"a4":self.a4_id()})
    }
}

fn matching(forms: &[Form], width: f64, height: f64) -> Value {
    let mut best: Option<(&Form, &str, f64)> = None;
    for form in forms.iter().filter(|p| p.id != "custom") {
        for (direction, w, h) in [
            ("portrait", form.width, form.height),
            ("landscape", form.height, form.width),
        ] {
            let d = (w - width).abs().max((h - height).abs());
            if d > 2. {
                continue;
            }
            if best.is_none_or(|(old, _, distance)| {
                d < distance || d == distance && old.id == "default" && form.id != "default"
            }) {
                best = Some((form, direction, d));
            }
        }
    }
    best.map(|(form,direction,distance)|json!({"id":form.id,"direction":direction,"distance":distance})).unwrap_or(Value::Null)
}

#[derive(Deserialize)]
struct Queue {
    name: String,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Boot {
    queues: Vec<Queue>,
    driver_layout: bool,
    default: Option<String>,
    configured_default: Option<String>,
}
impl Boot {
    fn choose(
        &self,
        previous: Option<String>,
        initial: bool,
        remembered: Option<String>,
    ) -> Option<String> {
        let exists = |name: &String| self.queues.iter().any(|q| q.name == *name);
        if let Some(prior) = previous.filter(exists) {
            return Some(prior);
        }
        // Reconnecting must never move an already open document to a different queue.
        if !initial {
            return None;
        }
        let preferred = if self.driver_layout {
            &self.default
        } else {
            &self.configured_default
        };
        preferred
            .clone()
            .filter(exists)
            .or_else(|| remembered.filter(exists))
            .or_else(|| {
                (!self.driver_layout && self.queues.len() == 1).then(|| self.queues[0].name.clone())
            })
    }
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Request {
    Choose {
        boot: Boot,
        previous: Option<String>,
        initial: bool,
        remembered: Option<String>,
    },
    Model {
        caps: Capabilities,
        name: String,
        office: bool,
    },
    A4 {
        caps: Capabilities,
    },
    Match {
        forms: Vec<Form>,
        width: f64,
        height: f64,
    },
    Change {
        previous: Option<Form>,
        selected: Option<Form>,
    },
    Profile {
        selected: Option<Form>,
        mode: String,
        detected: String,
    },
    Select {
        media: Form,
        label: bool,
        landscape: bool,
        width: Option<f64>,
        height: Option<f64>,
    },
}
pub fn dispatch(data: Value) -> Result<Value, String> {
    let action: Request = serde_json::from_value(data).map_err(|_| "纸型或打印机信息无效。")?;
    Ok(match action {
        Request::Choose {
            boot,
            previous,
            initial,
            remembered,
        } => json!(boot.choose(previous, initial, remembered)),
        Request::Model { caps, name, office } => caps.model(&name, office),
        Request::A4 { caps } => json!(caps.a4_id()),
        Request::Match {
            forms,
            width,
            height,
        } => matching(&forms, width, height),
        Request::Change { previous, selected } => previous
            .map(|p| change(&p, selected.as_ref()))
            .unwrap_or_default()
            .into(),
        Request::Profile {
            selected,
            mode,
            detected,
        } => match selected {
            Some(p) => p.profile(&mode, &detected).into(),
            None if mode == "label" || mode == "office" => mode.into(),
            None => detected.into(),
        },
        Request::Select {
            media,
            label,
            landscape,
            width,
            height,
        } => media.selected(label, landscape, width, height),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn office() -> Capabilities {
        serde_json::from_value(
            json!({"width":297,"height":210,"landscape":true,"default_paper":9,
            "papers":[{"id":9,"width":210,"height":297,"name":"A4"}]}),
        )
        .unwrap()
    }
    #[test]
    fn a4_and_rotated_defaults_agree() {
        let caps = office();
        assert_eq!(caps.a4_id(), Some("9"));
        let model = caps.model("Office", false);
        assert_eq!(model["forms"][0]["width"], 210.);
        assert_eq!(model["forms"][1]["id"], "9");
        let forms: Vec<Form> = serde_json::from_value(model["forms"].clone()).unwrap();
        let chosen = matching(&forms, 297., 210.);
        assert_eq!(chosen["id"], "9");
        assert_eq!(chosen["direction"], "landscape");
    }
    #[test]
    fn custom_label_is_preferred_only_on_the_q5() {
        let mut caps = office();
        caps.manual_gap = true;
        let auto = caps.model("前台", false);
        assert_eq!(auto["forms"][0]["id"], "custom");
        assert_eq!(caps.model("前台", true)["label"], false);
        caps.manual_gap = false;
        let label = caps.model("Brother QL-800", false);
        assert_eq!(label["forms"][1]["id"], "custom");
        assert_eq!(caps.model("Unlabeled", false)["label"], false);
    }
    #[test]
    fn form_changes_are_reported_at_display_precision() {
        let form = &office().papers[0];
        let mut other = form.clone();
        other.width += 0.0001;
        assert!(change(form, Some(&other)).is_empty());
        other.height = 200.;
        assert!(change(form, Some(&other)).contains("210 × 200 mm"));
        assert!(change(form, None).contains("不可用"));
    }
    #[test]
    fn custom_media_keeps_roll_direction_and_clamps_dimensions() {
        let label = Form::default_label();
        assert_eq!(label.profile("office", "office"), "label");
        let selected = label.selected(true, true, Some(120.), Some(10.));
        assert_eq!(selected["width"], 104.);
        assert_eq!(selected["height"], 20.);
        assert_eq!(label.selected(true, false, None, None)["width"], 100.);
    }
}
