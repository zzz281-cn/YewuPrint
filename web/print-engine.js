import { buildPdf } from './pdf-builder.js';

export const MARGIN_PRESETS = {
  default: { label: '驱动默认', top: 0, right: 0, bottom: 0, left: 0 },
  none: { label: '无边距', top: 0, right: 0, bottom: 0, left: 0 },
  narrow: { label: '窄 (6 mm)', top: 6, right: 6, bottom: 6, left: 6 },
  normal: { label: '标准 (12.7 mm)', top: 12.7, right: 12.7, bottom: 12.7, left: 12.7 },
};

export function defaultAdvancedState() {
  return {
    rangeMode: 'all', // 'all' | 'current' | 'custom' | 'view'
    parity: 'all', // 'all' | 'odd' | 'even'
    reverse: false,
    printMode: 'size', // 'size' | 'nup' | 'booklet'
    scaleMode: 'fit', // 'fit' | 'actual' | 'shrink' | 'fill' | 'custom'
    customScale: 100,
    nupCount: 2, // 2 | 4 | 6 | 9
    nupOrder: 'row', // 'row' | 'col'
    nupBorder: false,
    bookletSubset: 'both', // 'both' | 'front' | 'back'
    bookletBinding: 'left', // 'left' | 'right'
    orientationMode: 'portrait', // 'auto' | 'portrait' | 'landscape'
    marginPreset: 'default', // 'default' | 'none' | 'narrow' | 'normal' | 'custom'
    margins: { top: 0, right: 0, bottom: 0, left: 0 },
    autoCenter: true,
    hideBg: false,
    grayscale: false,
    smartSharpen: false,
    lowResEnhance: false,
    asImage: false,
    watermark: {
      enabled: false,
      text: '内部资料',
      size: 32,
      opacity: 0.16,
      angle: -35,
      layout: 'tile', // 'tile' | 'center'
    },
    header: {
      enabled: false,
      text: '',
      align: 'center', // 'left' | 'center' | 'right'
      size: 10,
    },
    pageNum: {
      enabled: false,
      format: 'slash', // 'num' | 'slash' | 'zh'
      pos: 'bottom-center', // 'bottom-center' | 'bottom-right' | 'bottom-left' | 'top-center' | 'top-right'
      size: 10,
    },
    split: {
      enabled: false,
      rows: 1,
      cols: 1,
      overlapMm: 0,
    },
  };
}

export function resolvePageIndices(totalPages, { rangeMode = 'all', rangeText = '', currentPage = 1, parity = 'all', reverse = false }, parseRangeFn) {
  const total = Math.max(1, Math.floor(totalPages || 1));
  const cur = Math.min(total, Math.max(1, Math.floor(currentPage || 1)));
  let list;
  if (rangeMode === 'current' || rangeMode === 'view') {
    list = [cur];
  } else if (rangeMode === 'custom' && rangeText && rangeText.trim()) {
    list = parseRangeFn ? parseRangeFn(rangeText, total) : Array.from({ length: total }, (_, i) => i + 1);
  } else {
    list = Array.from({ length: total }, (_, i) => i + 1);
  }
  if (parity === 'odd') list = list.filter((n) => n % 2 === 1);
  else if (parity === 'even') list = list.filter((n) => n % 2 === 0);
  if (reverse) list = [...list].reverse();
  return list;
}

export function buildBookletSheets(pageIndices, { subset = 'both', binding = 'left' } = {}) {
  if (!pageIndices.length) return [];
  const total = Math.max(4, Math.ceil(pageIndices.length / 4) * 4);
  const padded = pageIndices.slice();
  while (padded.length < total) padded.push(null);

  const sheets = [];
  const pairs = total / 4;
  for (let k = 0; k < pairs; k++) {
    const frontOuter = padded[total - 1 - 2 * k];
    const frontInner = padded[2 * k];
    const backInner = padded[2 * k + 1];
    const backOuter = padded[total - 2 - 2 * k];

    const frontSlots = binding === 'right' ? [frontInner, frontOuter] : [frontOuter, frontInner];
    const backSlots = binding === 'right' ? [backOuter, backInner] : [backInner, backOuter];

    if (subset === 'both' || subset === 'front') {
      sheets.push({ kind: 'booklet', side: 'front', cols: 2, rows: 1, slots: frontSlots });
    }
    if (subset === 'both' || subset === 'back') {
      sheets.push({ kind: 'booklet', side: 'back', cols: 2, rows: 1, slots: backSlots });
    }
  }
  return sheets;
}

