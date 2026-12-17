import { test } from 'node:test';
import assert from 'node:assert/strict';
import { buildPdf } from './pdf-builder.js';
import {
  defaultAdvancedState,
  resolvePageIndices,
  buildBookletSheets,
  buildNupSheets,
  buildSplitSheets,
  buildOutputSheets,
  applyMargins,
  computePlacement,
  needsClientComposite,
} from './print-engine.js';

test('resolvePageIndices handles current, parity, and reverse order', () => {
  assert.deepEqual(
    resolvePageIndices(6, { rangeMode: 'all', parity: 'odd', reverse: true }),
    [5, 3, 1]
  );
  assert.deepEqual(
    resolvePageIndices(6, { rangeMode: 'all', parity: 'even', reverse: false }),
    [2, 4, 6]
  );
  assert.deepEqual(
    resolvePageIndices(6, { rangeMode: 'current', currentPage: 4, parity: 'all', reverse: true }),
    [4]
  );
});

test('buildBookletSheets pads to multiples of 4 and respects binding & subset', () => {
  const sheets = buildBookletSheets([1, 2, 3, 4, 5], { subset: 'both', binding: 'left' });
  assert.equal(sheets.length, 4); // 8 pages = 2 sheets * 2 sides
  assert.deepEqual(sheets[0].slots, [null, 1]); // back cover (8=null), front cover (1)
  assert.deepEqual(sheets[1].slots, [2, null]); // page 2, page 7 (null)
  assert.deepEqual(sheets[2].slots, [null, 3]); // page 6 (null), page 3
  assert.deepEqual(sheets[3].slots, [4, 5]); // middle spread

  const fronts = buildBookletSheets([1, 2, 3, 4], { subset: 'front', binding: 'right' });
  assert.equal(fronts.length, 1);
  assert.deepEqual(fronts[0].slots, [1, 4]);
});

test('buildNupSheets supports 6-up and 9-up with row and column order', () => {
  const row6 = buildNupSheets([1, 2, 3, 4, 5, 6], 6, 'row', false);
  assert.equal(row6.length, 1);
  assert.equal(row6[0].cols, 2);
  assert.equal(row6[0].rows, 3);
  assert.deepEqual(row6[0].slots, [1, 2, 3, 4, 5, 6]);

  const col6 = buildNupSheets([1, 2, 3, 4, 5, 6], 6, 'col', false);
  assert.deepEqual(col6[0].slots, [1, 4, 2, 5, 3, 6]);

  const nine = buildNupSheets([1, 2, 3, 4, 5, 6, 7, 8, 9, 10], 9, 'row', false);
  assert.equal(nine.length, 2);
  assert.equal(nine[0].cols, 3);
  assert.equal(nine[1].slots[0], 10);
});

test('buildSplitSheets expands each page into rows * cols tiles', () => {
  const state = defaultAdvancedState();
  state.split = { enabled: true, rows: 2, cols: 2, overlapMm: 5 };
  const out = buildOutputSheets([2, 4], state, false);
  assert.equal(out.length, 8);
  assert.deepEqual(
    { row: out[3].tileRow, col: out[3].tileCol, page: out[3].slots[0] },
    { row: 1, col: 1, page: 2 }
  );
});

test('applyMargins and computePlacement calculate shrink, custom %, and top-left align', () => {
  const paper = { width: 210, height: 297, left: 3, top: 3, printable_width: 204, printable_height: 291 };
  const state = defaultAdvancedState();
  state.marginPreset = 'narrow';
  const box = applyMargins(paper, state);
  assert.deepEqual(box, { x: 6, y: 6, w: 198, h: 285 });

  // shrink does NOT upscale smaller content
  const small = computePlacement(50, 50, box, { scaleMode: 'shrink', autoCenter: true });
  assert.equal(small.scale, 1);
  assert.equal(small.cx, 6 + 198 / 2);

  // shrink DOES downscale oversized content
  const big = computePlacement(396, 200, box, { scaleMode: 'shrink', autoCenter: false });
  assert.equal(big.scale, 0.5);
  assert.equal(big.cx, 6 + (396 * 0.5) / 2);
  assert.equal(big.cy, 6 + (200 * 0.5) / 2);

  // custom scale 80%
  const custom = computePlacement(100, 100, box, { scaleMode: 'custom', customScale: 80, autoCenter: true });
  assert.equal(custom.scale, 0.8);
});

test('needsClientComposite stays false for baseline defaults and true when advanced features enabled', () => {
  const base = defaultAdvancedState();
  assert.equal(needsClientComposite(base), false);

  const withWatermark = defaultAdvancedState();
  withWatermark.watermark.enabled = true;
  assert.equal(needsClientComposite(withWatermark), true);

  const withLowRes = defaultAdvancedState();
  withLowRes.lowResEnhance = true;
  assert.equal(needsClientComposite(withLowRes), true);

  const withStandardNup = defaultAdvancedState();
  withStandardNup.printMode = 'nup';
  withStandardNup.nupCount = 2;
  assert.equal(needsClientComposite(withStandardNup, { isLabel: false }), false);
  assert.equal(needsClientComposite(withStandardNup, { isLabel: true }), true);
});

test('buildPdf produces valid PDF 1.4 with lossless FlateDecode and exact MediaBox', async () => {
  const rgb = new Uint8Array([255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]);
  const bytes = await buildPdf([
    { widthMm: 76, heightMm: 130, pixelWidth: 2, pixelHeight: 2, rgbBytes: rgb },
  ]);
  const text = new TextDecoder('latin1').decode(bytes);
  assert.ok(text.startsWith('%PDF-1.4\n'));
  assert.ok(text.includes('/MediaBox [0 0 215.43 368.50]'));
  assert.ok(text.includes('/Filter /FlateDecode'));
  assert.ok(text.includes('xref\n0 6\n'));
  assert.ok(text.trimEnd().endsWith('%%EOF'));
});
