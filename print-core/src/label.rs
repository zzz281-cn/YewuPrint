//! Q5 TSPL rows, shared with the browser's monochrome preview.
pub fn dots(
    rgba: &[u8],
    [w, h]: [usize; 2],
    [cols, rows]: [usize; 2],
    [left, top, width, height]: [f64; 4],
) -> Vec<u8> {
    if w == 0
        || h == 0
        || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(rgba.len())
        || cols > 832
        || rows > 1600
        || width <= 0.
        || height <= 0.
    {
        return Vec::new();
    }
    let stride = cols.div_ceil(8);
    let mut out = vec![255; stride * rows];
    // When shrinking, cover the whole pixel footprint. A thin dark stroke
    // between two dot centres should not vanish through nearest sampling.
    fn span(i: usize, start: f64, size: f64, count: usize) -> std::ops::Range<usize> {
        let center = (i as f64 + 0.5 - start) / size;
        if !(0.0..1.).contains(&center) {
            return 0..0;
        }
        let ratio = count as f64 / size;
        if ratio <= 1. {
            let p = ((center * count as f64) as usize).min(count - 1);
            return p..p + 1;
        }
        let p = ((i as f64 - start) * ratio).round() as usize;
        let end = ((i as f64 + 1. - start) * ratio).round() as usize;
        p.min(count - 1)..end.max(p + 1).min(count)
    }
    let horizontal: Vec<_> = (0..cols).map(|x| span(x, left, width, w)).collect();
    for y in 0..rows {
        let ys = span(y, top, height, h);
        if ys.is_empty() {
            continue;
        }
        for (x, xs) in horizontal.iter().enumerate() {
            if xs.is_empty() {
                continue;
            }
            let mut dark = 0u64;
            let mut peak = 0;
            for sy in ys.clone() {
                for sx in xs.clone() {
                    let i = (sy * w + sx) * 4;
                    let value = u64::from(rgba[i + 3])
                        * (25500
                            - 30 * u64::from(rgba[i])
                            - 59 * u64::from(rgba[i + 1])
                            - 11 * u64::from(rgba[i + 2]));
                    dark += value;
                    peak = peak.max(value);
                }
            }
            let mean = dark / (xs.len() * ys.len()) as u64;
            if mean >= 255 * 12750 || (peak >= 255 * 22000 && mean >= 255 * 6000) {
                out[y * stride + x / 8] &= !(0x80 >> (x % 8));
            }
        }
    }
    out
}

#[test]
fn thin_rule_alpha_and_padding() {
    let mut data = vec![255; 8 * 4];
    data[..3].fill(0);
    data[16..20].fill(0);
    assert_eq!(dots(&data, [8, 1], [2, 1], [0., 0., 2., 1.]), [0x7f]);
}
