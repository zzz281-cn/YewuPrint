import {run} from './core.js';
const localTime = new Intl.DateTimeFormat('zh-CN', {
  month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit', hourCycle: 'h23',
});

export const parseProbeLog=text=>run('probe',text);

function verdict({first,after},firstVerdict,afterVerdict){
  return {first,after,firstVerdict,afterVerdict};
}
export function reviewText(analysis,first,after){
  return run('review',verdict(analysis,first,after));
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
    copyCalibration.disabled=!analysis.ready;
    copyCalibrationTest.disabled=!analysis.canVerify;
    find('gap-status').textContent=analysis.gapStatus;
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
    const r=analysis.recovery;
    const report=run('review',{
      ...verdict(analysis,firstVerdict.value,afterVerdict.value),
      name:sourceName,observed:localTime.format(analysis.observed),
      before:r&&r.beforePort+' '+localTime.format(r.time),
      reconnected:r&&r.afterPort+' '+localTime.format(r.reconnectedAt)
    });
    const url = URL.createObjectURL(new Blob([report], { type: 'text/plain;charset=utf-8' }));
    const link = document.createElement('a');
    link.download = 'Q5-RAW-验收记录.txt';
    link.href = url;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  });
}
