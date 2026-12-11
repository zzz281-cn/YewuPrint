const $ = (selector) => document.querySelector(selector);

const stateText = {
  receiving: '等待文件', queued: '等待打印', held: '已暂停', delivering: '交付中', handed_off: '已交给 Windows',
  canceled: '已请求取消', failed: '提交失败', uncertain: '输出待确认',
};
const active = new Set(['receiving', 'queued', 'held', 'delivering']);

function requestId() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, '0')).join('');
}

function showMessage(selector, message = '') {
  const element = $(selector);
  element.textContent = message;
  element.hidden = !message;
}

function element(tag, text, className = '') {
  const node = document.createElement(tag);
  node.textContent = text;
  node.className = className;
  return node;
}

const dimensions = new Intl.NumberFormat('zh-CN', { maximumFractionDigits: 1 });

function a4Size(width, height) {
  return Math.abs(Math.min(width, height) - 210) < 2 && Math.abs(Math.max(width, height) - 297) < 2;
}

function a4Paper(caps) {
  const paper = caps.papers.find(({ id, width, height }) => id === 9 || a4Size(width, height));
  if (paper) return String(paper.id);
  return caps.default_paper === 9 || a4Size(caps.width, caps.height) ? 'default' : null;
}

export function mountProduct(workbench) {
  let boot;
  let selection;
  let selecting = 0;
  let jobsReading = 0;
  let pending;
  let history = false;
  let activePage;
  let sending = false;
  let landscape = false;
  let discovered = [];
  let scanning = false;
  let scannedAt = 0;
  let adding = false;
  let savingSharing = false;
  let defaultSetting = null;
  let maintenanceReading = 0;
  let maintainedDevice;
  let calibrating = false;

  async function api(path, { method = 'GET', body } = {}) {
    const headers = new Headers();
    if (method !== 'GET') headers.set('X-Print-Hub', '1');
    if (body && !(body instanceof FormData)) {
      headers.set('Content-Type', 'application/json');
      body = JSON.stringify(body);
    }
    const response = await fetch('/api/' + path, {
      method, headers, body, credentials: 'same-origin', cache: 'no-store',
      signal: AbortSignal.timeout(method === 'POST' ? 90000 : 12000),
    });
    if (!response.headers.get('content-type')?.includes('application/json')) throw new Error('Windows 打印服务未连接。');
    const data = await response.json();
    if (!response.ok) throw new Error(data.error ?? '请求失败。');
    return data;
  }

  async function connect(initial = false) {
    try {
      const information = await api('bootstrap');
      boot = information;
      defaultSetting = information.configured_default ?? null;
      $('#service-mode').textContent = '服务已连接';
      $('#preview-devices').hidden = true;
      $('#windows-devices').hidden = false;
      $('#device-preview-note').hidden = true;
      $('#discovered-devices').hidden = !boot.discovery;
      $('#refresh-devices').textContent = boot.discovery ? '扫描设备' : '刷新列表';
      const selected = boot.queues.find((queue) => queue.name === selection)?.name ?? boot.default;
      workbench.setDeviceList(boot.queues, selected);
      renderDevices();
      renderConnections();
      renderSharing();
      renderManagement();
      if (activePage === 'maintenance') renderMaintenance();
      if (activePage === 'devices' && !scannedAt) void scanDevices();
      if (initial || selected !== selection) await selectQueue(selected);
    } catch (error) {
      if (!boot) {
        $('#service-mode').textContent = '预览模式';
        $('#submit-state').textContent = '打印服务未连接';
      }
      if (activePage === 'maintenance') {
        if (boot) showMessage('#maintenance-error', '无法刷新打印机。' + error.message);
        else $('#maintenance-empty').textContent = '打印服务未连接。请检查服务后刷新状态。';
      } else if (boot) {
        showMessage('#device-error', error.message);
      }
    }
  }

  async function selectQueue(name, capabilities, office = false) {
    const revision = ++selecting;
    selection = name;
    showMessage('#submit-error');
    $('#submit-state').textContent = name ? '正在读取设备能力' : '暂无可用打印机';
    workbench.setCapabilities(null);
    if (!name) return;
    try {
      const caps = capabilities ?? await api('printers/' + encodeURIComponent(name));
      if (revision !== selecting) return;
      landscape = caps.landscape;
      const width = landscape ? caps.height : caps.width;
      const height = landscape ? caps.width : caps.height;
      const q5 = name === 'HPRT Q5';
      const label = !office && (q5 || Math.min(width, height) < 145 && Math.max(width, height) < 250
        || /(?:^|\b)(label|ql-)|标签/i.test(name));
      const stored = caps.papers.find((paper) => paper.id === caps.default_paper);
      const forms = [{
        id: 'default', name: stored?.name ? '按驱动默认（' + stored.name + '）' : '按驱动默认',
        width: width > 0 ? width : 210, height: height > 0 ? height : 297,
      }];
      if (label) forms[q5 ? 'unshift' : 'push']({ id: 'custom', name: '自定义标签', width: 100, height: 30 });
      for (const form of caps.papers) forms.push({ ...form, id: String(form.id) });
      workbench.setCapabilities({ ...caps, label, papers: forms });
      $('#submit-state').textContent = caps.offline ? '打印机暂不可用' : '可以打印';
    } catch (error) {
      if (revision !== selecting) return;
      $('#submit-state').textContent = '读取队列失败';
      showMessage('#submit-error', error.message);
    }
  }

  function sharedUrl() {
    const url = new URL(location.origin);
    if (boot.local && boot.lan_host) url.hostname = boot.lan_host;
    return url;
  }

  function fillIpp() {
    const url = sharedUrl();
    $('#ipp-address').value = 'ipp://' + url.host + '/printers/' + encodeURIComponent($('#ipp-device').value);
    $('#ipp-feedback').textContent = '';
  }

  function renderConnections() {
    const select = $('#ipp-device');
    const selected = select.value;
    const url = sharedUrl();
    $('#connect-description').textContent = boot.local
      ? '打开打印机的共享开关，同一网络的设备就能用网页打印。'
      : '在「打印」页使用主机已共享的打印机。';
    $('#workspace-address').value = url.href;
    $('#connection-note').textContent = boot.local && !boot.lan_host
      ? '其他设备需要使用这台主机的局域网 IP。'
      : '同一局域网内的手机和电脑可以在浏览器打开这个地址。';
    select.replaceChildren(...boot.shared.map((name) => new Option(name, name)));
    if (boot.shared.includes(selected)) select.value = selected;
    $('#ipp-controls').hidden = !boot.shared.length;
    $('#ipp-empty').hidden = Boolean(boot.shared.length);
    if (boot.shared.length) fillIpp();
  }

  function renderMaintenance() {
    const picker = $('#maintenance-printer');
    const queues = boot.local ? boot.queues : [];
    const previous = picker.value;
    const name = queues.some((queue) => queue.name === previous) ? previous : selection ?? boot.default;
    picker.replaceChildren(...queues.map((queue) => new Option(queue.name, queue.name)));
    if (queues.some((queue) => queue.name === name)) picker.value = name;
    $('#maintenance-device-label').textContent = '已安装的打印机（' + queues.length + ' 台）';
    $('#maintenance-device').hidden = !queues.length;
    $('#maintenance-empty').hidden = Boolean(queues.length);
    $('#maintenance-empty').textContent = '暂无已安装的打印机。请在 Windows 设置中添加设备后刷新。';
    void inspectMaintenanceDevice(picker.value);
  }

  async function inspectMaintenanceDevice(name) {
    const revision = ++maintenanceReading;
    maintainedDevice = undefined;
    const q5 = name === 'HPRT Q5';
    $('#live-calibration').hidden = !q5 || !boot?.local_management;
    $('#q5-diagnostics').hidden = !q5;
    $('#probe-calibration').hidden = Boolean(boot?.local_management);
    if (!q5) $('#q5-diagnostics').open = false;
    $('#calibrate-q5').disabled = true;
    $('#maintenance-facts').hidden = true;
    $('#maintenance-test-page').hidden = true;
    showMessage('#maintenance-error');
    if (!name) return;
    const status = $('#maintenance-status');
    status.dataset.state = 'unconfirmed';
    status.textContent = '正在读取';
    try {
      const caps = await api('printers/' + encodeURIComponent(name));
      if (revision !== maintenanceReading) return;
      const paper = caps.papers.find(({ id }) => id === caps.default_paper)?.name;
      const size = caps.width > 0 && caps.height > 0
        ? dimensions.format(caps.width) + ' × ' + dimensions.format(caps.height) + ' mm' : '';
      $('#maintenance-paper').textContent = paper || size || '未报告';
      $('#maintenance-port').textContent = caps.port || '未报告';
      $('#maintenance-color').textContent = caps.color ? '支持' : '驱动未报告支持';
      $('#maintenance-duplex').textContent = caps.duplex ? '支持' : '驱动未报告支持';
      status.textContent = caps.offline ? '队列暂不可用' : '队列未报告异常';
      status.dataset.state = caps.offline ? 'offline' : 'online';
      const paperId = q5 ? null : a4Paper(caps);
      maintainedDevice = { name, caps, paperId };
      $('#maintenance-facts').hidden = false;
      $('#maintenance-test-page').hidden = paperId === null;
      $('#calibrate-q5').disabled = calibrating || !q5 || caps.offline || !boot.local_management;
    } catch (error) {
      if (revision !== maintenanceReading) return;
      status.textContent = '状态待确认';
      showMessage('#maintenance-error', '无法读取驱动状态。' + error.message);
    }
  }

  function openPrintQueue(name) {
    $('#device-select').value = name;
    void selectQueue(name);
    location.hash = 'print';
  }

  function renderDevices() {
    const foundByQueue = new Map(discovered.filter((device) => device.queue).map((device) => [device.queue, device]));
    const nodes = boot.queues.map((queue) => {
      const row = element('div', '', 'live-row');
      const actions = element('div', '', 'live-actions');
      const device = foundByQueue.get(queue.name);
      if (device) actions.append(deviceStatus(device));
      actions.append(makeButton('选择', () => openPrintQueue(queue.name)));
      row.append(element('strong', queue.name), actions);
      return row;
    });
    $('#live-device-list').replaceChildren(...nodes);
    $('#live-device-empty').hidden = nodes.length > 0;
  }

  function deviceStatus(device) {
    const text = { online: '在线', offline: '离线', unconfirmed: '待确认' }[device.state];
    const badge = element('span', text ?? '待确认', 'pill device-status');
    badge.dataset.state = device.state;
    return badge;
  }

  function deviceRow(device) {
    const row = element('div', '', 'live-row');
    const name = element('div', '', 'live-job-info');
    const kind = device.source === 'LAN' ? '局域网' : device.source;
    name.append(element('strong', device.name),
      element('small', [kind, device.detail].filter(Boolean).join(' · '), 'muted'));
    const actions = element('div', '', 'live-actions');
    actions.append(deviceStatus(device));
    if (device.can_add && boot.inline_add) {
      const button = makeButton('添加', (event) => void addDevice(device, event.currentTarget));
      button.dataset.enroll = '';
      button.disabled = adding;
      actions.append(button);
    } else if (device.state === 'online') {
      const link = element('a', '在 Windows 添加', 'button button-secondary press');
      link.href = 'ms-settings:printers';
      link.addEventListener('click', () => showMessage('#discovery-action',
        '在 Windows 选择「添加设备」，选「' + device.name + '」；完成后回这里扫描。'));
      actions.append(link);
    }
    row.append(name, actions);
    return row;
  }

  async function scanDevices() {
    if (!boot?.discovery || scanning) return;
    scanning = true;
    const button = $('#refresh-devices');
    button.disabled = true;
    button.textContent = '正在扫描…';
    $('#discovery-status').textContent = '正在查找 USB 和局域网打印机…';
    try {
      const result = await api('discovery', { method: 'POST' });
      discovered = result.devices;
      scannedAt = Date.now();
      renderDevices();
      const available = discovered.filter((device) => !device.queue);
      $('#discovered-device-list').replaceChildren(...available.map(deviceRow));
      const description = available.length
        ? '找到 ' + available.length + ' 台未添加的设备，选择要添加的一台。'
        : '本次没有找到新的 USB 或局域网打印机。';
      $('#discovery-status').textContent = [description, ...result.notes].join(' ');
    } catch (error) {
      $('#discovery-status').textContent = error.message;
    } finally {
      scanning = false;
      button.disabled = false;
      button.textContent = '扫描设备';
    }
  }

  async function addDevice(device, button) {
    if (adding) return;
    adding = true;
    const launch = $('#open-printer-add');
    const note = '#discovery-action';
    for (const choice of document.querySelectorAll('[data-enroll]')) choice.disabled = true;
    button.disabled = true;
    try {
      const { id } = await api('discovery/' + encodeURIComponent(device.id) + '/add', { method: 'POST' });
      launch.href = 'printhub-add://' + id + '/';
      showMessage(note, '正在打开 Windows，准备添加「' + device.name + '」。');
      launch.click();
      const started = Date.now();
      while (Date.now() - started < 230000) {
        await new Promise((done) => setTimeout(done, 1000));
        const result = await api('printer-add/' + encodeURIComponent(id));
        if (result.state === 'waiting') {
          if (Date.now() - started > 2000) launch.hidden = false;
          continue;
        }
        launch.hidden = true;
        if (result.state === 'installing' || result.state === 'verifying') {
          showMessage(note, 'Windows 正在添加「' + device.name + '」。如有权限提示，请在 Windows 中确认。');
          continue;
        }
        if (result.state === 'added' || result.state === 'incomplete') {
          await connect();
          await scanDevices();
          showMessage(note, result.queue ? '已添加「' + result.queue + '」。' : 'Windows 已处理添加请求。当前列表里还没有看到新队列。');
        } else {
          const reason = result.state === 'canceled' ? '已取消添加。'
            : result.state === 'expired' ? '本次添加已超时，请重新选择设备。'
            : result.message || 'Windows 未能创建打印队列。请确认设备在线，或在 Windows 中检查驱动。';
          showMessage(note, reason);
        }
        return;
      }
      showMessage(note, '本次添加已超时，可以重新扫描查看队列。');
    } catch (error) {
      showMessage(note, error.message);
    } finally {
      adding = false;
      launch.hidden = true;
      launch.removeAttribute('href');
      button.disabled = false;
      for (const choice of document.querySelectorAll('[data-enroll]')) choice.disabled = false;
    }
  }

  function renderSharing() {
    $('#sharing-controls').hidden = !boot.local;
    if (!boot.local) return;
    $('#sharing-empty').hidden = boot.queues.length > 0;
    $('#sharing-unavailable').hidden = Boolean(boot.local_sharing);
    const choices = boot.queues.map((queue) => {
      const item = element('label', '', 'share-choice press');
      const input = document.createElement('input');
      input.type = 'checkbox';
      input.value = queue.name;
      input.setAttribute('role', 'switch');
      input.setAttribute('aria-label', '共享 ' + queue.name);
      input.addEventListener('change', () => {
        const change = { name: queue.name, enabled: input.checked };
        input.checked = boot.shared.includes(queue.name);
        void changeShare(change);
      });
      item.append(element('span', queue.name), input);
      return item;
    });
    $('#share-choices').replaceChildren(...choices);
    syncSharing();
  }

  function renderManagement() {
    $('#management-options').hidden = !boot.local_management;
    const dropdown = $('#default-printer');
    dropdown.replaceChildren(new Option('跟随 Windows', ''), ...boot.queues.map((queue) => new Option(queue.name, queue.name)));
    syncSharing();
  }

  function syncSharing() {
    $('#sharing-state').textContent = boot.shared.length ? '已共享 ' + boot.shared.length + ' 台' : '未共享';
    for (const input of document.querySelectorAll('#share-choices input')) {
      input.checked = boot.shared.includes(input.value);
      input.disabled = savingSharing || !boot.local_sharing;
    }
    const dropdown = $('#default-printer');
    dropdown.value = defaultSetting ?? '';
    dropdown.disabled = savingSharing;
  }

  function applySharing(settings) {
    boot.shared = settings.shared.filter(name => boot.queues.some(queue => queue.name === name));
    defaultSetting = settings.default;
    renderConnections();
    syncSharing();
  }

  async function saveSettings(path, options, feedback, message) {
    if (savingSharing) return;
    savingSharing = true;
    syncSharing();
    showMessage(feedback, '正在更新…');
    try {
      applySharing(await api(path, options));
      showMessage(feedback, message);
    } catch (error) {
      showMessage(feedback, error.message);
    } finally {
      savingSharing = false;
      syncSharing();
    }
  }

  function changeShare({ name, enabled }) {
    if (!boot?.local_sharing) return;
    return saveSettings('sharing', { method: 'PUT', body: { printer: name, shared: enabled } },
      '#sharing-feedback', (enabled ? '已共享' : '已停止共享') + '「' + name + '」。');
  }

  function makeButton(label, action) {
    const button = element('button', label, 'button button-secondary press');
    button.type = 'button';
    button.addEventListener('click', action);
    return button;
  }

  function renderJobs(items) {
    const visible = items.filter((item) => active.has(item.status) !== history);
    $('#jobs-empty-panel').hidden = visible.length > 0;
    const list = $('#job-list');
    list.hidden = visible.length === 0;
    list.replaceChildren(...visible.map((job) => {
      const row = element('div', '', 'live-row');
      const info = element('div', '', 'live-job-info');
      const date = new Date(job.created * 1000).toLocaleString('zh-CN', { month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit' });
      const detail = [job.printer, job.copies + ' 份', date];
      if (job.windows_id !== null) detail.push('Windows #' + job.windows_id);
      info.append(element('strong', job.filename), element('small', detail.join(' · '), 'muted'));
      if (job.error) info.append(element('small', job.error, 'muted'));
      const actions = element('div', '', 'live-actions');
      actions.append(element('span', stateText[job.status] ?? job.status, 'pill'));
      const allowed = {
        receiving: [['取消', 'cancel']],
        queued: [['暂停', 'pause'], ['取消', 'cancel']],
        held: [['继续', 'resume'], ['取消', 'cancel']],
        handed_off: [['取消', 'cancel'], ['重打', 'reprint']],
        failed: [['重打', 'reprint']],
        canceled: [['重打', 'reprint']],
        uncertain: [['取消', 'cancel'], ['重打', 'reprint']],
      };
      for (const [label, action] of allowed[job.status] ?? []) {
        actions.append(makeButton(label, (event) => void jobAction(event.currentTarget, job, action)));
      }
      row.append(info, actions);
      return row;
    }));
  }

  async function loadJobs() {
    if (!boot || activePage !== 'jobs') return;
    const revision = ++jobsReading;
    try {
      const items = await api('jobs');
      if (jobsReading === revision && activePage === 'jobs') renderJobs(items);
    } catch (error) {
      if (jobsReading === revision) showMessage('#job-action-error', error.message);
    }
  }

  async function jobAction(button, job, action) {
    if (action === 'reprint' && !window.confirm('重新提交「' + job.filename + '」吗？如原任务已出纸，请先核对份数。')) return;
    button.disabled = true;
    showMessage('#job-action-error');
    try {
      await api('jobs/' + job.id + '/' + action, {
        method: 'POST', body: action === 'reprint' ? { request_id: requestId() } : {},
      });
      if (action === 'reprint') document.querySelector('[data-job-filter="active"]').click();
      void loadJobs();
    } catch (error) {
      showMessage('#job-action-error', error.message);
    } finally {
      button.disabled = false;
    }
  }

  async function submit(file, settings) {
    if (sending) return;
    const snapshot = JSON.stringify(settings);
    if (pending?.file !== file || pending.snapshot !== snapshot) pending = { file, snapshot, id: requestId() };
    sending = true;
    workbench.refresh();
    $('#send-label').textContent = '正在提交…';
    showMessage('#submit-error');
    try {
      const body = new FormData();
      body.set('settings', JSON.stringify({ ...settings, request_id: pending.id }));
      body.set('file', file, file.name);
      await api('jobs', { method: 'POST', body });
      pending = undefined;
      document.querySelector('[data-job-filter="active"]').click();
      location.hash = 'jobs';
    } catch (error) {
      showMessage('#submit-error', error.name === 'TimeoutError'
        ? '响应超时。再次提交相同文件和设置会核对原任务编号。'
        : error.message);
    } finally {
      sending = false;
      $('#send-label').textContent = '提交打印';
      workbench.refresh();
    }
  }

  $('#refresh-devices').addEventListener('click', async () => {
    await connect();
    void scanDevices();
  });
  $('#refresh-maintenance').addEventListener('click', async (event) => {
    const button = event.currentTarget;
    button.disabled = true;
    try { await connect(); }
    finally { button.disabled = false; }
  });
  $('#maintenance-printer').addEventListener('change', (event) => void inspectMaintenanceDevice(event.target.value));
  $('#maintenance-print').addEventListener('click', () => {
    const name = $('#maintenance-printer').value;
    if (name) openPrintQueue(name);
  });
  $('#maintenance-test-page').addEventListener('click', async () => {
    const device = maintainedDevice;
    if (!device?.paperId) return;
    $('#device-select').value = device.name;
    await selectQueue(device.name, device.caps, true);
    if (selection !== device.name) return;
    location.hash = 'print';
    workbench.previewA4Test(device.paperId);
  });
  $('#ipp-device').addEventListener('change', fillIpp);
  $('#copy-ipp').addEventListener('click', async () => {
    const address = $('#ipp-address');
    try {
      await navigator.clipboard.writeText(address.value);
      $('#ipp-feedback').textContent = '已复制 IPP 地址';
    } catch {
      address.focus();
      address.select();
      $('#ipp-feedback').textContent = '已选中地址，可按系统复制快捷键。';
    }
  });
  $('#calibrate-q5').addEventListener('click', async (event) => {
    if (!boot?.local_management || maintainedDevice?.name !== 'HPRT Q5' || calibrating) return;
    if (!window.confirm('开始 Q5 间隙校准？打印机会走纸。')) return;
    const button = event.currentTarget;
    calibrating = true;
    button.disabled = true;
    showMessage('#calibrate-message', '正在校准…');
    try {
      const result = await api('q5/calibrate', { method: 'POST' });
      showMessage('#calibrate-message', 'Windows 已接收校准作业 #' + result.windows_id + '。请等走纸停止后再打印。');
    } catch (error) {
      showMessage('#calibrate-message', error.message);
    } finally {
      calibrating = false;
      button.disabled = maintainedDevice?.name !== 'HPRT Q5' || maintainedDevice.caps.offline;
    }
  });
  $('#default-printer').addEventListener('change', (event) => {
    if (!boot?.local_management) return;
    void saveSettings('settings', { method: 'PATCH', body: { default: event.target.value || null } },
      '#management-feedback', '已更新默认打印机。');
  });
  for (const button of document.querySelectorAll('[data-job-filter]')) {
    button.addEventListener('click', () => { history = button.dataset.jobFilter === 'history'; void loadJobs(); });
  }
  setInterval(() => void loadJobs(), 3000);
  void connect(true);
  return {
    get online() { return Boolean(boot); },
    get landscape() { return landscape; },
    get sending() { return sending; },
    selectQueue,
    submit,
    showPage(page) {
      activePage = page;
      void loadJobs();
      if (page === 'maintenance' && boot) void connect();
      if (page === 'devices' && boot?.discovery && Date.now() - scannedAt > 15000) {
        void connect().then(() => scanDevices());
      }
    },
  };
}