export function nupGrid(nup, landscape = false) {
  const count = Number(nup) || 1;
  if (count <= 1) return { cols: 1, rows: 1 };
  if (count === 2) return landscape ? { cols: 2, rows: 1 } : { cols: 1, rows: 2 };
  if (count === 4) return { cols: 2, rows: 2 };
  if (count === 6) return landscape ? { cols: 3, rows: 2 } : { cols: 2, rows: 3 };
  return { cols: 3, rows: 3 };
}

export function buildNupSheets(pageIndices, nup = 2, order = 'row', landscape = false) {
  if (!pageIndices.length) return [];
  const count = [1, 2, 4, 6, 9].includes(Number(nup)) ? Number(nup) : 2;
  const { cols, rows } = nupGrid(count, landscape);
  const perSheet = cols * rows;
  const sheets = [];
  for (let i = 0; i < pageIndices.length; i += perSheet) {
    const chunk = pageIndices.slice(i, i + perSheet);
    const slots = new Array(perSheet).fill(null);
    if (order === 'col') {
      for (let idx = 0; idx < chunk.length; idx++) {
        const col = Math.floor(idx / rows);
        const row = idx % rows;
        slots[row * cols + col] = chunk[idx];
      }
    } else {
      for (let idx = 0; idx < chunk.length; idx++) {
        slots[idx] = chunk[idx];
      }
    }
    sheets.push({ kind: 'nup', cols, rows, slots });
  }
  return sheets;
}

export function buildSplitSheets(pageIndices, { rows = 1, cols = 1, overlapMm = 0 } = {}) {
  const r = Math.max(1, Math.min(4, Math.floor(rows || 1)));
  const c = Math.max(1, Math.min(4, Math.floor(cols || 1)));
  const overlap = Math.max(0, Math.min(30, Number(overlapMm) || 0));
  const sheets = [];
  for (const page of pageIndices) {
    for (let tr = 0; tr < r; tr++) {
      for (let tc = 0; tc < c; tc++) {
        sheets.push({
          kind: 'split',
          cols: 1,
          rows: 1,
          slots: [page],
          tileRow: tr,
          tileCol: tc,
          tileRows: r,
          tileCols: c,
          overlapMm: overlap,
        });
      }
    }
  }
  return sheets;
}

export function buildOutputSheets(pageIndices, state, paperLandscape = false) {
  if (!pageIndices.length) return [];
  if (state.split?.enabled && ((state.split.rows || 1) > 1 || (state.split.cols || 1) > 1)) {
    return buildSplitSheets(pageIndices, state.split);
  }
  if (state.printMode === 'booklet') {
    return buildBookletSheets(pageIndices, {
      subset: state.bookletSubset,
      binding: state.bookletBinding,
    });
  }
  if (state.printMode === 'nup') {
    return buildNupSheets(pageIndices, state.nupCount, state.nupOrder, paperLandscape);
  }
  return pageIndices.map((p) => ({ kind: 'size', cols: 1, rows: 1, slots: [p] }));
}

