import assert from 'node:assert/strict';
import test from 'node:test';
import { parseProbeLog, reviewText } from './maintenance.js';

const time = 1796956082232;
const start = 'service started; 128 = one RAW probe, 129 = review acknowledged';
const online = 'HPRT Q5: port=USB001 usb_present=true queue_blocked=false status=0x00000000 jobs=0';
const offline = 'HPRT Q5: port=USB001 usb_present=false queue_blocked=false status=0x00000000 jobs=0';
const job = (id) => 'Q5-' + (time + id) + ': Windows accepted RAW job ' + id + '; confirm output';
const log = (...messages) => messages.map((message, index) => (time + index) + ' ' + message).join('\r\n');

test('Windows acceptance and a generic paper review do not prove that a label printed', () => {
  const result = parseProbeLog(log(start, online, job(7), 'Q5-1796956082239: operator reviewed paper outcome'));
  assert.equal(result.accepted, 1);
  assert.equal(result.first.id, '7');
  assert.equal(result.after, undefined);
  assert.match(reviewText(result, '', ''), /待现场核对/);
});

test('a reconnect pairs the accepted jobs and requires confirmation of both labels', () => {
  const result = parseProbeLog(log(start, online, job(7), offline, online, job(8)));
  assert.equal(result.recovery.beforePort, 'USB001');
  assert.equal(result.recovery.afterPort, 'USB001');
  assert.equal(result.first.id, '7');
  assert.equal(result.after.id, '8');
  assert.match(reviewText(result, 'printed', ''), /待现场核对/);
  assert.match(reviewText(result, 'printed', 'printed'), /均实际出纸/);
});

test('a restart breaks the reconnect sequence, and a failed queue query clears the snapshot', () => {
  const result = parseProbeLog(log(start, online, job(7), offline, 'service stopped', start, online,
    job(8), 'queue check failed: Windows service unavailable'));
  assert.equal(result.recovery, undefined);
  assert.equal(result.after, undefined);
  assert.equal(result.binding, undefined);
  assert.equal(result.first.id, '8');
  assert.equal(result.accepted, 2);
});

test('calibration and the follow-up test never satisfy the unplug-and-reprint gate', () => {
  const available = 'gap calibration available; 130 = gap calibration, 131 = verify using printer media';
  const calibration = 'Q5-CAL-1796956082239';
  const sent = calibration + ': Windows accepted gap calibration job 8; check feed';
  const beforeReview = parseProbeLog(log(start, available, online, job(7), offline, online, sent));
  assert.equal(beforeReview.calibrationAvailable, true);
  assert.equal(beforeReview.pending, true);
  assert.equal(beforeReview.calibration.reviewed, false);
  const after = parseProbeLog(log(start, available, online, job(7), offline, online, sent,
    calibration + ': operator reviewed gap calibration outcome',
    'Q5-CAL-CHECK-1796956082240: Windows accepted calibration test job 9; confirm alignment',
    'Q5-CAL-CHECK-1796956082240: operator reviewed calibration test outcome'));
  assert.equal(after.calibration.reviewed, true);
  assert.equal(after.pending, false);
  assert.equal(after.accepted, 1);
  assert.equal(after.after, undefined);
});
