use crate::document::{MAX_PAGES, Page};
use image::RgbaImage;
use std::io;

const HEADER: usize = 1796;

pub struct Raster {
    bytes: Vec<u8>,
    offsets: Vec<usize>,
}

impl Raster {
    pub fn open(bytes: &[u8]) -> io::Result<Self> {
        if !bytes.starts_with(b"RaS2") {
            return Err(invalid());
        }
        let mut tail = &bytes[4..];
        let mut offsets = Vec::new();
        while !tail.is_empty() {
            if offsets.len() == MAX_PAGES as usize {
                return Err(invalid());
            }
            offsets.push(bytes.len() - tail.len());
            scan(&mut tail, false)?;
        }
        if offsets.is_empty() {
            return Err(invalid());
        }
        Ok(Self {
            bytes: bytes.to_vec(),
            offsets,
        })
    }

    pub fn pages(&self) -> u32 {
        self.offsets.len() as u32
    }

    pub fn page(&self, index: u32) -> io::Result<Page> {
        let offset = *self.offsets.get(index as usize).ok_or_else(invalid)?;
        scan(&mut &self.bytes[offset..], true)?.ok_or_else(invalid)
    }
}

fn scan(input: &mut &[u8], decode: bool) -> io::Result<Option<Page>> {
    let header = take(input, HEADER)?;
    let field = |offset: usize| u32::from_be_bytes(header[offset..offset + 4].try_into().unwrap());
    let (width, height) = (field(372), field(376));
    let (dpi_x, dpi_y) = (field(276), field(280));
    let stride = field(392) as usize;
    let channels = match (field(384), field(388), field(400)) {
        (8, 8, 18) => 1,
        (8, 24, 19) => 3,
        _ => return Err(invalid()),
    };
    if !(1..=10000).contains(&width)
        || !(1..=10000).contains(&height)
        || width as u64 * height as u64 > 24_000_000
        || !(72..=2400).contains(&dpi_x)
        || !(72..=2400).contains(&dpi_y)
        || field(396) != 0
        || stride != width as usize * channels
    {
        return Err(invalid());
    }
    let mut image = decode.then(|| Vec::with_capacity(width as usize * height as usize * 4));
    let mut row = Vec::with_capacity(if decode { stride } else { 0 });
    let mut total = 0;
    while total < height {
        let repeat = u32::from(take(input, 1)?[0]) + 1;
        if total + repeat > height {
            return Err(invalid());
        }
        let mut written = 0;
        row.clear();
        while written < width as usize {
            let code = take(input, 1)?[0] as usize;
            if code == 128 {
                if decode {
                    row.resize(stride, 255);
                }
                break;
            }
            let literal = code > 128;
            let count = if literal { 257 - code } else { code + 1 };
            if count > width as usize - written {
                return Err(invalid());
            }
            let colors = take(input, if literal { count * channels } else { channels })?;
            if decode {
                if literal {
                    row.extend_from_slice(colors);
                } else {
                    for _ in 0..count {
                        row.extend_from_slice(colors);
                    }
                }
            }
            written += count;
        }
        if let Some(output) = &mut image {
            for _ in 0..repeat {
                for pixel in row.chunks_exact(channels) {
                    let color = if channels == 1 {
                        [pixel[0], pixel[0], pixel[0], 255]
                    } else {
                        [pixel[0], pixel[1], pixel[2], 255]
                    };
                    output.extend_from_slice(&color);
                }
            }
        }
        total += repeat;
    }
    image
        .map(|bytes| {
            Ok(Page {
                pixels: RgbaImage::from_raw(width, height, bytes).ok_or_else(invalid)?,
                width_mm: f64::from(width) * 25.4 / f64::from(dpi_x),
                height_mm: f64::from(height) * 25.4 / f64::from(dpi_y),
            })
        })
        .transpose()
}

fn take<'a>(input: &mut &'a [u8], count: usize) -> io::Result<&'a [u8]> {
    let (read, rest) = input.split_at_checked(count).ok_or_else(invalid)?;
    *input = rest;
    Ok(read)
}

fn invalid() -> io::Error {
    io::Error::other("PWG Raster 数据无效或使用了当前不支持的像素格式。")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_repeated_and_literal_color_runs() {
        let mut file = b"RaS2".to_vec();
        let mut header = vec![0; HEADER];
        for (offset, value) in [
            (276, 300u32),
            (280, 300),
            (372, 2),
            (376, 2),
            (384, 8),
            (388, 24),
            (392, 6),
            (400, 19),
        ] {
            header[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
        }
        file.extend(header);
        file.extend([1, 255, 255, 0, 0, 0, 0, 255]);
        let page = Raster::open(&file).unwrap().page(0).unwrap();
        assert_eq!(page.pixels.get_pixel(0, 1).0, [255, 0, 0, 255]);
        assert_eq!(page.pixels.get_pixel(1, 0).0, [0, 0, 255, 255]);
        assert!(Raster::open(&file[..file.len() - 1]).is_err());
    }
}