export function applyMargins(paper, state) {
  const preset = state?.marginPreset || 'default';
  if (preset === 'default') {
    const left = paper.left ?? 0;
    const top = paper.top ?? 0;
    const pw = paper.printable_width ?? paper.width;
    const ph = paper.printable_height ?? paper.height;
    return { x: left, y: top, w: Math.max(5, pw), h: Math.max(5, ph) };
  }
  const src = preset === 'custom' ? (state.margins || {}) : (MARGIN_PRESETS[preset] || MARGIN_PRESETS.none);
  const mLeft = Math.max(0, Math.min(paper.width * 0.4, Number(src.left) || 0));
  const mRight = Math.max(0, Math.min(paper.width * 0.4, Number(src.right) || 0));
  const mTop = Math.max(0, Math.min(paper.height * 0.4, Number(src.top) || 0));
  const mBottom = Math.max(0, Math.min(paper.height * 0.4, Number(src.bottom) || 0));
  const x = mLeft;
  const y = mTop;
  const w = Math.max(5, paper.width - mLeft - mRight);
  const h = Math.max(5, paper.height - mTop - mBottom);
  return { x, y, w, h };
}

export function computePlacement(contentW, contentH, box, { scaleMode = 'fit', customScale = 100, autoCenter = true, offsetX = 0, offsetY = 0 } = {}) {
  const cw = Math.max(0.1, contentW);
  const ch = Math.max(0.1, contentH);
  let scale;
  if (scaleMode === 'actual') {
    scale = 1;
  } else if (scaleMode === 'shrink') {
    scale = Math.min(1, box.w / cw, box.h / ch);
  } else if (scaleMode === 'fill') {
    scale = Math.max(box.w / cw, box.h / ch);
  } else if (scaleMode === 'custom') {
    scale = Math.min(4, Math.max(0.1, (Number(customScale) || 100) / 100));
  } else {
    scale = Math.min(box.w / cw, box.h / ch);
  }

  const drawW = cw * scale;
  const drawH = ch * scale;
  const ox = Number(offsetX) || 0;
  const oy = Number(offsetY) || 0;
  const cx = autoCenter ? box.x + box.w / 2 + ox : box.x + drawW / 2 + ox;
  const cy = autoCenter ? box.y + box.h / 2 + oy : box.y + drawH / 2 + oy;

  const left = cx - drawW / 2;
  const top = cy - drawH / 2;
  const right = cx + drawW / 2;
  const bottom = cy + drawH / 2;
  const roundEdge = (v) => (v > 0.15 ? Number(v.toFixed(1)) : 0);
  const edges = [
    roundEdge(box.x - left),
    roundEdge(box.y - top),
    roundEdge(right - (box.x + box.w)),
    roundEdge(bottom - (box.y + box.h)),
  ];

  return { cx, cy, scale, drawW, drawH, edges };
}

export function needsClientComposite(state, { viewCrop = null, isLabel = false } = {}) {
  if (!state) return false;
  if (viewCrop || state.rangeMode === 'view') return true;
  if (state.parity !== 'all' || state.reverse) return true;
  if (state.printMode === 'booklet') return true;
  if (state.printMode === 'nup') {
    if (isLabel || Number(state.nupCount) > 4 || state.nupOrder === 'col' || state.nupBorder) return true;
  }
  if (state.scaleMode === 'shrink' || state.scaleMode === 'custom') return true;
  if (state.marginPreset && state.marginPreset !== 'default') return true;
  if (state.autoCenter === false) return true;
  if (state.hideBg || state.grayscale || state.smartSharpen || state.lowResEnhance || state.asImage) return true;
  if (state.watermark?.enabled || state.header?.enabled || state.pageNum?.enabled) return true;
  if (state.split?.enabled && ((state.split.rows || 1) > 1 || (state.split.cols || 1) > 1)) return true;
  return false;
}

export function countAdvancedActive(state) {
  let n = 0;
  if (state.smartSharpen) n++;
  if (state.lowResEnhance) n++;
  if (state.asImage) n++;
  return n;
}

export function countOverlayActive(state) {
  let n = 0;
  if (state.watermark?.enabled) n++;
  if (state.header?.enabled) n++;
  if (state.pageNum?.enabled) n++;
  if (state.split?.enabled && ((state.split.rows || 1) > 1 || (state.split.cols || 1) > 1)) n++;
  return n;
}

