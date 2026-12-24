import {queueStatus,connectedView} from './queue-status.js';
import {mediaRule,presetRule} from './planning.js';
import {alias,display,mountAlerts,save,confirmDialog} from './preferences.js';
import {mountReports} from './reports.js';
import { batchSender } from './batch.js';
import qrcode from 'qrcode-generator';
import { chooseQueue } from './print-state.js';
const $ = (selector) => document.querySelector(selector);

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

function setTone(selector, tone = '') {
  const el = $(selector);
  if (!el) return;
  if (tone) el.dataset.tone = tone;
  else delete el.dataset.tone;
}

function setServiceStatus(status) {
  const line = document.querySelector('.service-line');
  if (line) line.dataset.status = status;
}

function jobTone(status) {
  if (status === 'handed_off') return 'success';
  if (status === 'failed') return 'danger';
  if (status === 'held' || status === 'uncertain') return 'warning';
  if (status === 'receiving' || status === 'queued' || status === 'delivering') return 'info';
  return 'muted';
}

function isLabelQueue(queue, discoveredDevice) {
  const name = queue?.name ?? '';
  return /q5|hprt|热敏|标签|label/i.test(name) || /USB/i.test(discoveredDevice?.source ?? '');
}

const dimensions = new Intl.NumberFormat('zh-CN', { maximumFractionDigits: 1 });

const a4Paper=caps=>mediaRule({kind:'a4',caps});

