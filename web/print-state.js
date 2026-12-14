// A disappeared queue must never silently redirect an open document.
export function chooseQueue(boot, previous, initial, remembered) {
  if (boot.queues.some(q => q.name === previous)) return previous;
  if (!initial) return null;
  const preferred = boot.driver_layout ? boot.default : boot.configured_default;
  if (boot.queues.some(q => q.name === preferred)) return preferred;
  if (boot.queues.some(q => q.name === remembered)) return remembered;
  return !boot.driver_layout && boot.queues.length === 1 ? boot.queues[0].name : null;
}

export function placement(area, w, h, mode, x, y) {
  const { width, height, left = 0, top = 0,
    printable_width: pw = width, printable_height: ph = height } = area;
  const actual = mode === 'actual';
  const scale = actual ? 1 : (mode === 'fill' ? Math.max : Math.min)(pw / w, ph / h);
  const cx = (actual ? width / 2 : left + pw / 2) + x;
  const cy = (actual ? height / 2 : top + ph / 2) + y;
  const cropped = Math.abs(cx - left - pw / 2) + w * scale / 2 > pw / 2 + 0.05
    || Math.abs(cy - top - ph / 2) + h * scale / 2 > ph / 2 + 0.05;
  return { scale, cx, cy, cropped };
}

export function pageNumbers(range, total) {
  if (!range.trim()) return [];
  const pages = new Set();
  for (const item of range.split(/[,，]/)) {
    const match = item.trim().match(/^(\d+)(?:\s*-\s*(\d+))?$/);
    const first = Number(match?.[1]);
    const last = Number(match?.[2] ?? first);
    if (!match || first < 1 || last > total || last < first) throw Error('请输入 1 到 ' + total + ' 之间的页码，例如 1,3-5');
    for (let page = first; page <= last; page++) pages.add(page);
  }
  return [...pages].sort((a,b) => a-b);
}
