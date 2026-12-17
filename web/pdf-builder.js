// Zero-dependency PDF 1.4 builder supporting lossless FlateDecode RGB and DCTDecode JPEG images.

const encoder = new TextEncoder();

async function zlibCompress(bytes) {
  if (typeof CompressionStream === 'undefined') return null;
  try {
    const stream = new CompressionStream('deflate');
    // Drain compressed data while writing to avoid blocking on stream backpressure.
    const compressed = new Blob([bytes]).stream().pipeThrough(stream);
    const out = await new Response(compressed).arrayBuffer();
    return new Uint8Array(out);
  } catch {
    return null;
  }
}

function mmToPt(mm) {
  return (mm * 72 / 25.4).toFixed(2);
}

/**
 * Build a multi-page PDF 1.4 document from rasterized sheet pages.
 * Each page: { widthMm, heightMm, pixelWidth, pixelHeight, rgbBytes?, jpegBytes? }.
 */
export async function buildPdf(pages) {
  if (!Array.isArray(pages) || !pages.length) {
    throw new Error('没有可生成的打印页面。');
  }

  const chunks = [];
  let byteLength = 0;
  const pushBytes = (u8) => {
    chunks.push(u8);
    byteLength += u8.length;
  };
  const pushText = (str) => pushBytes(encoder.encode(str));

  pushText('%PDF-1.4\n');
  pushBytes(new Uint8Array([0x25, 0xE2, 0xE3, 0xCF, 0xD3, 0x0A]));

  const offsets = [0]; // object 0 is always free
  const nextId = () => offsets.length;
  const startObj = (id) => {
    offsets[id] = byteLength;
    pushText(`${id} 0 obj\n`);
  };
  const endObj = () => pushText('endobj\n');

  // Reserve ID 1 for Catalog, ID 2 for Pages
  const catalogId = nextId();
  offsets.push(0);
  const pagesId = nextId();
  offsets.push(0);

  const pageIds = [];

  for (const page of pages) {
    const wPt = mmToPt(Math.max(5, page.widthMm));
    const hPt = mmToPt(Math.max(5, page.heightMm));
    const pxW = Math.max(1, Math.round(page.pixelWidth));
    const pxH = Math.max(1, Math.round(page.pixelHeight));

    let imgData = null;
    let filter = '/FlateDecode';
    if (page.rgbBytes) {
      imgData = await zlibCompress(page.rgbBytes);
    }
    if (!imgData && page.jpegBytes) {
      imgData = page.jpegBytes;
      filter = '/DCTDecode';
    }
    if (!imgData && page.rgbBytes) {
      // Uncompressed fallback is not valid under FlateDecode; require either CompressionStream or jpegBytes
      throw new Error('当前环境不支持无损压缩且缺少 JPEG 回退数据。');
    }

    const imgId = nextId();
    offsets.push(0);
    startObj(imgId);
    pushText(
      `<< /Type /XObject /Subtype /Image /Width ${pxW} /Height ${pxH} ` +
      `/ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter ${filter} /Length ${imgData.length} >>\nstream\n`
    );
    pushBytes(imgData);
    pushText('\nendstream\n');
    endObj();

    const contentStream = `q\n${wPt} 0 0 ${hPt} 0 0 cm\n/Im0 Do\nQ\n`;
    const contentBytes = encoder.encode(contentStream);
    const contentId = nextId();
    offsets.push(0);
    startObj(contentId);
    pushText(`<< /Length ${contentBytes.length} >>\nstream\n`);
    pushBytes(contentBytes);
    pushText('endstream\n');
    endObj();

    const pageId = nextId();
    offsets.push(0);
    pageIds.push(pageId);
    startObj(pageId);
    pushText(
      `<< /Type /Page /Parent ${pagesId} 0 R /MediaBox [0 0 ${wPt} ${hPt}] ` +
      `/Resources << /XObject << /Im0 ${imgId} 0 R >> >> /Contents ${contentId} 0 R >>\n`
    );
    endObj();
  }

  startObj(pagesId);
  pushText(`<< /Type /Pages /Kids [${pageIds.map((id) => `${id} 0 R`).join(' ')}] /Count ${pageIds.length} >>\n`);
  endObj();

  startObj(catalogId);
  pushText(`<< /Type /Catalog /Pages ${pagesId} 0 R >>\n`);
  endObj();

  const xrefOffset = byteLength;
  pushText(`xref\n0 ${offsets.length}\n`);
  pushText('0000000000 65535 f \n');
  for (let i = 1; i < offsets.length; i++) {
    pushText(`${String(offsets[i]).padStart(10, '0')} 00000 n \n`);
  }
  pushText(`trailer\n<< /Size ${offsets.length} /Root ${catalogId} 0 R >>\nstartxref\n${xrefOffset}\n%%EOF\n`);

  const out = new Uint8Array(byteLength);
  let pos = 0;
  for (const chunk of chunks) {
    out.set(chunk, pos);
    pos += chunk.length;
  }
  return out;
}
