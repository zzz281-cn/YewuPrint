//! Pure measurements shared by the browser and the Windows renderer.
//! All geometry is in millimetres, relative to the physical sheet.
pub mod batch;
pub mod image;
pub mod label;
pub mod media;
pub mod options;
pub mod planning;
pub mod presets;
pub mod probe;
pub mod reports;
#[cfg(target_arch = "wasm32")]
mod wasm;

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scale {
    #[default]
    Fit,
    Actual,
    Fill,
}
#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub sheet: [f64; 2],
    pub origin: [f64; 2],
    pub size: [f64; 2],
}
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    pub scale: f64,
    pub center: [f64; 2],
}
impl Area {
    pub fn full(size: [f64; 2]) -> Self {
        Self {
            sheet: size,
            origin: [0.; 2],
            size,
        }
    }
    pub fn cell(self, nup: u8, slot: usize) -> Self {
        let [w, h] = self.size;
        let (cols, rows) = match nup {
            4 => (2, 2),
            2 if w > h => (2, 1),
            2 => (1, 2),
            _ => (1, 1),
        };
        let size = [w / cols as f64, h / rows as f64];
        let origin = [
            self.origin[0] + (slot % cols) as f64 * size[0],
            self.origin[1] + (slot / cols) as f64 * size[1],
        ];
        Self {
            origin,
            size,
            ..self
        }
    }
    pub fn place(self, content: [f64; 2], mode: Scale, offset: [f64; 2]) -> Option<Placement> {
        if self
            .sheet
            .into_iter()
            .chain(self.size)
            .chain(content)
            .any(|v| !v.is_finite() || v <= 0.)
        {
            return None;
        }
        let x = self.size[0] / content[0];
        let y = self.size[1] / content[1];
        let scale = match mode {
            Scale::Fit => x.min(y),
            Scale::Fill => x.max(y),
            Scale::Actual => 1.,
        };
        let center = std::array::from_fn(|i| {
            let midpoint = if mode == Scale::Actual {
                self.sheet[i] / 2.
            } else {
                self.origin[i] + self.size[i] / 2.
            };
            midpoint + offset[i]
        });
        (center.iter().all(|v| v.is_finite()) && scale.is_finite() && scale > 0.)
            .then_some(Placement { scale, center })
    }
    pub fn overflow(self, p: Placement, content: [f64; 2]) -> [f64; 4] {
        std::array::from_fn(|edge| {
            let axis = edge % 2;
            let pos = p.center[axis] - self.origin[axis];
            let free = if edge < 2 { pos } else { self.size[axis] - pos };
            let extra = content[axis] * p.scale / 2. - free;
            if extra > 0.05 {
                (extra * 10. - 1e-7).ceil() / 10.
            } else {
                0.
            }
        })
    }
}

pub fn angle(rotation: u16, auto: bool, area: [f64; 2], page: [f64; 2]) -> u16 {
    if auto && (area[0] - area[1]) * (page[0] - page[1]) < 0. {
        (rotation + 90) % 360
    } else {
        rotation
    }
}
pub fn label_size(w: f64, h: f64) -> bool {
    (20.0..=104.).contains(&w) && (20.0..=200.).contains(&h)
}
pub fn counts(pages: u32, nup: u8, copies: u16, duplex: bool) -> [u32; 3] {
    let sides = pages.div_ceil(u32::from(nup.max(1)));
    [pages, sides, sides.div_ceil(if duplex { 2 } else { 1 })].map(|v| v * u32::from(copies))
}
pub fn crop(start: f64, length: f64, pixels: u32) -> (u32, u32) {
    let a = ((start * f64::from(pixels)).round() as u32).min(pixels - 1);
    let b = (((start + length) * f64::from(pixels)).round() as u32).clamp(a + 1, pixels);
    (a, b - a)
}
pub fn valid_selection(pages: &[u32], total: u32) -> bool {
    pages.len() <= 200
        && pages.iter().all(|&n| n > 0 && n <= total)
        && pages.windows(2).all(|p| p[0] < p[1])
}
pub fn parse_pages(range: &str, total: u32) -> Option<Vec<u32>> {
    if range.trim().is_empty() {
        return Some(Vec::new());
    }
    if !(1..=200).contains(&total) {
        return None;
    }
    let mut included = [false; 200];
    let parse = |s: &str| -> Option<u32> {
        let v = s.trim();
        if !v.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        v.parse().ok()
    };
    for part in range.split([',', '，']) {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        let (a, b) = (parse(first)?, parse(last)?);
        if a == 0 || b > total || a > b {
            return None;
        }
        included[a as usize - 1..b as usize].fill(true);
    }
    let out: Vec<_> = (1..=total).filter(|&n| included[n as usize - 1]).collect();
    valid_selection(&out, total).then_some(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sheet_coordinates() {
        let area = Area {
            sheet: [210., 297.],
            origin: [3., 2.],
            size: [204., 291.],
        };
        assert_eq!(area.cell(2, 1).origin, [3., 147.5]);
        assert_eq!(area.cell(4, 3).size, [102., 145.5]);
        let p = area.place(area.sheet, Scale::Fit, [0.; 2]).unwrap();
        assert_eq!(p.center, [105., 147.5]);
        assert_eq!(area.overflow(p, area.sheet), [0.; 4]);
        let actual = area.place(area.sheet, Scale::Actual, [0.; 2]).unwrap();
        assert_eq!(area.overflow(actual, area.sheet), [3., 2., 3., 4.]);
        assert_eq!(counts(5, 2, 3, true), [15, 9, 6]);
        assert_eq!(angle(270, true, [100., 200.], [200., 100.]), 0);
    }
    #[test]
    fn dimensions() {
        assert!(!label_size(19.9, 30.));
        assert!(label_size(20., 20.));
        assert!(label_size(104., 200.));
        assert!(!label_size(104., 200.1));
        assert_eq!(crop(0.99, 0.01, 5), (4, 1));
    }
    #[test]
    fn selections() {
        assert_eq!(parse_pages("3-4， 1,3", 4).unwrap(), vec![1, 3, 4]);
        for bad in ["3-2", "0", "1,", "2-5", "+2", "4--4"] {
            assert!(parse_pages(bad, 4).is_none());
        }
        assert!(!valid_selection(&[1, 1], 2));
    }
}
