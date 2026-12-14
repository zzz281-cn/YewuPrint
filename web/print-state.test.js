import test from 'node:test';
import assert from 'node:assert/strict';
import { chooseQueue, placement } from './print-state.js';

const queues = [{ name: 'Epson' }, { name: 'Q5' }];
const boot = { queues, driver_layout: true, default: null };
test('use an explicit default only on initial load', () => {
  assert.equal(chooseQueue(boot, undefined, true), null);
  assert.equal(chooseQueue({ ...boot, default: 'Q5' }, undefined, true), 'Q5');
  assert.equal(chooseQueue({ ...boot, default: 'Q5' }, 'Epson', false), 'Epson');
});
test('a removed printer never redirects a document to the remaining one', () => {
  assert.equal(chooseQueue({ ...boot, default: 'Q5', queues: queues.slice(1) }, 'Epson', false), null);
  assert.equal(chooseQueue({ queues, default: 'Epson' }, null, true), null);
});
const a4 = { width: 210, height: 297, left: 3, top: 2, printable_width: 204, printable_height: 291 };
test('fit inside the printable area including asymmetric margins', () => {
  const fit = placement(a4, 210, 297, 'fit', 0, 0);
  assert.deepEqual(fit, { cx: 105, cy: 147.5, scale: 204 / 210, cropped: false });
  assert.ok(placement(a4, 210, 297, 'fit', 1, 0).cropped);
  assert.ok(placement(a4, 210, 297, 'fill', 0, 0).cropped);
});
test('actual size centers on physical sheet and warns on clipping', () => {
  assert.deepEqual(placement(a4, 210, 297, 'actual', -1, 1),
    { cx: 104, cy: 149.5, scale: 1, cropped: true });
});
test('RAW labels use the full surface and exclude the gap', () => {
  assert.deepEqual(placement({ width: 100, height: 30 }, 100, 30, 'fit', 0, 0),
    { cx: 50, cy: 15, scale: 1, cropped: false });
});

import { pageNumbers } from './print-state.js';
test('page ranges are bounded, ordered and deduplicated', () => {
  assert.deepEqual(pageNumbers('3-5，1,4',5),[1,3,4,5]);
  assert.deepEqual(pageNumbers('',1),[]);
  for (const value of ['0','1-9','3-1','1,,2','abc']) assert.throws(()=>pageNumbers(value,5));
});