export function formatPageNumber(index, total, format) {
  const num = index + 1;
  if (format === 'num') return String(num);
  if (format === 'zh') return `第 ${num} 页 / 共 ${total} 页`;
  return `${num} / ${total}`;
}

export function processPagePixels(canvas, { grayscale = false, hideBg = false, smartSharpen = false, lowResEnhance = false } = {}) {
  if (!grayscale && !hideBg && !smartSharpen && !lowResEnhance) return canvas;
  const w = canvas.width;
  const h = canvas.height;
  if (w < 1 || h < 1) return canvas;
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  const img = ctx.getImageData(0, 0, w, h);
  const data = img.data;

  if (hideBg) {
    for (let i = 0; i < data.length; i += 4) {
      const r = data[i], g = data[i + 1], b = data[i + 2];
      const max = Math.max(r, g, b);
      const min = Math.min(r, g, b);
      const lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
      if (lum >= 216 && max - min <= 34) {
        data[i] = data[i + 1] = data[i + 2] = 255;
      }
    }
  }

  if (smartSharpen || lowResEnhance) {
    const src = new Uint8ClampedArray(data);
    const amount = lowResEnhance ? 1.15 : 0.65;
    for (let y = 1; y < h - 1; y++) {
      const row = y * w;
      for (let x = 1; x < w - 1; x++) {
        const idx = (row + x) * 4;
        for (let c = 0; c < 3; c++) {
          const center = src[idx + c];
          const avg = (
            src[idx - 4 + c] + src[idx + 4 + c] +
            src[idx - w * 4 + c] + src[idx + w * 4 + c]
          ) * 0.25;
          let v = center + (center - avg) * amount;
          if (lowResEnhance) {
            if (v < 96) v *= 0.62;
            else if (v > 210) v = 255;
          }
          data[idx + c] = v < 0 ? 0 : v > 255 ? 255 : v;
        }
      }
    }
  }

  if (grayscale) {
    for (let i = 0; i < data.length; i += 4) {
      const lum = Math.round(0.2126 * data[i] + 0.7152 * data[i + 1] + 0.0722 * data[i + 2]);
      data[i] = data[i + 1] = data[i + 2] = lum;
    }
  }

  ctx.putImageData(img, 0, 0);
  return canvas;
}

