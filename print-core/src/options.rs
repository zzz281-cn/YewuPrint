//! Wire options and validation shared by the browser and Windows service.
use crate::Scale;
use serde::{Deserialize, Serialize};
use std::io;
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Options {
    pub pages: Vec<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collate: Option<bool>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub page_copies: std::collections::BTreeMap<u32, u16>,
    pub nup: u8,
    pub auto_rotate: bool,
    pub trim: bool,
    pub trial: bool,
    pub crop: Option<[f64; 4]>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub page_crops: std::collections::BTreeMap<u32, [f64; 4]>,
    pub paper: Option<u16>,
    pub landscape: Option<bool>,
    pub color: Option<bool>,
    pub duplex: Option<bool>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub rotation: u16,
    pub scaling: Scale,
    pub gap: Option<f64>,
    pub offset_x: f64,
    pub offset_y: f64,
}

impl Options {
    pub fn for_page(&self, index: u32) -> Self {
        let mut page = self.clone();
        page.crop = self.page_crops.get(&(index + 1)).copied().or(self.crop);
        page
    }

    pub fn indices(&self, count: u32) -> io::Result<Vec<u32>> {
        if self.pages.is_empty() {
            return Ok((0..count).collect());
        }
        if !crate::valid_selection(&self.pages, count) {
            return Err(io::Error::other("页码超出范围或重复。"));
        }
        Ok(self.pages.iter().map(|n| n - 1).collect())
    }
    pub fn repetitions(&self, index: u32) -> u16 {
        self.page_copies.get(&(index + 1)).copied().unwrap_or(1)
    }
    pub fn output_indices(&self, count: u32) -> io::Result<Vec<u32>> {
        Ok(self
            .indices(count)?
            .into_iter()
            .flat_map(|n| std::iter::repeat_n(n, self.repetitions(n) as usize))
            .collect())
    }
    pub fn validate(&self, _queue: &str) -> io::Result<()> {
        if !crate::valid_selection(&self.pages, 200) {
            return Err(io::Error::other("页码超出范围或重复。"));
        }
        if self
            .page_copies
            .iter()
            .any(|(page, n)| !(1..=200).contains(page) || !(1..=99).contains(n))
        {
            return Err(io::Error::other("逐页份数必须为 1 到 99。"));
        }
        if self.page_crops.keys().any(|n| !(1..=200).contains(n))
            || self
                .crop
                .iter()
                .chain(self.page_crops.values())
                .any(|&[x, y, w, h]| {
                    !(x >= 0.
                        && y >= 0.
                        && w >= 0.01
                        && h >= 0.01
                        && x + w <= 1.000001
                        && y + h <= 1.000001)
                })
        {
            return Err(io::Error::other("裁剪区域超出页面。"));
        }
        if !matches!(self.nup, 0 | 1 | 2 | 4)
            || (self.nup > 1 && (!matches!(self.scaling, Scale::Fit) || self.width.is_some()))
        {
            return Err(io::Error::other(
                "合并排版仅支持办公纸张、适应纸张和每面 2 或 4 页。",
            ));
        }
        if !matches!(self.rotation, 0 | 90 | 180 | 270)
            || !matches!((self.width, self.height), (None, None) | (Some(_), Some(_)))
            || [self.width, self.height]
                .into_iter()
                .flatten()
                .any(|x| !(12.0..=420.0).contains(&x))
        {
            return Err(io::Error::other("纸张尺寸或内容旋转无效。"));
        }
        if [self.offset_x, self.offset_y]
            .iter()
            .any(|mm| !(-50.0..=50.0).contains(mm))
        {
            return Err(io::Error::other("位置偏移必须在 −50 到 50 mm 之间。"));
        }
        if let Some(gap) = self.gap {
            if self.width.is_none() {
                return Err(io::Error::other("手动间隙仅适用于汉印 Q5 的自定义标签。"));
            }
            if !(0.0..=25.4).contains(&gap) {
                return Err(io::Error::other("标签间隙必须在 0 到 25.4 mm 之间。"));
            }
        }
        Ok(())
    }
}

impl Options {
    pub fn validate_submission(&self, queue: &str, copies: u16) -> io::Result<()> {
        self.validate(queue)?;
        if !self.page_copies.is_empty() && (copies != 1 || self.trial) {
            return Err(io::Error::other("逐页份数不能叠加整份打印或试打。"));
        }
        if !(1..=99).contains(&copies) {
            return Err(io::Error::other("打印份数必须在 1 到 99 之间。"));
        }
        if self.trial && (copies != 1 || self.pages.len() != 1 || self.nup > 1) {
            return Err(io::Error::other("试打仅允许一页一份。"));
        }
        Ok(())
    }
    pub fn validate_q5(&self, width: f64, height: f64) -> io::Result<()> {
        if !crate::label_size(width, height)
            || self.duplex == Some(true)
            || self.color == Some(true)
        {
            return Err(io::Error::other(
                "Q5 自定义标签支持宽 20–104 mm、长 20–200 mm 的黑白单面打印。",
            ));
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trial_contract_is_checked_by_both_ends() {
        let mut options = Options {
            trial: true,
            pages: vec![3],
            nup: 1,
            ..Default::default()
        };
        assert!(options.validate_submission("Office", 1).is_ok());
        assert!(options.validate_submission("Office", 2).is_err());
        options.pages.clear();
        assert!(options.validate_submission("Office", 1).is_err());
        options.pages = vec![1, 3];
        assert!(options.validate_submission("Office", 1).is_err());
    }
    #[test]
    fn generic_media_and_q5_have_distinct_limits() {
        let options = Options {
            width: Some(15.),
            height: Some(40.),
            ..Default::default()
        };
        assert!(options.validate("Office").is_ok());
        assert!(options.validate_q5(15., 40.).is_err());
        assert!(options.validate_q5(104., 200.).is_ok());
        let duplex = Options {
            duplex: Some(true),
            ..options
        };
        assert!(duplex.validate_q5(100., 30.).is_err());
    }
}

#[test]
fn scoped_crop_uses_original_one_based_page_numbers() {
    let mut opts = Options::default();
    opts.page_crops.insert(2, [0.1, 0.2, 0.7, 0.6]);
    assert_eq!(opts.for_page(0).crop, None);
    assert_eq!(opts.for_page(1).crop, Some([0.1, 0.2, 0.7, 0.6]));
    assert!(opts.validate_submission("Office", 1).is_ok());
    opts.page_crops.insert(3, [0.9, 0.0, 0.5, 1.0]);
    assert!(opts.validate_submission("Office", 1).is_err());
}

#[test]
fn individual_page_counts() {
    let mut o = Options::default();
    o.page_copies.extend([(1, 5), (2, 2), (3, 3)]);
    assert_eq!(o.output_indices(3).unwrap(), [0, 0, 0, 0, 0, 1, 1, 2, 2, 2]);
    o.pages = vec![1, 3];
    assert_eq!(o.output_indices(3).unwrap(), [0, 0, 0, 0, 0, 2, 2, 2]);
    assert!(o.validate_submission("office", 2).is_err());
    o.page_copies.insert(1, 100);
    assert!(o.validate_submission("office", 1).is_err());
}
