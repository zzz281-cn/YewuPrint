// A Windows queue can outlive the physical device. WSD has no live
// endpoint check in the capabilities response, even when offline is false.
export function queueStatus(caps) {
  if (!caps) return {other:true, label:'读取中…'};
  if (caps.offline) return {other:true, label:caps.reason || '队列暂不可用'};
  if (/^WSD[-:]/i.test(caps.port)) return {other:true, label:'WSD · 连接待确认'};
  if (/^USB\d+$/i.test(caps.port)) return {other:false, label:caps.port+' · 已连接'};
  return {other:false, label:'队列可用'};
}

// Keep the inventory for maintenance and configuration imports. Filtering a
// view must never rewrite the server's persistent sharing list.
export function connectedView(info, devices) {
  const online = new Set(devices.filter(d => d.queue && d.state === 'online').map(d => d.queue));
  const queues = info.queues.filter(q => online.has(q.name));
  const shared = info.shared.filter(name => queues.some(q => q.name === name));
  return {...info, installed:info.queues, queues, shared};
}