export function drawOverlays(ctx, paper, sheetIndex, totalSheets, state, { showMarginGuides = false, area = null, sheetKind = 'size' } = {}) {
  const pxPerMm = 1; // ctx is already scaled to mm coordinates
  void pxPerMm;

  if (showMarginGuides && area && state.marginPreset && state.marginPreset !== 'default') {
    ctx.save();
    ctx.strokeStyle = 'rgba(0, 113, 227, 0.45)';
    ctx.lineWidth = Math.max(0.25, Math.min(paper.width, paper.height) * 0.0022);
    ctx.setLineDash([2, 2]);
    ctx.strokeRect(area.x, area.y, area.w, area.h);
    ctx.restore();
  }

  if (showMarginGuides && sheetKind === 'booklet') {
    ctx.save();
    ctx.strokeStyle = 'rgba(17, 17, 20, 0.25)';
    ctx.lineWidth = Math.max(0.25, paper.width * 0.002);
    ctx.setLineDash([2.5, 2.5]);
    ctx.beginPath();
    ctx.moveTo(paper.width / 2, 0);
    ctx.lineTo(paper.width / 2, paper.height);
    ctx.stroke();
    ctx.restore();
  }

  if (state.watermark?.enabled && state.watermark.text?.trim()) {
    const wm = state.watermark;
    const text = wm.text.trim();
    const fontSizeMm = Math.max(3, (Number(wm.size) || 32) * 0.3528);
    const opacity = Math.min(0.85, Math.max(0.05, Number(wm.opacity) || 0.16));
    const rad = ((Number(wm.angle) || -35) * Math.PI) / 180;
    ctx.save();
    ctx.fillStyle = `rgba(0, 0, 0, ${opacity})`;
    ctx.font = `600 ${fontSizeMm}px system-ui, "Microsoft YaHei", sans-serif`;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    if (wm.layout === 'center') {
      ctx.translate(paper.width / 2, paper.height / 2);
      ctx.rotate(rad);
      ctx.fillText(text, 0, 0);
    } else {
      const stepX = Math.max(fontSizeMm * 3.8, ctx.measureText(text).width + fontSizeMm * 1.6);
      const stepY = Math.max(fontSizeMm * 3.2, fontSizeMm * 3.5);
      const diag = Math.hypot(paper.width, paper.height);
      ctx.translate(paper.width / 2, paper.height / 2);
      ctx.rotate(rad);
      for (let y = -diag / 2; y <= diag / 2; y += stepY) {
        for (let x = -diag / 2; x <= diag / 2; x += stepX) {
          ctx.fillText(text, x, y);
        }
      }
    }
    ctx.restore();
  }

  if (state.header?.enabled && state.header.text?.trim()) {
    const h = state.header;
    const fontSizeMm = Math.max(2, (Number(h.size) || 10) * 0.3528);
    const padX = Math.max(4, (area?.x ?? 6));
    const y = Math.max(fontSizeMm + 1.5, Math.min(paper.height * 0.18, (area?.y ?? 6) * 0.55 + fontSizeMm * 0.45));
    ctx.save();
    ctx.fillStyle = '#333338';
    ctx.font = `400 ${fontSizeMm}px system-ui, "Microsoft YaHei", sans-serif`;
    ctx.textBaseline = 'middle';
    if (h.align === 'left') {
      ctx.textAlign = 'left';
      ctx.fillText(h.text.trim(), padX, y);
    } else if (h.align === 'right') {
      ctx.textAlign = 'right';
      ctx.fillText(h.text.trim(), paper.width - padX, y);
    } else {
      ctx.textAlign = 'center';
      ctx.fillText(h.text.trim(), paper.width / 2, y);
    }
    ctx.restore();
  }

  if (state.pageNum?.enabled) {
    const pn = state.pageNum;
    const label = formatPageNumber(sheetIndex, totalSheets, pn.format);
    const fontSizeMm = Math.max(2, (Number(pn.size) || 10) * 0.3528);
    const padX = Math.max(5, area?.x ?? 6);
    const isTop = pn.pos?.startsWith('top');
    const y = isTop
      ? Math.max(fontSizeMm + 1.5, (area?.y ?? 6) * 0.55 + fontSizeMm * 0.45)
      : paper.height - Math.max(fontSizeMm + 1.5, 4.5);
    ctx.save();
    ctx.fillStyle = '#333338';
    ctx.font = `400 ${fontSizeMm}px system-ui, "Microsoft YaHei", sans-serif`;
    ctx.textBaseline = 'middle';
    if (pn.pos?.endsWith('left')) {
      ctx.textAlign = 'left';
      ctx.fillText(label, padX, y);
    } else if (pn.pos?.endsWith('right')) {
      ctx.textAlign = 'right';
      ctx.fillText(label, paper.width - padX, y);
    } else {
      ctx.textAlign = 'center';
      ctx.fillText(label, paper.width / 2, y);
    }
    ctx.restore();
  }
}

function makeTempCanvas(w, h) {
  const c = document.createElement('canvas');
  c.width = Math.max(1, Math.round(w));
  c.height = Math.max(1, Math.round(h));
  return c;
}

