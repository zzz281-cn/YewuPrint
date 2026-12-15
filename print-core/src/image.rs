//! RGBA kernels. The browser supplies canvas pixels, the service supplies decoded pages.
pub fn trim(data: &[u8], w: u32, h: u32) -> Option<[u32; 4]> {
    if w == 0
        || h == 0
        || u64::from(w) * u64::from(h) != data.len() as u64 / 4
        || !data.len().is_multiple_of(4)
    {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (y, row) in data.chunks_exact(4 * w as usize).enumerate() {
        for (x, p) in row.chunks_exact(4).enumerate() {
            if p[3] > 16 && p[..3].iter().any(|&v| v < 246) {
                x0 = x0.min(x as u32);
                y0 = y0.min(y as u32);
                x1 = x1.max(x as u32 + 1);
                y1 = y1.max(y as u32 + 1);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let pad = w.min(h).div_ceil(100);
    let x = x0.saturating_sub(pad);
    let y = y0.saturating_sub(pad);
    Some([x, y, (x1 + pad).min(w) - x, (y1 + pad).min(h) - y])
}

pub type Point = [f64; 2];
pub type Quad = [Point; 4];
fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
pub fn valid(q: Quad) -> bool {
    (0..4).all(|i| {
        let [x, y] = q[i];
        let [a, b] = q[(i + 1) % 4];
        let [c, d] = q[(i + 2) % 4];
        (0.0..=1.).contains(&x)
            && (0.0..=1.).contains(&y)
            && (a - x) * (d - y) - (b - y) * (c - x) > 0.006
    })
}

// Otsu threshold, then take extreme points of the largest bright component.
pub fn detect(data: &[u8], w: usize, h: usize) -> Option<Quad> {
    if !(2..=1024).contains(&w) || !(2..=1024).contains(&h) || data.len() != 4 * w * h {
        return None;
    }
    let mut hist = [0u32; 256];
    let mut total = 0.;
    let mut gray = Vec::with_capacity(w * h);
    for p in data.chunks_exact(4) {
        let g = (77 * p[0] as usize + 150 * p[1] as usize + 29 * p[2] as usize) >> 8;
        hist[g] += 1;
        total += g as f64;
        gray.push(g as u8);
    }
    let (mut best, mut cut, mut n, mut sum) = (0., 0, 0., 0.);
    for (i, &v) in hist.iter().enumerate().take(255) {
        n += f64::from(v);
        sum += i as f64 * f64::from(v);
        let m = gray.len() as f64 - n;
        if n == 0. || m == 0. {
            continue;
        }
        let score = n * m * (sum / n - (total - sum) / m).powi(2);
        if score > best {
            cut = i as u8;
            best = score
        }
    }
    if best == 0. {
        return None;
    }
    let mut largest = 0;
    let mut corners = [[0.; 2]; 4];
    let mut queue = Vec::new();
    for start in 0..gray.len() {
        if gray[start] <= cut {
            continue;
        }
        queue.clear();
        queue.push(start);
        gray[start] = 0;
        let mut scores = [f64::INFINITY; 4];
        let mut q = [[0.; 2]; 4];
        let mut k = 0;
        while k < queue.len() {
            let j = queue[k];
            k += 1;
            let (x, y) = (j % w, j / w);
            let mut add = |a: usize| {
                if gray[a] > cut {
                    gray[a] = 0;
                    queue.push(a)
                }
            };
            if x > 0 {
                add(j - 1)
            }
            if x + 1 < w {
                add(j + 1)
            }
            if y > 0 {
                add(j - w)
            }
            if y + 1 < h {
                add(j + w)
            }
            let (u, v) = (x as f64 / (w - 1) as f64, y as f64 / (h - 1) as f64);
            for (i, s) in [u + v, v - u, -u - v, u - v].into_iter().enumerate() {
                if s < scores[i] {
                    scores[i] = s;
                    q[i] = [u, v];
                }
            }
        }
        if queue.len() > largest {
            largest = queue.len();
            corners = q;
        }
    }
    let full = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    (largest * 100 >= w * h * 13
        && valid(corners)
        && corners
            .iter()
            .zip(full)
            .any(|(&a, b)| distance(a, b) >= 0.012))
    .then_some(corners)
}

pub fn projection([[x0, y0], [x1, y1], [x2, y2], [x3, y3]]: Quad) -> Option<[f64; 8]> {
    let (ax, bx, cx) = (x1 - x2, x3 - x2, x0 - x1 + x2 - x3);
    let (ay, by, cy) = (y1 - y2, y3 - y2, y0 - y1 + y2 - y3);
    let den = ax * by - bx * ay;
    if !den.is_finite() || den.abs() < 1e-12 {
        return None;
    }
    let (g, h) = ((cx * by - bx * cy) / den, (ax * cy - cx * ay) / den);
    Some([
        x1 - x0 + g * x1,
        x3 - x0 + h * x3,
        x0,
        y1 - y0 + g * y1,
        y3 - y0 + h * y3,
        y0,
        g,
        h,
    ])
}
pub fn rectify(data: &[u8], w: usize, h: usize, q: Quad) -> Option<(usize, usize, Vec<u8>)> {
    if !valid(q) || !(2..=3000).contains(&w) || !(2..=3000).contains(&h) || data.len() != 4 * w * h
    {
        return None;
    }
    let p = q.map(|[x, y]| [x * (w - 1) as f64, y * (h - 1) as f64]);
    let width = distance(p[0], p[1]).max(distance(p[3], p[2])).round() as usize + 1;
    let height = distance(p[0], p[3]).max(distance(p[1], p[2])).round() as usize + 1;
    if width < 2 || height < 2 || width * height > 18_000_000 {
        return None;
    }
    let [a, b, c, d, e, f, g, k] = projection(p)?;
    let mut out = vec![255; 4 * width * height];
    for (y, row) in out.chunks_exact_mut(4 * width).enumerate() {
        let t = y as f64 / (height - 1) as f64;
        for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
            let s = x as f64 / (width - 1) as f64;
            let z = g * s + k * t + 1.;
            let u = ((a * s + b * t + c) / z).clamp(0., (w - 1) as f64);
            let v = ((d * s + e * t + f) / z).clamp(0., (h - 1) as f64);
            let (i, j) = ((u as usize).min(w - 2), (v as usize).min(h - 2));
            let (dx, dy) = (u - i as f64, v - j as f64);
            let index = 4 * (j * w + i);
            for (m, value) in pixel.iter_mut().take(3).enumerate() {
                let mix =
                    |pos: usize| f64::from(data[pos]) * (1. - dx) + f64::from(data[pos + 4]) * dx;
                *value = ((1. - dy) * mix(index + m) + dy * mix(index + m + 4 * w))
                    .round_ties_even() as u8;
            }
        }
    }
    Some((width, height, out))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_and_invalid_input() {
        let full = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        let data: Vec<_> = (0..96).map(|i| if i % 4 == 3 { 255 } else { i }).collect();
        assert_eq!(rectify(&data, 6, 4, full).unwrap().2, data);
        assert!(rectify(&data, 1, 4, full).is_none());
        assert!(rectify(&data, 6, 4, [[0.; 2]; 4]).is_none());
        assert!(detect(&data, 6, 5).is_none());
    }
}
