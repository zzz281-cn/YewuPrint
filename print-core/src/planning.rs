//! Pure workbench decisions. File objects stay in JS and are addressed by
//! index. A trial, a retry of one file and an ordinary batch share validation.
use crate::{Area, angle, counts, options::Options, parse_pages};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Default, Deserialize)]
#[serde(default)]
struct Document {
    name: String,
    pages: u32,
    range: String,
    copies: Option<u16>,
    crop: Option<[f64; 4]>,
    skip: bool,
}
impl Document {
    fn selected(&self) -> Result<Vec<u32>, String> {
        if !(1..=200).contains(&self.pages) {
            return Err("文档应包含 1 到 200 页。".into());
        }
        if self.copies.is_some_and(|v| !(1..=99).contains(&v)) {
            return Err("每个文件允许 1 至 99 份。".into());
        }
        parse_pages(&self.range, self.pages)
            .ok_or_else(|| format!("请输入 1 到 {} 之间的页码，例如 1,3-5", self.pages))
    }
    fn groups(&self, nup: u8) -> Result<Vec<Vec<u32>>, String> {
        validate_nup(nup)?;
        let mut pages = self.selected()?;
        if pages.is_empty() {
            pages.extend(1..=self.pages)
        }
        Ok(pages.chunks(nup as usize).map(<[u32]>::to_vec).collect())
    }
    fn shortcut(&self, mode: &str, current: u32, nup: u8) -> Result<String, String> {
        let pages = match mode {
            "all" => return Ok(String::new()),
            "current" => self
                .groups(nup)
                .ok()
                .and_then(|sides| sides.into_iter().find(|s| s.contains(&current)))
                .unwrap_or_else(|| vec![current]),
            "even" if self.pages == 1 => return Err("当前文件没有偶数页。".into()),
            "even" | "odd" if (1..=200).contains(&self.pages) => (1..=self.pages)
                .filter(|n| n % 2 == u32::from(mode == "odd"))
                .collect(),
            _ => return Err("无法选择页码。".into()),
        };
        Ok(pages
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(","))
    }
}
fn validate_nup(nup: u8) -> Result<(), String> {
    if matches!(nup, 1 | 2 | 4) {
        Ok(())
    } else {
        Err("每面只能选择 1、2 或 4 页。".into())
    }
}
#[derive(Serialize, Default, Debug)]
struct Estimate {
    pages: u32,
    sides: u32,
    low: u32,
    high: u32,
    skipped: usize,
}
fn estimate(
    items: &[Document],
    copies: u16,
    nup: u8,
    duplex: Option<bool>,
) -> Result<Estimate, String> {
    validate_nup(nup)?;
    if !(1..=99).contains(&copies) || items.len() > 20 {
        return Err("请核对文件数量和打印份数。".into());
    }
    let mut total = Estimate::default();
    for doc in items {
        if doc.skip {
            total.skipped += 1;
            continue;
        }
        let pages = doc.selected()?;
        let n = if pages.is_empty() {
            doc.pages
        } else {
            pages.len() as u32
        };
        let [pages, sides, two_sided] = counts(n, nup, doc.copies.unwrap_or(copies), true);
        total.pages += pages;
        total.sides += sides;
        total.low += if duplex == Some(false) {
            sides
        } else {
            two_sided
        };
        total.high += if duplex == Some(true) {
            two_sided
        } else {
            sides
        };
    }
    Ok(total)
}