export async function renderSheetToCanvas({
  doc,
  sheetSpec,
  sheetIndex,
  totalSheets,
  paper,
  state,
  pixelWidth,
  pixelHeight,
  rotation = 0,
  autoRotate = false,
  offsetX = 0,
  offsetY = 0,
  processSource,
  inspectFn,
  showGuides = false,
}) {
  const frame = makeTempCanvas(pixelWidth, pixelHeight);
  const ctx = frame.getContext('2d');
  ctx.fillStyle = '#ffffff';
  ctx.fillRect(0, 0, frame.width, frame.height);
  ctx.scale(frame.width / paper.width, frame.height / paper.height);

  const area = applyMargins(paper, state);
  const cols = sheetSpec.cols || 1;
  const rows = sheetSpec.rows || 1;
  const gapMm = cols > 1 || rows > 1 ? 2.5 : 0;
  const cellW = Math.max(2, (area.w - gapMm * (cols - 1)) / cols);
  const cellH = Math.max(2, (area.h - gapMm * (rows - 1)) / rows);
  const maxEdges = [0, 0, 0, 0];

  for (let slot = 0; slot < sheetSpec.slots.length; slot++) {
    const pageNum = sheetSpec.slots[slot];
    if (pageNum == null) continue;
    let content = await doc.page(pageNum);
    if (processSource) content = processSource(content, pageNum);

    // Handle split / poster tile cropping
    if (sheetSpec.kind === 'split') {
      const tr = sheetSpec.tileRow;
      const tc = sheetSpec.tileCol;
      const tRows = sheetSpec.tileRows;
      const tCols = sheetSpec.tileCols;
      const ov = sheetSpec.overlapMm || 0;
      const ovX = content.width > 0 ? Math.min(0.25, ov / content.width) : 0;
      const ovY = content.height > 0 ? Math.min(0.25, ov / content.height) : 0;
      const stepX = 1 / tCols;
      const stepY = 1 / tRows;
      const sx = Math.max(0, tc * stepX - (tc > 0 ? ovX / 2 : 0));
      const sy = Math.max(0, tr * stepY - (tr > 0 ? ovY / 2 : 0));
      const ex = Math.min(1, (tc + 1) * stepX + (tc < tCols - 1 ? ovX / 2 : 0));
      const ey = Math.min(1, (tr + 1) * stepY + (tr < tRows - 1 ? ovY / 2 : 0));
      const bw = content.bitmap.width;
      const bh = content.bitmap.height;
      const cx0 = Math.floor(sx * bw);
      const cy0 = Math.floor(sy * bh);
      const cw = Math.max(1, Math.round((ex - sx) * bw));
      const ch = Math.max(1, Math.round((ey - sy) * bh));
      const tile = makeTempCanvas(cw, ch);
      tile.getContext('2d').drawImage(content.bitmap, cx0, cy0, cw, ch, 0, 0, cw, ch);
      content = {
        bitmap: tile,
        width: content.width * (ex - sx),
        height: content.height * (ey - sy),
      };
    }

    // Apply pixel enhancements on a copy of the page bitmap
    if (state.grayscale || state.hideBg || state.smartSharpen || state.lowResEnhance) {
      const bmp = content.bitmap;
      const bw = bmp.naturalWidth || bmp.width;
      const bh = bmp.naturalHeight || bmp.height;
      const work = makeTempCanvas(bw, bh);
      const wCtx = work.getContext('2d', { willReadFrequently: true });
      wCtx.fillStyle = '#ffffff';
      wCtx.fillRect(0, 0, bw, bh);
      wCtx.drawImage(bmp, 0, 0, bw, bh);
      processPagePixels(work, state);
      content = { ...content, bitmap: work };
    }

    const col = slot % cols;
    const row = Math.floor(slot / cols);
    const box = {
      x: area.x + col * (cellW + gapMm),
      y: area.y + row * (cellH + gapMm),
      w: cellW,
      h: cellH,
    };

    let pageRot = Number(rotation) || 0;
    if (autoRotate) {
      const contentLand = content.width > content.height;
      const boxLand = box.w > box.h;
      if (contentLand !== boxLand) pageRot = (pageRot + 90) % 360;
    }

    const rotatedW = pageRot === 90 || pageRot === 270 ? content.height : content.width;
    const rotatedH = pageRot === 90 || pageRot === 270 ? content.width : content.height;

    let placement;
    const isStandardOfficeInspect =
      inspectFn &&
      sheetSpec.kind === 'size' &&
      state.marginPreset === 'default' &&
      state.autoCenter !== false &&
      (state.scaleMode === 'fit' || state.scaleMode === 'actual' || state.scaleMode === 'fill');

    if (isStandardOfficeInspect) {
      const res = inspectFn(content, slot);
      pageRot = res.rotation;
      placement = {
        cx: res.box.cx,
        cy: res.box.cy,
        scale: res.box.scale,
        edges: res.edges,
      };
    } else {
      placement = computePlacement(rotatedW, rotatedH, box, {
        scaleMode: sheetSpec.kind === 'size' ? state.scaleMode : 'fit',
        customScale: state.customScale,
        autoCenter: sheetSpec.kind === 'size' ? state.autoCenter : true,
        offsetX: sheetSpec.kind === 'size' ? offsetX : 0,
        offsetY: sheetSpec.kind === 'size' ? offsetY : 0,
      });
    }

    placement.edges.forEach((v, i) => {
      maxEdges[i] = Math.max(maxEdges[i], v);
    });

    ctx.save();
    ctx.beginPath();
    ctx.rect(box.x, box.y, box.w, box.h);
    ctx.clip();
    ctx.translate(placement.cx, placement.cy);
    ctx.rotate((pageRot * Math.PI) / 180);
    ctx.scale(placement.scale, placement.scale);
    ctx.drawImage(content.bitmap, -content.width / 2, -content.height / 2, content.width, content.height);
    ctx.restore();

    if (state.nupBorder && (cols > 1 || rows > 1)) {
      ctx.save();
      ctx.strokeStyle = 'rgba(0, 0, 0, 0.28)';
      ctx.lineWidth = Math.max(0.2, Math.min(paper.width, paper.height) * 0.0018);
      ctx.strokeRect(box.x, box.y, box.w, box.h);
      ctx.restore();
    }
  }

  drawOverlays(ctx, paper, sheetIndex, totalSheets, state, {
    showMarginGuides: showGuides,
    area,
    sheetKind: sheetSpec.kind,
  });

  return { canvas: frame, edges: maxEdges };
}

