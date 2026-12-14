use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};
use std::{
    io::{self, Cursor},
    path::Path,
};
use windows::{
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
};

pub const MAX_FILE: usize = 48 * 1024 * 1024;
pub const MAX_PAGES: u32 = 200;

pub struct Page {
    pub pixels: RgbaImage,
    pub width_mm: f64,
    pub height_mm: f64,
}

enum Source {
    Pdf {
        pdf: PdfDocument,
        _apartment: Apartment,
    },
    Image(RgbaImage),
    Raster(crate::raster::Raster),
}

pub struct Document(Source);

struct Apartment;
impl Apartment {
    fn enter() -> io::Result<Self> {
        // Windows PDF rendering runs on the dedicated blocking printer thread.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(io::Error::other)?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

impl Document {
    pub fn open(path: &Path) -> io::Result<Self> {
        let metadata = std::fs::metadata(path)?;
        if metadata.len() == 0 || metadata.len() > MAX_FILE as u64 {
            return Err(io::Error::other("文件为空或超过 48 MB。"));
        }
        let bytes = std::fs::read(path)?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> io::Result<Self> {
        if bytes.is_empty() || bytes.len() > MAX_FILE {
            return Err(io::Error::other("文件为空或超过 48 MB。"));
        }
        if bytes.starts_with(b"RaS2") {
            return Ok(Self(Source::Raster(crate::raster::Raster::open(bytes)?)));
        }
        if bytes.starts_with(b"%PDF-") {
            let apartment = Apartment::enter()?;
            let result = (|| -> windows::core::Result<PdfDocument> {
                let stream = InMemoryRandomAccessStream::new()?;
                let writer = DataWriter::CreateDataWriter(&stream)?;
                writer.WriteBytes(bytes)?;
                writer.StoreAsync()?.join()?;
                writer.DetachStream()?;
                stream.Seek(0)?;
                PdfDocument::LoadFromStreamAsync(&stream)?.join()
            })();
            let pdf =
                result.map_err(|error| io::Error::other(format!("无法打开 PDF（{error}）。")))?;
            let count = pdf.PageCount().map_err(io::Error::other)?;
            if count == 0 || count > MAX_PAGES {
                return Err(io::Error::other("PDF 须包含 1–200 页。"));
            }
            Ok(Self(Source::Pdf {
                pdf,
                _apartment: apartment,
            }))
        } else {
            let format = image::guess_format(bytes)
                .map_err(|_| io::Error::other("请选择 PDF、PNG 或 JPEG。"))?;
            if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg) {
                return Err(io::Error::other("请选择 PDF、PNG 或 JPEG。"));
            }
            Ok(Self(Source::Image(decode(bytes, format)?)))
        }
    }

    pub fn pages(&self) -> io::Result<u32> {
        match &self.0 {
            Source::Pdf { pdf, .. } => pdf.PageCount().map_err(io::Error::other),
            Source::Image(_) => Ok(1),
            Source::Raster(raster) => Ok(raster.pages()),
        }
    }

    pub fn page(&self, index: u32) -> io::Result<Page> {
        match &self.0 {
            Source::Image(image) if index == 0 => Ok(Page {
                pixels: image.clone(),
                width_mm: f64::from(image.width()) * 25.4 / 96.0,
                height_mm: f64::from(image.height()) * 25.4 / 96.0,
            }),
            Source::Image(_) => Err(io::Error::other("请求的页面超出文档范围。")),
            Source::Raster(raster) => raster.page(index),
            Source::Pdf { pdf, .. } => {
                let (bytes, width, height) = (|| -> windows::core::Result<_> {
                    let page = pdf.GetPage(index)?;
                    let size = page.Size()?;
                    let longest = f64::from(size.Width.max(size.Height)).max(1.0);
                    let multiplier = (240.0 / 96.0_f64).min(4096.0 / longest);
                    let options = PdfPageRenderOptions::new()?;
                    options.SetDestinationWidth(
                        (f64::from(size.Width) * multiplier).ceil().max(1.0) as u32,
                    )?;
                    options.SetDestinationHeight(
                        (f64::from(size.Height) * multiplier).ceil().max(1.0) as u32,
                    )?;
                    let stream = InMemoryRandomAccessStream::new()?;
                    page.RenderWithOptionsToStreamAsync(&stream, &options)?
                        .join()?;
                    stream.Seek(0)?;
                    let size_bytes = stream.Size()?.min(u64::from(u32::MAX)) as u32;
                    let reader = DataReader::CreateDataReader(&stream)?;
                    let count = reader.LoadAsync(size_bytes)?.join()?;
                    let mut bytes = vec![0; count as usize];
                    reader.ReadBytes(&mut bytes)?;
                    Ok((bytes, size.Width, size.Height))
                })()
                .map_err(io::Error::other)?;
                let format = image::guess_format(&bytes).map_err(io::Error::other)?;
                Ok(Page {
                    pixels: decode(&bytes, format)?,
                    width_mm: f64::from(width) * 25.4 / 96.0,
                    height_mm: f64::from(height) * 25.4 / 96.0,
                })
            }
        }
    }
}

fn decode(bytes: &[u8], format: ImageFormat) -> io::Result<RgbaImage> {
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(10000);
    limits.max_image_height = Some(10000);
    limits.max_alloc = Some(128 * 1024 * 1024);
    decoder.limits(limits);
    let mut source = decoder.into_decoder().map_err(io::Error::other)?;
    let orientation = source
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(source).map_err(io::Error::other)?;
    image.apply_orientation(orientation);
    Ok(image.into_rgba8())
}
