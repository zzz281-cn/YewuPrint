//! Synchronous ABI. Each worker owns one instance. JS copies output before
//! calling another export, and refreshes memory views after allocations.
use super::*;
use std::cell::RefCell;
thread_local! {
    static INPUT: RefCell<Vec<u8>>=const{RefCell::new(Vec::new())};
    static NUMBERS: RefCell<[f64;200]>=const{RefCell::new([0.;200])};
}
#[unsafe(no_mangle)]
pub extern "C" fn reserve(n: usize) -> *mut u8 {
    if n > 36_000_000 {
        return std::ptr::null_mut();
    }
    INPUT.with_borrow_mut(|v| {
        v.resize(n, 0);
        v.as_mut_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn numbers() -> *mut f64 {
    NUMBERS.with_borrow_mut(|v| v.as_mut_ptr())
}
fn emit(values: &[f64]) -> i32 {
    NUMBERS.with_borrow_mut(|v| v[..values.len()].copy_from_slice(values));
    values.len() as i32
}
#[unsafe(no_mangle)]
pub extern "C" fn selection(total: u32) -> i32 {
    INPUT.with_borrow(|bytes| {
        let Some(pages) = std::str::from_utf8(bytes)
            .ok()
            .and_then(|s| parse_pages(s, total))
        else {
            return -1;
        };
        NUMBERS.with_borrow_mut(|v| {
            for (i, n) in pages.iter().enumerate() {
                v[i] = f64::from(*n)
            }
        });
        pages.len() as i32
    })
}
fn area() -> Area {
    NUMBERS.with_borrow(|v| Area {
        sheet: [v[0], v[1]],
        origin: [v[2], v[3]],
        size: [v[4], v[5]],
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn slot(nup: u8, i: usize) -> i32 {
    let a = area().cell(nup, i);
    emit(&[a.origin[0], a.origin[1], a.size[0], a.size[1]])
}
#[unsafe(no_mangle)]
pub extern "C" fn place(w: f64, h: f64, mode: u8, x: f64, y: f64) -> i32 {
    let a = area();
    let mode = match mode {
        1 => Scale::Actual,
        2 => Scale::Fill,
        _ => Scale::Fit,
    };
    let Some(p) = a.place([w, h], mode, [x, y]) else {
        return -1;
    };
    emit(&[
        p.scale,
        p.center[0],
        p.center[1],
        u8::from(a.overflow(p, [w, h]).iter().any(|&v| v > 0.)) as f64,
    ])
}
#[unsafe(no_mangle)]
pub extern "C" fn overflow(w: f64, h: f64, scale: f64, x: f64, y: f64) -> i32 {
    emit(&area().overflow(
        Placement {
            scale,
            center: [x, y],
        },
        [w, h],
    ))
}
#[unsafe(no_mangle)]
pub extern "C" fn label(w: f64, h: f64) -> bool {
    label_size(w, h)
}
#[unsafe(no_mangle)]
pub extern "C" fn bounds(x: f64, y: f64, w: f64, h: f64, pw: u32, ph: u32) -> i32 {
    if pw == 0 || ph == 0 {
        return -1;
    }
    let (x, w) = crop(x, w, pw);
    let (y, h) = crop(y, h, ph);
    emit(&[x, y, w, h].map(f64::from))
}

#[unsafe(no_mangle)]
pub extern "C" fn label_dots(w: usize, h: usize, cols: usize, rows: usize) -> usize {
    INPUT.with_borrow(|data| {
        NUMBERS.with_borrow(|v| {
            OUTPUT.with_borrow_mut(|out| {
                *out = label::dots(data, [w, h], [cols, rows], [v[0], v[1], v[2], v[3]]);
                out.len()
            })
        })
    })
}

fn quad() -> image::Quad {
    NUMBERS.with_borrow(|v| std::array::from_fn(|i| [v[i * 2], v[i * 2 + 1]]))
}
#[unsafe(no_mangle)]
pub extern "C" fn valid() -> bool {
    image::valid(quad())
}
#[unsafe(no_mangle)]
pub extern "C" fn projection() -> i32 {
    image::projection(quad()).map_or(-1, |v| emit(&v))
}
#[unsafe(no_mangle)]
pub extern "C" fn trim(w: u32, h: u32) -> i32 {
    INPUT.with_borrow(|data| image::trim(data, w, h).map_or(0, |a| emit(&a.map(f64::from))))
}
#[unsafe(no_mangle)]
pub extern "C" fn detect(w: usize, h: usize) -> i32 {
    INPUT.with_borrow(|data| image::detect(data, w, h).map_or(0, |q| emit(q.as_flattened())))
}
#[unsafe(no_mangle)]
pub extern "C" fn rectify(w: usize, h: usize) -> *const u8 {
    INPUT.with_borrow_mut(|data| {
        let Some((width, height, pixels)) = image::rectify(data, w, h, quad()) else {
            return std::ptr::null();
        };
        emit(&[width as f64, height as f64]);
        *data = pixels;
        data.as_ptr()
    })
}

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

thread_local! {
    static OUTPUT: RefCell<Vec<u8>>=const{RefCell::new(Vec::new())};
    static HASHES: RefCell<BTreeMap<u32,Sha256>>=const{RefCell::new(BTreeMap::new())};
}

// Keep file contents out of JSON. A handle belongs to one asynchronous reader;
// switching files while a chunk is being read must not mix their digests.
#[unsafe(no_mangle)]
pub extern "C" fn hash_start() -> u32 {
    HASHES.with_borrow_mut(|active| {
        let id = (1..=64).find(|i| !active.contains_key(i)).unwrap_or(0);
        if id != 0 {
            active.insert(id, Sha256::new());
        }
        id
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn hash_chunk(id: u32) -> bool {
    HASHES.with_borrow_mut(|active| {
        let Some(state) = active.get_mut(&id) else {
            return false;
        };
        INPUT.with_borrow(|bytes| state.update(bytes));
        true
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn hash_finish(id: u32) -> usize {
    HASHES.with_borrow_mut(|active| {
        let Some(state) = active.remove(&id) else {
            return 0;
        };
        OUTPUT.with_borrow_mut(|out| {
            *out = format!("{:x}", state.finalize()).into_bytes();
            out.len()
        })
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn output() -> *const u8 {
    OUTPUT.with_borrow(|out| out.as_ptr())
}

#[derive(serde::Deserialize)]
struct Request {
    op: String,
    data: Value,
}
fn dispatch(request: Request) -> Result<Value, String> {
    let Request { op, data } = request;
    match op.as_str() {
        "batch" => batch::dispatch(data),
        "reports" => reports::dispatch(data),
        "planning" => planning::dispatch(data),
        "media" => media::dispatch(data),
        "presets" => presets::dispatch(data),
        "probe" => probe::parse(data.as_str().ok_or("验证日志无效")?),
        "review" => probe::review(data),
        _ => Err("未知的打印操作".into()),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn run_json() -> usize {
    let parsed = INPUT.with_borrow(|buf| serde_json::from_slice::<Request>(buf));
    let response = match parsed
        .map_err(|_| "无法读取打印参数".to_owned())
        .and_then(dispatch)
    {
        Ok(value) => json!({"value":value}),
        Err(message) => json!({"error":message}),
    };
    OUTPUT.with_borrow_mut(|out| {
        out.clear();
        serde_json::to_writer(&mut *out, &response).expect("JSON value to memory");
        out.len()
    })
}