export async function exportCompositePdf({
  doc,
  sheets,
  paper,
  state,
  isLabel = false,
  rotation = 0,
  autoRotate = false,
  offsetX = 0,
  offsetY = 0,
  processSource,
  onProgress,
}) {
  const targetDpi = isLabel ? 203.2 : 240;
  const rawW = Math.round((paper.width / 25.4) * targetDpi);
  const rawH = Math.round((paper.height / 25.4) * targetDpi);
  const cap = Math.min(1, 3400 / Math.max(1, rawW, rawH));
  const pxW = Math.max(1, Math.round(rawW * cap));
  const pxH = Math.max(1, Math.round(rawH * cap));

  const pdfPages = [];
  for (let i = 0; i < sheets.length; i++) {
    if (onProgress) onProgress(i + 1, sheets.length);
    const { canvas } = await renderSheetToCanvas({
      doc,
      sheetSpec: sheets[i],
      sheetIndex: i,
      totalSheets: sheets.length,
      paper,
      state,
      pixelWidth: pxW,
      pixelHeight: pxH,
      rotation,
      autoRotate,
      offsetX,
      offsetY,
      processSource,
      showGuides: false,
    });

    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    const rgba = ctx.getImageData(0, 0, pxW, pxH).data;
    const rgb = new Uint8Array(pxW * pxH * 3);
    for (let s = 0, d = 0; s < rgba.length; s += 4, d += 3) {
      rgb[d] = rgba[s];
      rgb[d + 1] = rgba[s + 1];
      rgb[d + 2] = rgba[s + 2];
    }

    let jpegBytes;
    if (typeof CompressionStream === 'undefined') {
      const blob = await new Promise((resolve) => canvas.toBlob(resolve, 'image/jpeg', 0.94));
      if (blob) jpegBytes = new Uint8Array(await blob.arrayBuffer());
    }

    pdfPages.push({
      widthMm: paper.width,
      heightMm: paper.height,
      pixelWidth: pxW,
      pixelHeight: pxH,
      rgbBytes: rgb,
      jpegBytes,
    });
  }

  return buildPdf(pdfPages);
}
