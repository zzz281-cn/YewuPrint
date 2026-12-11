const localTime = new Intl.DateTimeFormat('zh-CN', {
  month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit', hourCycle: 'h23',
});

export function parseProbeLog(text) {
  const events = [];
  const accepted = new Set();
  let service = 'unknown';
  let binding;
  let disconnected;
  let recovery;
  let first;
  let latest;
  let pending = false;
  let calibrationAvailable = false;
  let calibration;

  for (const line of text.split(/\r?\n/)) {
    const record = /^(\d{13}) (.+)$/.exec(line);
    if (!record) continue;
    const time = Number(record[1]);
    const message = record[2];
    const queue = /^HPRT Q5: port=(USB\d+) usb_present=(true|false) queue_blocked=(true|false) status=0x[0-9a-f]+ jobs=(\d+)$/i.exec(message);
    const job = /^(Q5-\d+): Windows accepted RAW job (\d+);/.exec(message);
    const gapJob = /^(Q5-CAL-\d+): Windows accepted gap calibration job (\d+);/.exec(message);
    const gapReview = /^(Q5-CAL-\d+): operator reviewed gap calibration outcome$/.exec(message);
    const gapTest = /^Q5-CAL-CHECK-\d+: Windows accepted calibration test job (\d+);/.exec(message);
    let label;

    if (message.startsWith('service started;')) {
      service = 'running';
      binding = disconnected = recovery = first = latest = undefined;
      calibrationAvailable = false;
      calibration = undefined;
      label = '验证服务启动';
    } else if (message === 'service stopped' || message.startsWith('service error:')) {
      service = 'stopped';
      binding = disconnected = undefined;
      calibrationAvailable = false;
      label = message === 'service stopped' ? '验证服务已停止' : '验证服务发生错误';
    } else if (message.startsWith('gap calibration available;')) {
      calibrationAvailable = true;
      label = '验证服务支持标签间隙校准';
    } else if (queue) {
      const next = { port: queue[1], present: queue[2] === 'true', blocked: queue[3] === 'true', jobs: Number(queue[4]) };
      if (!next.present && binding?.present) {
        disconnected = { beforePort: binding.port, time, first: latest };
      } else if (next.present && disconnected) {
        recovery = { ...disconnected, afterPort: next.port, reconnectedAt: time };
        disconnected = undefined;
      }
      binding = next;
      label = next.port + (next.present ? (next.blocked ? ' 已连接，队列不可用' : ' 已连接') : ' 已断开');
    } else if (job) {
      const key = job[1] + ':' + job[2];
      if (accepted.has(key)) continue;
      accepted.add(key);
      pending = true;
      latest = { reference: job[1], id: job[2], time };
      first ??= latest;
      if (recovery?.first && !recovery.after && binding?.present && !binding.blocked
          && !disconnected && time >= recovery.reconnectedAt) {
        recovery.after = latest;
      }
      label = 'Windows 接收 RAW 作业 #' + job[2];
    } else if (gapJob) {
      calibration = { reference: gapJob[1], id: gapJob[2], reviewed: false };
      pending = true;
      label = 'Windows 接收间隙校准作业 #' + gapJob[2];
    } else if (gapReview) {
      if (calibration?.reference === gapReview[1]) calibration.reviewed = true;
      pending = false;
      label = '操作者已核对校准走纸';
    } else if (gapTest) {
      pending = true;
      label = 'Windows 接收校准后试打作业 #' + gapTest[1];
    } else if (message === 'previous probe still pending physical review'
        || /^(Q5-\d+|Q5-CAL-\d+|Q5-CAL-CHECK-\d+): preparing RAW submission$/.test(message)) {
      if (/^Q5-CAL-\d+:/.test(message)) calibration = undefined;
      pending = true;
      label = '验证作业待纸面核对';
    } else if (message.startsWith('queue check failed:')) {
      binding = disconnected = undefined;
      label = '无法读取 Q5 队列';
    } else if (message.startsWith('request failed:')) {
      label = '验证操作失败';
    } else if (/^Q5-\d+: operator reviewed paper outcome$/.test(message)) {
      pending = false;
      label = '操作者记录已核对纸面';
    } else if (/^Q5-CAL-CHECK-\d+: operator reviewed calibration test outcome$/.test(message)) {
      pending = false;
      label = '操作者已核对校准试打';
    } else {
      continue;
    }
    events.push({ time, label, message });
  }

  return {
    events,
    service,
    binding,
    accepted: accepted.size,
    first: recovery ? recovery.first : first,
    recovery,
    after: recovery?.after,
    observed: events.at(-1)?.time,
    calibrationAvailable,
    calibration,
    pending,
  };
}

export function reviewText(analysis, first, after) {
  if (first === 'failed' || after === 'failed') return '纸面验收未通过，请核对作业和实物。';
  if (analysis.first && analysis.after && first === 'printed' && after === 'printed') return '已记录首张和拔插后样张均实际出纸。';
  if (analysis.first && first === 'printed') return analysis.after ? '首张已出纸，拔插后样张待现场核对。' : '首张已出纸，等待 USB 拔插和复打。';
  if (analysis.first) return 'Windows 已接收作业，纸面结果待现场核对。';
  return '等待首张 RAW 作业记录。';
}