export function mountProduct(workbench) {
  let boot;
  let selection;
  let currentCaps = null;
  let selecting = 0;
  let connecting = 0;
  let readyQueue, readingQueue;
  const driverWait='正在等待驱动响应';
  let updating = false;
  let jobsReading = 0;
  const alerts=mountAlerts();
  let watched=new Set();
  function received(ids){
    jobsReading++;
    reports.record(ids);
    alerts.watch(ids.filter(id=>!watched.has(id)));
    watched=new Set(ids);
  }
  const reports=mountReports(renderJobs);
  let capsKey;
  const sender=batchSender({api,requestId,received,preflight:workbench.preflight,
    ready:name=>name===readyQueue && name===selection && workbench.ready(),
    chooseBatch:workbench.chooseBatch,progress(i,n,name){
    $('#send-label').textContent='正在提交 '+i+' / '+n;
    $('#submit-state').textContent='第 '+i+' 个文件';
  }});
  const actionsInFlight=new Set();
  const retryIds=new Map();
  let history = false;
  let activePage;
  let sending = false;
  let landscape = false;
  let discovered = [];

  let scannedAt = 0;
  let adding = false;
  let savingSharing = false;
  try { localStorage.removeItem('yewu:lastPrinter'); } catch { /* Storage is optional. */ }

  let maintainedDevice;
  let calibrating = false;

  async function api(path, { method = 'GET', body, current, pollOnce } = {}) {
    const headers = new Headers();
    if (method !== 'GET') headers.set('X-Print-Hub', '1');
    if (body && !(body instanceof FormData)) {
      headers.set('Content-Type', 'application/json');
      body = JSON.stringify(body);
    }
    if(current||pollOnce)headers.set('Prefer','respond-async');
    const deadline=Date.now()+180000;
    for(;;){
      if(current&&!current())throw new DOMException('队列已切换','AbortError');
      const response = await fetch('/api/' + path, {
        method, headers, body, credentials: 'same-origin', cache: 'no-store',
        signal: AbortSignal.timeout(method==='POST'?90000:12000),
      });
      if (!response.headers.get('content-type')?.includes('application/json')) throw new Error('Windows 打印服务未连接。');
      const data = await response.json();
      if (!response.ok) throw Object.assign(new Error(data.error ?? '请求失败。'),{status:response.status});
      if(!current||response.status!==202||data.pending!==true)return data;
      if(Date.now()>=deadline)throw new DOMException('驱动仍未响应','TimeoutError');
      await new Promise(resolve=>setTimeout(resolve,1000));
    }
  }

  let scanRequest;
  async function connectedSnapshot(info, force = false) {
    if (info.discovery) {
      if (force || !scannedAt || Date.now() - scannedAt >= 20000) {
        scanRequest ??= scanDevices().finally(() => { scanRequest = undefined; });
        await scanRequest;
      }
      return connectedView(info, discovered);
    }
    // Remote browsers may only read the queues explicitly shared with them.
    // Never invoke the host-only discovery endpoint from a LAN session.
    const devices = await Promise.all(info.queues.map(async ({name}) => {
      try {
        const caps = await api('printers/' + encodeURIComponent(name), {pollOnce:true});
        if (caps.offline === false && caps.port && !queueStatus(caps).other)
          return {queue:name, state:'online'};
      } catch { /* No positive status for this queue. */ }
      return {queue:name, state:'unconfirmed'};
    }));
    return connectedView(info, devices);
  }


  async function connect(initial = false, force = false) {
    const revision = ++connecting;
    try {
      const raw = await api('bootstrap');
      if (revision !== connecting) return;
      if (!boot) {
        workbench.setDeviceList([], null);
        $('#device-select').options[0].textContent='正在检查连接…';
        $('#preview-devices').hidden = true;
      }
      const information = await connectedSnapshot(raw, force);
      if (revision !== connecting) return;
      const restarted = boot && boot.instance_id !== information.instance_id;
      boot = information;
      $('#service-mode').textContent = '服务已连接';
      setServiceStatus('online');
      $('#preview-devices').hidden = true;
      $('#windows-devices').hidden = false;
      $('#device-preview-note').hidden = true;
      $('#discovered-devices').hidden = !boot.discovery;
      $('#refresh-devices').textContent = boot.discovery ? '扫描设备' : '刷新列表';
      const selected = chooseQueue(boot, selection, initial || restarted);
      workbench.setDeviceList(boot.queues, selected);
      renderDevices();
      renderConnections();
      renderSharing();
      renderManagement();
      if (activePage === 'maintenance') renderMaintenance();
      if (activePage === 'jobs') void loadJobs();

      await selectQueue(selected);
    } catch (error) {
      if (revision !== connecting) return;
      if (boot) {
        workbench.setDeviceList([], null);
        await selectQueue(null);
        workbench.unavailable();
        $('#queue-state').textContent='状态未知';
        setTone('#queue-state','warning');
        $('#service-mode').textContent = '等待重新连接';
        setServiceStatus('reconnecting');
        $('#submit-state').textContent = '等待重新连接';
        setTone('#submit-state','warning');
      }
      if (!boot) {
        $('#service-mode').textContent = '预览模式';
        setServiceStatus('preview');
        $('#submit-state').textContent = '打印服务未连接';
        setTone('#submit-state','muted');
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
    readingQueue=name?revision:null;
    const preserve = Boolean(name && readyQueue === name);
    if (!preserve) {readyQueue = undefined;capsKey=undefined;currentCaps=null;}
    selection = name;
    if(!preserve){$('#queue-state').textContent=name?'正在读取':'';setTone('#queue-state',name?'info':'');}
    if(!name)$('#choose-printer').hidden=boot.queues.length===0;
    if (!preserve || ['读取队列失败', 'Cannot read queue'].includes($('#submit-state').textContent)) showMessage('#submit-error');
    $('#submit-state').textContent = name ? '正在读取设备能力' : boot.queues.length ? '请选择打印机' : '暂无可用打印机';
    setTone('#submit-state', name ? 'info' : 'warning');
    if (!preserve) workbench.setCapabilities(null);
    if (!name) return;
    const waiting=()=>{
      if(revision!==selecting)return;
      workbench.unavailable();
      $('#queue-state').textContent=driverWait;
      setTone('#queue-state','warning');
      $('#submit-state').textContent=driverWait;
      setTone('#submit-state','warning');
    };
    const timer=setTimeout(waiting,1500);
    try {
      const caps = capabilities ?? await api('printers/' + encodeURIComponent(name),{current:()=>revision===selecting});
      if (revision !== selecting) return;
      currentCaps = caps;
      if (caps.offline) {
        // Invalidate the stale scan without touching saved sharing preferences.
        discovered = discovered.filter(d => d.queue !== name);
        scannedAt = 0;
        boot.queues = boot.queues.filter(q => q.name !== name);
        boot.shared = boot.shared.filter(q => q !== name);
        workbench.setDeviceList(boot.queues, null);
        renderDevices();
        renderConnections();
        renderSharing();
        return selectQueue(null);
      }
      const record=discovered.find(d=>d.queue===name);
      const recent=Date.now()-scannedAt<30000;
      const state=caps.manual_gap?'USB 已连接':
        recent&&record?.state==='online'?'在线':'队列可用';
      $('#queue-state').removeAttribute('data-unavailable');
      setTone('#queue-state','success');
      const port=boot.local?caps.port:'';
      $('#queue-state').textContent=[port?.length<=18?port:'',state].filter(Boolean).join(' · ');
      $('#queue-state').title=[name,port,state].filter(Boolean).join(' · ');
      landscape = caps.landscape;
      const {forms,label}=mediaRule({kind:'model',caps,name,office});
      const q5=caps.manual_gap;
      readyQueue = name;
      const fingerprint=JSON.stringify([name,forms,caps.offline,label,caps.color,caps.duplex,landscape,q5]);
      if(!preserve || office || fingerprint!==capsKey || !workbench.ready()){
        workbench.setCapabilities({ ...caps, label, papers: forms }, preserve && !office);
        capsKey=fingerprint;
      }
      $('#submit-state').textContent = '可以打印';
      setTone('#submit-state', 'success');
    } catch (error) {
      if (revision !== selecting) return;
      if(error.status===503||error.name==='TimeoutError'){waiting();return;}
      workbench.unavailable();
      $('#queue-state').textContent='读取失败';
      setTone('#queue-state','danger');
      $('#submit-state').textContent = '读取队列失败';
      setTone('#submit-state','danger');
      showMessage('#submit-error', error.message);
    }finally{
      clearTimeout(timer);
      if(readingQueue===revision)readingQueue=null;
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
    const usable = boot.lan_enabled !== false && (!boot.local || boot.lan_host);
    const modeBadge = $('#lan-mode-badge');
    if (modeBadge) {
      if (boot.lan_enabled === false) {
        modeBadge.textContent = '仅本机模式';
        modeBadge.dataset.tone = 'muted';
      } else if (!usable) {
        modeBadge.textContent = '待检测局域网';
        modeBadge.dataset.tone = 'warning';
      } else if (boot.shared.length) {
        modeBadge.textContent = '局域网共享中';
        modeBadge.dataset.tone = 'success';
      } else {
        modeBadge.textContent = '尚未共享打印机';
        modeBadge.dataset.tone = 'warning';
      }
    }
    $('#copy-address').disabled = !usable;
    const qr = $('#lan-code');
    qr.hidden = !usable || !boot.shared.length;
    if (!usable) {
      $('#workspace-address').value = '';
      $('#connection-note').textContent = boot.lan_enabled === false ? '服务仅监听本机。使用安装程序启用局域网。' : '未检测到可用的局域网地址。';
    } else if (!qr.hidden) {
      const code=qrcode(0,'M');
      code.addData(url.href);
      code.make();
      qr.src=code.createDataURL(6,24);
      $('#connection-note').textContent='同一网络的手机扫码即可打印。';
    }
    select.replaceChildren(...boot.shared.map((name) => new Option(display(name), name)));
    if (boot.shared.includes(selected)) select.value = selected;
    $('#ipp-controls').hidden = !usable || !boot.shared.length;
    $('#ipp-empty').hidden = Boolean(boot.shared.length);
    if (boot.shared.length) fillIpp();
    else $('#ipp-address').value = '';
  }

  let inspectedName = '';
  let printers = new Map();

  function selectInspection(name) {
    inspectedName = name;
    for (const [key, row] of printers) row.button.setAttribute('aria-pressed', String(key === name));
    $('#inspected-name').textContent = name ? display(name) : '暂无可确认的设备';
    $('#maintenance-print').disabled = true;
    const caps = printers.get(name)?.caps;
    inspectMaintenanceDevice(name, caps);
    if (!caps) {
      $('#maintenance-status').textContent = name ? '状态待确认' : '';
      $('#device-advice').textContent = name ? '请刷新状态后重试。' : '展开其他队列可检查连接状态。';
    }
  }

  async function readQueue(name,row) {
    if (row.pending) return;
    row.pending = true;
    const current = () => printers.get(name) === row && activePage === 'maintenance';
    try {
      row.caps = await api('printers/'+encodeURIComponent(name),{current});
    } catch {
      row.caps = null;
    } finally { row.pending = false; }
    if (!current()) return;
    const {other,label} = queueStatus(row.caps);
    row.badge.textContent = row.caps ? label : '状态待确认';
    row.badge.dataset.tone = other ? 'muted' : 'success';
    const list = $(other ? '#other-list' : '#maintenance-list');
    const previousList = row.button.parentElement;
    if (previousList !== list) list.append(row.button);
    const count = $('#other-list').childElementCount;
    $('#other-summary').textContent = '其他 Windows 队列（'+count+'） · 未连接或待确认';
    $('#other-queues').hidden = !count;
    if (inspectedName === name) {
      if (other && list !== previousList) $('#other-queues').open = true;
      selectInspection(name);
    } else if (!inspectedName && !other) {
      const preferred = printers.get(selection);
      if (name === selection || !preferred?.pending) selectInspection(name);
    } else if (!inspectedName && name === selection) {
      const first = $('#maintenance-list').firstElementChild;
      if (first) selectInspection(first.value);
    }
  }

  function renderMaintenance() {
    const queues = boot.local ? boot.installed : [];
    printers = new Map();
    $('#maintenance-list').replaceChildren();
    $('#other-list').replaceChildren();
    $('#other-queues').open = false;
    $('#other-queues').hidden = !queues.length;
    $('#other-summary').textContent = '正在检查 Windows 队列…';
    $('#maintenance-device').hidden = !queues.length;
    $('#maintenance-empty').hidden = Boolean(queues.length);
    $('#maintenance-empty').textContent = '暂无已安装的打印机。请在 Windows 设置中添加设备后刷新。';
    selectInspection('');
    for (const {name} of queues) {
      const button = makeButton('', () => selectInspection(name));
      button.value = name;
      button.setAttribute('aria-pressed','false');
      const badge = element('span','读取中…','pill');
      button.append(element('strong',display(name)),badge);
      $('#other-list').append(button);
      printers.set(name,{button,badge});
    }
    for (const [name,row] of printers) void readQueue(name,row);
  }

  function inspectMaintenanceDevice(name,caps) {
    maintainedDevice = undefined;
    const q5 = Boolean(caps?.manual_gap);
    $('#live-calibration').hidden = !q5 || !boot?.local_management;
    $('#q5-diagnostics').hidden = !q5 || name !== 'HPRT Q5';
    $('#probe-calibration').hidden = Boolean(boot?.local_management);
    if (!q5) $('#q5-diagnostics').open = false;
    $('#calibrate-q5').disabled = true;
    $('#maintenance-facts').hidden = true;
    $('#maintenance-test-page').hidden = true;
    showMessage('#maintenance-error');
    if (!caps) return;
    const status = $('#maintenance-status');
    $('#device-advice').textContent='';
    try {
      const paper = caps.papers.find(({ id }) => id === caps.default_paper)?.name;
      const size = caps.width > 0 && caps.height > 0
        ? dimensions.format(caps.width) + ' × ' + dimensions.format(caps.height) + ' mm' : '';
      $('#maintenance-paper').textContent = paper || size || '未报告';
      $('#maintenance-port').textContent = caps.port || '未报告';
      $('#maintenance-color').textContent = caps.color ? '支持' : '驱动未报告支持';
      $('#maintenance-duplex').textContent = caps.duplex ? '支持' : '驱动未报告支持';
      status.textContent = queueStatus(caps).label;
      status.dataset.state = caps.offline ? 'offline' : queueStatus(caps).other ? 'unconfirmed' : 'online';
      if (caps.reason) status.textContent=caps.reason;
      const advice={'设备离线':'检查电源和 USB 或网络连接。','卡纸':'按设备提示清除卡纸后合盖。','缺纸':'补充匹配尺寸的纸张。','队列暂停':'在 Windows 打印队列中恢复打印。','USB 未连接':'重新连接原 USB 端口。','USB 连接待确认':'请核对设备与原 USB 端口的对应关系。','脱机使用':'在 Windows 中关闭脱机使用。','机盖打开':'请合上机盖。'};
      $('#device-advice').textContent='队列 '+(caps.queued??0)+' 项 · '+(caps.supplies??'驱动未报告耗材警告')+'。'+(advice[caps.reason]??(caps.offline?'请查看设备面板。':''))+' 每 15 秒检查一次。';
      const paperId = q5 ? null : a4Paper(caps);
      maintainedDevice = { name, caps, paperId };
      const available = !caps.offline && boot.queues.some(q => q.name === name);
      $('#maintenance-print').disabled = !available;
      $('#maintenance-facts').hidden = false;
      $('#maintenance-test-page').hidden = !available || paperId === null;
      $('#calibrate-q5').disabled = calibrating || !q5 || caps.offline || !boot.local_management;
    } catch (error) {

      if(error.status===503||error.name==='TimeoutError'){status.textContent=driverWait;return;}
      status.textContent = '状态待确认';
      showMessage('#maintenance-error', '无法读取驱动状态。' + error.message);
    }
  }

  function choose(name){
    return selectQueue(name);
  }
  function openPrintQueue(name) {
    $('#device-select').value = name;
    void choose(name);
    location.hash = 'print';
  }

  function remark(name){
    const dialog=$('#alias-dialog');
    $('#alias-queue').textContent=name;
    $('#alias').value=alias(name);
    $('#alias-cancel').onclick=()=>dialog.close('cancel');
    dialog.returnValue='cancel';
    dialog.onclose=()=>{
      if(dialog.returnValue!=='save')return;
      if(!save('alias:'+name,$('#alias').value.trim()))return showMessage('#device-error','浏览器未允许保存备注。');
      renderDevices();renderSharing();renderManagement();renderConnections();
      workbench.setDeviceList(boot.queues,selection);
    };
    dialog.showModal();
  }
  function renderDevices() {
    const foundByQueue = new Map(discovered.filter((device) => device.queue).map((device) => [device.queue, device]));
    const nodes = boot.queues.map((queue) => {
      const row = element('div', '', 'live-row');
      const actions = element('div', '', 'live-actions');
      const device = foundByQueue.get(queue.name);
      const icon=element('span','','feature-icon');
      workbench.icon(icon, isLabelQueue(queue, device) ? 'tag' : 'printer');
      const info=element('div','','live-job-info');
      const titleLine=element('div','','device-title-line');
      titleLine.append(element('strong',display(queue.name)));
      if(queue.name===selection){
        const activeBadge=element('span','当前使用','pill pill-compact');
        activeBadge.dataset.tone='info';
        titleLine.append(activeBadge);
      }
      info.append(titleLine);
      const details=[device?.source==='LAN'?'局域网':device?.source,device?.detail,
        boot.shared.includes(queue.name)?'已共享':''].filter(Boolean);
      if(details.length)info.append(element('small',details.join(' · '),'muted'));
      if (device) actions.append(deviceStatus(device));
      const edit=makeButton('备注',()=>remark(queue.name));
      edit.className='text-button press';
      actions.append(edit,makeButton('选择', () => openPrintQueue(queue.name)));
      row.append(icon,info,actions);
      return row;
    });
    $('#live-device-list').replaceChildren(...nodes);
    $('#live-device-empty').hidden = nodes.length > 0;
  }

  function deviceStatus(device) {
    const text = { online: '在线', offline: '离线', unconfirmed: '待确认' }[device.state];
    const badge = element('span', text ?? '待确认', 'pill device-status');
    badge.dataset.state = device.state;
    badge.dataset.tone = device.state === 'online' ? 'success' : device.state === 'offline' ? 'danger' : 'warning';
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

    const button = $('#refresh-devices');
    button.disabled = true;
    button.textContent = '正在扫描…';
    $('#discovery-status').textContent = '正在查找 USB 和局域网打印机…';
    try {
      const result = await api('discovery', { method: 'POST' });
      discovered = result.devices;
      scannedAt = Date.now();
      const available = discovered.filter((device) => !device.queue && device.state === 'online');
      $('#discovered-device-list').replaceChildren(...available.map(deviceRow));
      const description = available.length
        ? '找到 ' + available.length + ' 台未添加的设备，选择要添加的一台。'
        : '本次没有找到新的 USB 或局域网打印机。';
      $('#discovery-status').textContent = [description, ...result.notes].join(' ');
    } catch (error) {
      discovered = [];
      scannedAt = 0;
      $('#discovered-device-list').replaceChildren();
      $('#discovery-status').textContent = error.message;
    } finally {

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
          await connect(false,true);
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
    $('#sharing-unavailable').textContent=boot.lan_enabled===false?'当前为仅本机模式。':'请从主机桌面快捷方式打开工作台。';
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
      const meta=element('div','','share-choice-meta');
      meta.append(element('strong',display(queue.name)));
      item.append(meta, input);
      return item;
    });
    $('#share-choices').replaceChildren(...choices);
    syncSharing();
  }

  async function reportIsolated(){
    try{
      const {count,bytes}=await api('isolated');
      showMessage('#isolated-info',count?'未登记原件 '+count+' 个，合计 '+Math.ceil(bytes/1024)+' KB。隔离 24 小时后自动清除。':'');
    }catch{showMessage('#isolated-info','暂时无法读取隔离原件数量。');}
  }
  function renderManagement() {
    if(activePage==='maintenance'&&boot.local_management&&boot.visual_crop)void reportIsolated();
    $('#data-info').hidden=$('#service-info').hidden=!boot.local_management;
    $('#version-info').textContent='服务 v'+(boot.version ?? '旧版')+' · 网页 v'+document.querySelector('meta[name="application-version"]').content.replace(/^yewu-/,'');
    if(boot.recovery) showMessage('#config-result',boot.recovery);
    syncSharing();
  }

  function syncSharing() {
    $('#sharing-state').textContent = boot.shared.length ? '已共享 ' + boot.shared.length + ' 台' : '未共享';
    for (const input of document.querySelectorAll('#share-choices input')) {
      input.checked = boot.shared.includes(input.value);
      input.disabled = savingSharing || !boot.local_sharing;
    }
  }

  function applySharing(settings) {
    boot.shared = settings.shared.filter(name => boot.queues.some(queue => queue.name === name));
    renderDevices();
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

  const jobRange=job=>job.view.range;
  function renderJobs(items) {
    const visible = reports.update(items).filter((item) => item.view.active !== history);
    $('#jobs-empty-panel').hidden = visible.length > 0;
    const list = $('#job-list');
    list.hidden = visible.length === 0;
    list.replaceChildren(...visible.map((job) => {
      const row = element('div', '', 'live-row');
      const info = element('div', '', 'live-job-info');
      const date = new Date(job.created * 1000).toLocaleString('zh-CN', { month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit' });
      const detail = [display(job.printer), jobRange(job), job.copies + ' 份', date];
      if(job.usage)detail.push(job.usage.sides+' 面 · 预计 '+job.usage.sheets+' 张');
      if (job.windows_id !== null) detail.push('Windows #' + job.windows_id);
      info.append(element('strong', job.filename), element('small', detail.join(' · '), 'muted'));
      if (job.error) info.append(element('small', job.view.issue, 'muted'));
      const actions = element('div', '', 'live-actions');
      const pill = element('span', job.view.label, 'pill');
      pill.dataset.tone = jobTone(job.status);
      actions.append(pill);
      for (const [label, action] of job.view.actions) {
        actions.append(makeButton(label, (event) => void jobAction(event.currentTarget, job, action)));
      }
      row.append(info, actions);
      return row;
    }));
  }

  async function loadJobs() {
    if (!boot || actionsInFlight.size || (!alerts.waiting && (activePage!=='jobs'||document.hidden))) return;
    const revision = ++jobsReading;
    try {
      const items = await api('jobs');
      if (jobsReading !== revision)return;
      if(alerts.waiting)alerts.update(items);
      if (activePage === 'jobs') renderJobs(items);
    } catch (error) {
      if (jobsReading === revision) showMessage('#job-action-error', error.message);
    }
  }

  async function jobAction(button, job, action) {
    if(actionsInFlight.has(job.id)) return;
    if(action==='reprint' && !await confirmDialog({title:'确认重打任务',message:'重打「'+job.filename+'」 · '+jobRange(job)+' · '+job.copies+' 份 · '+job.printer+'？请先核对已出纸的份数。',okText:'确认重打'})) return;
    actionsInFlight.add(job.id);
    button.disabled=true;
    showMessage('#job-action-error');
    try {
      let body={};
      if(action==='reprint'){
        if(!retryIds.has(job.id)) retryIds.set(job.id,requestId());
        body={request_id:retryIds.get(job.id)};
      }
      const updated=await api('jobs/'+job.id+'/'+action,{method:'POST',body});
      if(action==='reprint'){
        retryIds.delete(job.id);
        received([updated.id]);showMessage('#receipt','已接收重打请求 · '+job.filename);
        document.querySelector('[data-job-filter="active"]').click();
      }
    }catch(error){
      showMessage('#job-action-error',error.message+(action==='reprint'?' 请先核对任务，当前页面再次重试会沿用原编号。':''));
    }finally{actionsInFlight.delete(job.id);button.disabled=false;void loadJobs();}
  }

  async function submit(files,settings) {
    if(sending||!selection||selection!==settings.printer||selection!==readyQueue)return;
    if(!boot.page_copies&&files.some(f=>f.page_copies)&&!settings.options.trial){
      showMessage('#submit-error','请更新主机后使用逐页份数。');return;
    }
    if(settings.options.collate!=null&&!boot.collate){
      showMessage('#submit-error','请先更新打印服务，以支持多份打印顺序。');return;
    }
    if(!boot.page_crops && files.some(f=>f.page_crops)){
      showMessage('#submit-error','主机不支持分页面裁剪，请先更新打印服务。');return;
    }
    if(!boot.visual_crop && files.some(f=>f.crop)){
      showMessage('#submit-error','主机需要 v1.8.0 才能应用裁剪。');return;
    }
    if(!boot.layout_v2 && (settings.options.trim||settings.options.auto_rotate||settings.options.nup>1)){
      showMessage('#submit-error','请先将主机升级到 v1.4.0。');return;
    }
    sending=true;
    workbench.refresh();
    showMessage('#submit-error');
    try{
      const count=await sender.send(files,settings);
      if(!count)return;
      showMessage('#receipt',count<0?'已核对回执，未重复提交。':(settings.options.trial?'试打 · ':'')+'服务已接收 '+count+' 个文件 · '+settings.printer+'。已交付的任务可在历史中查看。');
      document.querySelector('[data-job-filter="active"]').click();
      location.hash='jobs';
    }catch(error){showMessage('#submit-error',error.message);showMessage('#receipt','提交中断，请核对本批次状态。');}
    finally{sending=false;$('#submit-state').textContent='可以打印';workbench.refresh();}
  }

  $('#refresh-devices').addEventListener('click', async () => {
    await connect(false,true);
  });
  $('#refresh-maintenance').addEventListener('click', async (event) => {
    const button = event.currentTarget;
    button.disabled = true;
    try { await connect(); }
    finally { button.disabled = false; }
  });
  $('#maintenance-print').addEventListener('click', () => {
    const name = inspectedName;
    if (name && boot.queues.some(q => q.name === name)) openPrintQueue(name);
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
    if (!boot?.local_management || !maintainedDevice?.caps.manual_gap || calibrating) return;
    if (!await confirmDialog({title:'标签间隙校准',message:'开始 Q5 间隙校准？打印机会自动走纸。',okText:'开始校准'})) return;
    const button = event.currentTarget;
    calibrating = true;
    button.disabled = true;
    showMessage('#calibrate-message', '正在校准…');
    try {
      const result = await api('q5/calibrate', { method: 'POST', body:{printer:maintainedDevice.name} });
      showMessage('#calibrate-message', 'Windows 已接收校准作业 #' + result.windows_id + '。请等走纸停止后再打印。');
    } catch (error) {
      showMessage('#calibrate-message', error.message);
    } finally {
      calibrating = false;
      button.disabled = !maintainedDevice?.caps.manual_gap || maintainedDevice.caps.offline;
    }
  });
  function preferences(){
    const data={};
    for(const key of Object.keys(localStorage)){
      if(key==='yewu:templates'||key.startsWith('yewu:presets:')||key.startsWith('yewu:settings:'))data[key]=JSON.parse(localStorage.getItem(key));
    }
    return data;
  }
  $('#export-config').onclick=async()=>{
    try{
      const data=presetRule({kind:'export',settings:await api('settings'),preferences:preferences()});
      const a=document.createElement('a');
      a.href=URL.createObjectURL(new Blob([data],{type:'application/json'}));
      a.download='YewuPrint-config.json';a.click();
      setTimeout(()=>URL.revokeObjectURL(a.href),10000);
      showMessage('#config-result','已导出设备偏好、模板和共享名单，不含文件和任务。');
    }catch(err){showMessage('#config-result',err.message);}
  };
  $('#import-config').onclick=()=>$('#config-file').click();
  $('#config-file').onchange=async event=>{
    const file=event.target.files[0];event.target.value='';
    if(!file || !boot?.local_management)return;
    const control=$('#import-config');control.disabled=true;
    try{
      if(file.size>524288)throw Error('配置文件过大。');
      const {settings,preferences:prefs,prompt}=presetRule({
        kind:'import',text:await file.text(),queues:boot.installed.map(q=>q.name)
      });
      if(!await confirmDialog({title:'确认导入配置',message:prompt,okText:'导入配置'}))return;
      const before=preferences();
      try{
        for(const [key,v] of Object.entries(prefs))localStorage.setItem(key,JSON.stringify(v));
        applySharing(await api('settings',{method:'PUT',body:settings}));
      }catch(error){
        for(const k of Object.keys(prefs)) if(Object.hasOwn(before,k))localStorage.setItem(k,JSON.stringify(before[k]));else localStorage.removeItem(k);
        throw error;
      }
      showMessage('#config-result','配置已导入。重新选择打印机即可应用偏好。');
      renderSharing();renderManagement();
    }catch(err){showMessage('#config-result','配置未完全导入，请核对共享名单。'+err.message);}
    finally{control.disabled=false;}
  };
  $('#check-update').onclick=async event=>{
    const button=event.currentTarget;
    button.disabled=true;
    showMessage('#update-result','正在查询 GitHub…');
    try {
      const res=await fetch('https://api.github.com/repos/zzz281-cn/YewuPrint/releases/latest',
        {credentials:'omit',referrerPolicy:'no-referrer',signal:AbortSignal.timeout(10000)});
      if (!res.ok) throw Error();
      const tag=(await res.json()).tag_name;
      if(!/^v?\d+\.\d+\.\d+$/.test(tag)) throw Error();
      const newer=tag.replace(/^v/,'').localeCompare(boot.version,'en',{numeric:true})>0;
      showMessage('#update-result',newer?'可升级到 '+tag+'。运行安装包内的「一键更新.cmd」，确认后自动下载并校验。':'当前版本已是最新或高于公开版本。');
    } catch {showMessage('#update-result','暂时无法检查，请直接访问发布页。');}
    finally {button.disabled=false;}
  };
  $('#purge').onclick=async()=>{
    if(!await confirmDialog({title:'清除已结束任务原件',message:'清除所有已结束任务的原文件？清除后不能重打，任务记录会保留。',okText:'确认清除',danger:true}))return;
    try {const result=await api('purge',{method:'POST'});showMessage('#purge-result','已清除 '+result.removed+' 个文件。');if(boot.visual_crop)void reportIsolated();}
    catch(error){showMessage('#purge-result',error.message);}
  };
  for (const button of document.querySelectorAll('[data-job-filter]')) {
    button.addEventListener('click', () => { history = button.dataset.jobFilter === 'history'; void loadJobs(); });
  }
  setInterval(() => void loadJobs(), 3000);
  async function refreshStatus() {
    if (readingQueue || updating || sending || activePage !== 'print' || document.hidden) return;
    if (!boot) {
      updating = true;
      try { await connect(true); } finally { updating = false; }
      return;
    }
    updating = true;
    const revision = selecting;
    try {
      const info = await connectedSnapshot(await api('bootstrap'));
      if (revision !== selecting || sending || activePage !== 'print') return;
      const name = chooseQueue(info, selection, boot.instance_id !== info.instance_id);
      boot = info;
      $('#service-mode').textContent = '服务已连接';
      setServiceStatus('online');
      workbench.setDeviceList(info.queues, name);
      if (!name) {
        if (selection) await selectQueue(null);
        else {
          $('#choose-printer').hidden=!info.queues.length;
          $('#send-print').hidden=!!info.queues.length;
          $('#submit-state').textContent = info.queues.length ? '请选择打印机' : '暂无可用打印机';
          setTone('#submit-state','warning');
        }
        return;
      }
      if(revision===selecting && activePage==='print') await selectQueue(name);
    } catch {
      if (revision === selecting) {
        workbench.setDeviceList([], null);
        await selectQueue(null);
        workbench.unavailable();
        $('#queue-state').textContent='状态未知';
        setTone('#queue-state','warning');
        $('#service-mode').textContent = '等待重新连接';
        setServiceStatus('reconnecting');
        $('#submit-state').textContent = '等待重新连接';
        setTone('#submit-state','warning');
      }
    } finally { updating = false; }
  }
  document.addEventListener('visibilitychange', ()=>{void loadJobs();void refreshStatus();});
  setInterval(refreshStatus, 12000);
  setInterval(() => {
    if (boot && !document.hidden && !savingSharing && !adding && !sending &&
        (activePage === 'devices' || activePage === 'connect')) void connect(false,true);
  }, 30000);
  setInterval(()=>{
    if(activePage!=='maintenance'||document.hidden||!boot?.local_management||calibrating)return;
    for (const [name,row] of printers) void readQueue(name,row);
  },15000);
  void connect(true);
  return {
    status:sender.status,
    restore:(entries,printer=selection)=>sender.restore(entries,printer),
    original:sender.original,
    hasTrial:sender.hasTrial,
    forget:sender.forget,
    get pageSelection() { return Number(boot?.version?.split('.')[0])>=1; },
    get driverLayout() { return boot?.driver_layout; },
    layout(name, query) { return api('printers/' + encodeURIComponent(name) + '/layout?' + query); },
    get online() { return Boolean(boot); },
    get caps() { return currentCaps; },
    get landscape() { return landscape; },
    get sending() { return sending; },
    selectQueue:choose,
    submit,
    showPage(page) {
      activePage = page;
      if (page === 'print' && boot) void refreshStatus();
      void loadJobs();
      if (page === 'connect' && boot) void connect();
      if (page === 'maintenance' && boot) void connect();
      if (page === 'devices' && boot) void connect();
    },
  };
}