#[derive(Deserialize)]
struct Paper {
    width: f64,
    height: f64,
    #[serde(default)]
    id: String,
    #[serde(default)]
    label: bool,
    #[serde(default)]
    left: f64,
    #[serde(default)]
    top: f64,
    printable_width: Option<f64>,
    printable_height: Option<f64>,
}
impl Paper {
    fn area(&self) -> Area {
        Area {
            sheet: [self.width, self.height],
            origin: [self.left, self.top],
            size: [
                self.printable_width.unwrap_or(self.width),
                self.printable_height.unwrap_or(self.height),
            ],
        }
    }
    fn options(&self, ui: &Value) -> Result<Options, String> {
        let custom = self.id == "custom";
        let flag = |key: &str| match ui[key].as_str() {
            Some("true") => Ok(Some(true)),
            Some("false") => Ok(Some(false)),
            None | Some("") => Ok(None),
            _ => Err("色彩或单双面设置无效。"),
        };
        let paper = if !self.id.is_empty() && self.id.bytes().all(|b| b.is_ascii_digit()) {
            Some(self.id.parse::<u16>().map_err(|_| "纸型编号无效。")?)
        } else {
            None
        };
        Ok(Options {
            paper,
            landscape: (!self.label).then_some(ui["orientation"] == "landscape"),
            color: flag("color")?,
            duplex: flag("duplex")?,
            width: custom.then_some(self.width),
            height: custom.then_some(self.height),
            ..Options::default()
        })
    }
    fn layout_query(&self, ui: &Value) -> Result<Value, String> {
        let model = self.options(ui)?;
        let mut fields = json!({"paper":model.paper,"landscape":model.landscape,"color":model.color,
            "duplex":model.duplex,"width":model.width,"height":model.height});
        fields.as_object_mut().unwrap().retain(|_, v| !v.is_null());
        Ok(fields)
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrintRequest {
    printer: String,
    paper: Paper,
    ui: Value,
    geometry: Options,
    gap: Option<f64>,
    copies: u16,
    items: Vec<Document>,
    current: Option<usize>,
    only: bool,
    trial: bool,
    page_selection: bool,
}
impl PrintRequest {
    fn options(&self) -> Result<Options, String> {
        let mut o = self.paper.options(&self.ui)?;
        let g = &self.geometry;
        o.trial = self.trial;
        o.nup = if self.trial || self.paper.label {
            1
        } else {
            g.nup
        };
        validate_nup(o.nup)?;
        o.rotation = if self.paper.label { g.rotation } else { 0 };
        o.scaling = g.scaling;
        o.trim = g.trim;
        o.auto_rotate = g.auto_rotate;
        o.offset_x = g.offset_x;
        o.offset_y = g.offset_y;
        o.gap = self.gap;
        if self.paper.id == "custom" {
            if !self.paper.label || !crate::label_size(self.paper.width, self.paper.height) {
                return Err("自定义标签的尺寸或排版模式无效。".into());
            }
            if o.gap.is_some() {
                o.validate_q5(self.paper.width, self.paper.height)
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(o)
    }
    fn build(self) -> Result<Value, String> {
        if self.printer.is_empty() {
            return Err("请选择打印机。".into());
        }
        if !(1..=20).contains(&self.items.len()) {
            return Err("每批请选择 1 到 20 个文件。".into());
        }
        let mut options = self.options()?;
        let copies = if self.trial { 1 } else { self.copies };
        let mut documents = Vec::new();
        let mut confirm = None;
        for (index, item) in self.items.iter().enumerate() {
            let mut pages = item.selected()?;
            if !self.page_selection && (!pages.is_empty() || self.trial) {
                return Err("请先将主机服务更新至 v1.0.0。".into());
            }
            if (self.trial || self.only) && self.current != Some(index) {
                continue;
            }
            let item_copies = if self.trial { None } else { item.copies };
            if self.trial {
                let page = pages.first().copied().unwrap_or(1);
                pages = vec![page];
                confirm = Some(format!(
                    "试打「{}」第 {page} 页 · {} · 1 份？正式打印仍包含此页。",
                    item.name, self.printer
                ));
            }
            options.pages = pages;
            options.crop = item.crop;
            options
                .validate_submission(&self.printer, item_copies.unwrap_or(copies))
                .map_err(|e| e.to_string())?;
            documents.push(
                json!({"index":index,"pages":options.pages,"copies":item_copies,"crop":item.crop}),
            );
        }
        if documents.is_empty() {
            return Err("当前文件已变更，请重新选择。".into());
        }
        // Pages and crop belong to a single document, not the whole batch.
        let mut base = json!(options);
        let fields = base.as_object_mut().unwrap();
        fields.remove("pages");
        fields.remove("crop");
        Ok(json!({"documents":documents,"confirm":confirm,
            "settings":{"printer":self.printer,"ui":self.ui,"copies":copies,"options":base}}))
    }
}

fn inspect(
    paper: &Paper,
    content: [f64; 2],
    options: Options,
    slot: usize,
    pdf: bool,
) -> Result<Value, String> {
    let nup = options.nup.max(1);
    validate_nup(nup)?;
    if slot >= nup as usize {
        return Err("页面排版位置无效。".into());
    }
    let area = paper.area().cell(nup, slot);
    let rotation = angle(options.rotation, options.auto_rotate, area.size, content);
    let [w, h] = content;
    let size = if rotation.is_multiple_of(180) {
        content
    } else {
        [h, w]
    };
    let placement = area
        .place(size, options.scaling, [options.offset_x, options.offset_y])
        .ok_or("纸张尺寸或可打印范围无效。")?;
    let edges = area.overflow(placement, size);
    let clipped = edges.iter().any(|&d| d > 0.);
    let mismatch = pdf
        && !options.trim
        && nup == 1
        && ((size[0] - paper.width).abs() > 2. || (size[1] - paper.height).abs() > 2.);
    Ok(
        json!({"rotation":rotation,"box":{"scale":placement.scale,"cx":placement.center[0],"cy":placement.center[1],"cropped":clipped},
        "edges":edges,"mismatch":mismatch}),
    )
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Action {
    Groups {
        item: Document,
        nup: u8,
    },
    Estimate {
        items: Vec<Document>,
        copies: u16,
        nup: u8,
        duplex: Option<bool>,
    },
    Shortcut {
        item: Document,
        mode: String,
        current: u32,
        nup: u8,
    },
    Validate {
        items: Vec<Document>,
    },
    Layout {
        paper: Paper,
        ui: Value,
    },
    Submit {
        request: Box<PrintRequest>,
    },
    Inspect {
        paper: Paper,
        content: [f64; 2],
        options: Options,
        slot: usize,
        pdf: bool,
    },
}
pub fn dispatch(data: Value) -> Result<Value, String> {
    let action = serde_json::from_value(data).map_err(|_| "请检查打印范围、份数和纸张尺寸。")?;
    match action {
        Action::Groups { item, nup } => Ok(json!(item.groups(nup)?)),
        Action::Estimate {
            items,
            copies,
            nup,
            duplex,
        } => Ok(json!(estimate(&items, copies, nup, duplex)?)),
        Action::Shortcut {
            item,
            mode,
            current,
            nup,
        } => Ok(item.shortcut(&mode, current, nup)?.into()),
        Action::Validate { items } => {
            for item in items {
                item.selected()?;
            }
            Ok(true.into())
        }
        Action::Layout { paper, ui } => paper.layout_query(&ui),
        Action::Submit { request } => request.build(),
        Action::Inspect {
            paper,
            content,
            options,
            slot,
            pdf,
        } => inspect(&paper, content, options, slot, pdf),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> Value {
        json!({"kind":"submit","request":{"printer":"A","ui":{"orientation":"landscape","color":"","duplex":"true"},
            "paper":{"id":"9","width":297,"height":210},"geometry":{"nup":2,"rotation":90,"scaling":"fit"},
            "items":[{"name":"one","pages":2},{"name":"two","pages":9,"range":"3-5","copies":7}],
            "copies":4,"only":false,"current":1,"trial":false,"pageSelection":true}})
    }
    #[test]
    fn trial_is_one_page_and_does_not_inherit_per_file_copies() {
        let mut input = request();
        input["request"]["trial"] = true.into();
        let plan = dispatch(input).unwrap();
        assert_eq!(plan["documents"].as_array().unwrap().len(), 1);
        assert_eq!(plan["documents"][0]["pages"], json!([3]));
        assert_eq!(plan["documents"][0]["copies"], Value::Null);
        assert_eq!(plan["settings"]["copies"], 1);
        assert_eq!(plan["settings"]["options"]["nup"], 1);
        assert_eq!(plan["settings"]["options"]["rotation"], 0);
    }
    #[test]
    fn full_batch_separates_per_file_options() {
        let plan = dispatch(request()).unwrap();
        let options = &plan["settings"]["options"];
        assert!(options.get("pages").is_none());
        assert_eq!(options["paper"], 9);
        assert_eq!(options["duplex"], true);
        assert_eq!(options["landscape"], true);
        assert_eq!(plan["documents"][1]["copies"], 7);
        assert_eq!(plan["documents"][1]["pages"], json!([3, 4, 5]));
    }
    #[test]
    fn single_retry_never_falls_back_to_all_files() {
        let mut q = request();
        q["request"]["only"] = true.into();
        q["request"]["current"] = json!(9);
        assert!(dispatch(q).is_err());
    }
    #[test]
    fn q5_never_sends_an_office_preset_or_an_invalid_gap() {
        let mut data = request();
        let r = &mut data["request"];
        r["paper"] = json!({"id":"custom","label":true,"width":100,"height":30});
        r["gap"] = json!(2);
        assert!(dispatch(data.clone()).is_err());
        data["request"]["ui"]["duplex"] = json!("");
        let plan = dispatch(data.clone()).unwrap();
        let o = &plan["settings"]["options"];
        assert_eq!(o["rotation"], 90);
        assert_eq!(o["nup"], 1);
        assert!(o["landscape"].is_null());
        data["request"]["gap"] = json!(26);
        assert!(dispatch(data).is_err());
    }
    #[test]
    fn shortcuts_use_original_page_numbers() {
        let doc = Document {
            pages: 7,
            range: "1,3,5-7".into(),
            ..Default::default()
        };
        assert_eq!(doc.shortcut("current", 5, 2).unwrap(), "5,6");
        assert_eq!(doc.shortcut("even", 5, 2).unwrap(), "2,4,6");
        assert_eq!(doc.shortcut("odd", 5, 2).unwrap(), "1,3,5,7");
        assert!(doc.groups(0).is_err());
    }
}