export function mountMaintenance(root) {
  const find = (id) => root.querySelector('#' + id);
  const input = find('probe-file');
  const firstVerdict = find('probe-first-verdict');
  const afterVerdict = find('probe-after-verdict');
  const exportButton = find('export-probe');
  const error = find('probe-error');
  const copyCalibration = find('copy-calibration');
  const copyCalibrationTest = find('copy-calibration-test');
  let analysis;
  let sourceName;
  let loadTicket = 0;

  const updateVerdict = () => {
    if (!analysis) return;
    find('probe-result').textContent = reviewText(analysis, firstVerdict.value, afterVerdict.value);
  };

  function showJob(job, labelId, select, fallback) {
    const key = job ? job.reference + ':' + job.id : '';
    if (select.dataset.job !== key) select.value = '';
    select.dataset.job = key;
    select.disabled = !job;
    find(labelId).textContent = job ? '#' + job.id + ' · ' + job.reference : fallback;
  }

  function render() {
    const { service, binding, accepted, first, after, recovery, events, observed } = analysis;
    find('probe-source').textContent = sourceName + ' · 本地读取';
    find('probe-service').textContent = { running: '已启动', stopped: '已停止', unknown: '未记录' }[service];
    find('probe-service-detail').textContent = '状态以已打开的日志为准';
    find('probe-usb').textContent = binding ? (binding.present ? (binding.blocked ? '队列不可用' : '已连接') : '已断开') : '状态未知';
    find('probe-usb-detail').textContent = binding ? binding.port + ' · ' + binding.jobs + ' 个排队作业' : '缺少可用的队列记录';
    find('probe-count').textContent = accepted;
    find('probe-count-detail').textContent = '纸面输出以现场核对为准';
    find('probe-observed').textContent = localTime.format(observed);
    find('probe-empty').hidden = true;
    find('probe-events').replaceChildren(...events.slice(-12).reverse().map((event) => {
      const item = document.createElement('li');
      const name = document.createElement('span');
      const time = document.createElement('time');
      name.textContent = event.label;
      name.title = event.message;
      time.dateTime = new Date(event.time).toISOString();
      time.textContent = localTime.format(event.time);
      item.append(name, time);
      return item;
    }));
    find('probe-recovery').textContent = recovery
      ? '已观察到 ' + recovery.beforePort + ' 断开，' + recovery.afterPort + ' 重新连接。'
      : '日志中尚无完整的 USB 拔插记录。';
    showJob(first, 'probe-first-job', firstVerdict, '暂无 Windows 作业编号');
    showJob(after, 'probe-after-job', afterVerdict, '暂无重连后作业编号');
    updateVerdict();
    const ready = analysis.calibrationAvailable && binding?.present && !binding.blocked
      && binding.jobs === 0 && !analysis.pending;
    copyCalibration.disabled = !ready;
    copyCalibrationTest.disabled = !ready || !analysis.calibration?.reviewed;
    find('gap-status').textContent = !analysis.calibrationAvailable
      ? '此日志尚未显示校准可用，请在新版验证服务启动后重新打开日志。'
      : analysis.pending
        ? '日志里有待核对的操作。请等打印机停稳并核对结果，再运行 129。'
        : !ready
          ? '日志未显示 Q5 在线且队列空闲。请检查连接和作业后重新读取日志。'
          : analysis.calibration?.reviewed
            ? '校准走纸已核对，可用设备当前的纸张设置试打。'
            : '日志显示队列空闲，可准备校准。';
    exportButton.disabled = false;
  }

  find('open-probe').addEventListener('click', () => input.click());
  input.addEventListener('change', async () => {
    const file = input.files[0];
    input.value = '';
    if (!file) return;
    const ticket = ++loadTicket;
    error.hidden = true;
    try {
      if (file.size > 2 * 1024 * 1024) throw new Error('请选择不超过 2 MB 的验证日志。');
      const parsed = parseProbeLog(await file.text());
      if (ticket !== loadTicket) return;
      if (!parsed.events.length) throw new Error('未找到 Q5 验证服务记录，请选择 probe.log。');
      analysis = parsed;
      sourceName = file.name;
      render();
    } catch (problem) {
      if (ticket !== loadTicket) return;
      error.textContent = problem instanceof Error ? problem.message : '无法读取验证日志。';
      error.hidden = false;
    }
  });
  firstVerdict.addEventListener('change', updateVerdict);
  afterVerdict.addEventListener('change', updateVerdict);
  for (const [button, control] of [[copyCalibration, 130], [copyCalibrationTest, 131]]) {
    button.addEventListener('click', async () => {
      const note = find('gap-feedback');
      try {
        await navigator.clipboard.writeText('sc.exe control PrintHubQ5Probe ' + control);
        note.textContent = '已复制，在管理员 PowerShell 粘贴执行。';
      } catch {
        note.textContent = '请从上面的步骤中手动复制对应命令。';
      }
    });
  }
  exportButton.addEventListener('click', () => {
    const label = (value) => ({ printed: '已实际出纸', failed: '未正确出纸', '': '待核对纸面' })[value];
    const jobText = (job) => job ? '#' + job.id + ' ' + job.reference : '无作业记录';
    const report = [
      '汉印 Q5 RAW 验收记录',
      '来源 ' + sourceName,
      '日志时间 ' + localTime.format(analysis.observed),
      'USB 拔插 ' + (analysis.recovery
        ? analysis.recovery.beforePort + ' ' + localTime.format(analysis.recovery.time)
          + ' → ' + analysis.recovery.afterPort + ' ' + localTime.format(analysis.recovery.reconnectedAt)
        : '暂无完整记录'),
      '首张样张 ' + jobText(analysis.first) + ' · ' + label(firstVerdict.value),
      '拔插后复打 ' + jobText(analysis.after) + ' · ' + label(afterVerdict.value),
      reviewText(analysis, firstVerdict.value, afterVerdict.value),
      '',
    ].join('\n');
    const url = URL.createObjectURL(new Blob([report], { type: 'text/plain;charset=utf-8' }));
    const link = document.createElement('a');
    link.download = 'Q5-RAW-验收记录.txt';
    link.href = url;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  });
}
