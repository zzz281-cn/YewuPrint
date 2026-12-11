import { mountMaintenance } from './maintenance.js';
import { mountProduct } from './product.js';

const $ = (selector) => document.querySelector(selector);
const $$ = (selector) => [...document.querySelectorAll(selector)];

const paths = {
  printer: '<path d="M6 9V3h12v6M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2"/><rect x="6" y="14" width="12" height="7" rx="1"/>',
  file: '<path d="M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9zM14 3v6h6M8 13h8m-8 4h5"/>',
  sliders: '<path d="M5 3v5m0 4v9m7-18v10m0 4v4m7-18v4m0 4v10M2 8h6m1 9h6m1-10h6"/>',
  upload: '<path d="M12 16V4m-5 5 5-5 5 5M4 15v4a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-4"/>',
  portrait: '<rect x="6" y="3" width="12" height="18" rx="2"/>',
  landscape: '<rect x="3" y="6" width="18" height="12" rx="2"/>',
  tag: '<path d="M4 8V5h16v3M4 16v3h16v-3M8 8v8m4-8v8m4-8v8"/>',
  jobs: '<path d="M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01"/>',
  link: '<path d="M10 13a4 4 0 0 0 5.66 0l3-3A4 4 0 0 0 13 4.34l-2 2m2 4.66a4 4 0 0 0-5.66 0l-3 3A4 4 0 0 0 10 19.66l2-2"/>',
  copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',
  menu: '<path d="M4 6h16M4 12h16M4 18h16"/>',
  tools: '<path d="M7 21 3 17l8.5-8.5a5 5 0 0 1 6-6l-3.2 3.2 3 3L20.5 5.5a5 5 0 0 1-6 6z"/>',
  close: '<path d="m6 6 12 12M18 6 6 18"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  minus: '<path d="M5 12h14"/>',
  down: '<path d="m7 10 5 5 5-5"/>',
  right: '<path d="m10 6 6 6-6 6"/>',
  left: '<path d="m14 6-6 6 6 6"/>',
};

function setIcon(element, name) {
  element.innerHTML = '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' + paths[name] + '</svg>';
}

for (const element of $$('[data-icon]')) setIcon(element, element.dataset.icon);

const papers = {
  office: [
    { id: 'a4', name: 'A4', width: 210, height: 297 },
    { id: 'a5', name: 'A5', width: 148, height: 210 },
    { id: 'letter', name: 'Letter', width: 215.9, height: 279.4 },
  ],
  label: [
    { id: 'label-100-30', name: '100 × 30 mm', width: 100, height: 30 },
    { id: 'label-100-150', name: '100 × 150 mm', width: 100, height: 150 },
    { id: 'label-60-40', name: '60 × 40 mm', width: 60, height: 40 },
    { id: 'custom', name: '自定义尺寸', width: 100, height: 30 },
  ],
};

const controls = {
  device: $('#device-select'),
  media: $('#media-select'),
  width: $('#media-width'),
  height: $('#media-length'),
  rotation: $('#rotation'),
  scaling: $('#scaling'),
  gap: $('#label-gap'),
  x: $('#offset-x'),
  y: $('#offset-y'),
  zoom: $('#preview-zoom'),
  copies: $('#copies'),
  previous: $('#prev-page'),
  next: $('#next-page'),
  remove: $('#remove-file'),
};

const sheetViewport = $('#sheet-viewport');
const printGrid = $('.print-grid');
const sheet = $('#sheet-frame');
const canvas = $('#document-canvas');
const fileInput = $('#file-input');
const dropZone = $('#drop-zone');
const previewMessage = $('#preview-message');
const fileError = $('#file-error');
const directions = $$('[data-direction]');
let orientation = 'portrait';
let activePage = 1;
let openedFile;
let preview;
let fileChange = 0;
let drawing = 0;
let loading = false;
let displayedSource;
let displayedPage;
let profile = 'office';
let installedPapers = [];
let product;
let canPrint = false;
let manualGap = false;

const clamp = (value, min, max, fallback) => Number.isFinite(value) ? Math.min(max, Math.max(min, value)) : fallback;
const copies = () => Math.round(clamp(controls.copies.valueAsNumber, 1, 99, 1));
const millimeters = new Intl.NumberFormat('zh-CN', { maximumFractionDigits: 1 });
const offset = (axis) => Number(clamp(controls[axis].valueAsNumber, -50, 50, 0).toFixed(1));
const gapAllowed = (paper) => product?.online ? manualGap && paper.custom : paper.label;
const labelGap = (paper) => gapAllowed(paper) ? Number(controls.gap.value) : null;

function currentPaper() {
  const label = profile === 'label';
  const options = installedPapers.length ? installedPapers : papers[profile];
  const media = options.find((entry) => entry.id === controls.media.value) ?? options[0];
  let width = media.width;
  let height = media.height;
  if (media.id === 'custom') {
    width = clamp(controls.width.valueAsNumber, 20, 104, width);
    height = clamp(controls.height.valueAsNumber, 20, 200, height);
  }
  if (!label && orientation === 'landscape') [width, height] = [height, width];
  return { id: media.id, width, height, label, name: media.name, custom: media.id === 'custom' };
}

function chooseDevice(kind) {
  if (product?.online) {
    void product.selectQueue(kind);
    return;
  }
  profile = kind;
  controls.device.value = kind;
  controls.media.replaceChildren(...papers[kind].map((paper) => new Option(paper.name, paper.id)));
  setProfile(kind);
  resetSettings();
}

function setProfile(kind) {
  profile = kind;
  const label = profile === 'label';
  $('#office-direction').hidden = label;
  $('#label-direction').hidden = !label;
  $('#direction-label').textContent = label ? '内容旋转' : '方向';
  setIcon($('#device-icon'), label ? 'tag' : 'printer');
}

function resetSettings() {
  controls.media.selectedIndex = 0;
  controls.width.value = '100';
  controls.height.value = '30';
  controls.rotation.value = '0';
  controls.scaling.value = 'fit';
  $('#color').value = '';
  $('#duplex').value = '';
  controls.copies.value = '1';
  controls.gap.value = '2';
  controls.x.value = controls.y.value = '0';
  setDirection(product?.landscape ? 'landscape' : 'portrait');
}

function setDirection(direction) {
  orientation = direction;
  for (const button of directions) {
    button.setAttribute('aria-pressed', String(button.dataset.direction === orientation));
  }
  refresh();
}

function refresh() {
  const paper = currentPaper();
  const measurement = millimeters.format(paper.width) + ' × ' + millimeters.format(paper.height) + ' mm';
  const angle = paper.label ? Number(controls.rotation.value) : 0;
  const gap = labelGap(paper);
  $('#custom-media').hidden = !paper.custom;
  $('#gap-field').hidden = controls.gap.disabled = !gapAllowed(paper);
  $('#stage-format').textContent = paper.label ? '标签 · ' + angle + '°' : paper.name + (orientation === 'portrait' ? ' · 纵向' : ' · 横向');
  $('#stage-size').textContent = measurement + (gap === null ? '' : ' · 间隙 ' + gap + ' mm');
  $('#sample-label-size').textContent = measurement;
  $('#settings-summary').textContent = (paper.label ? measurement : paper.name)
    + (preview ? ' · ' + preview.pages + ' 页' : '') + ' · ' + copies() + ' 份';
  $('#feed-indicator').hidden = !paper.label;
  $('#preview-kind').textContent = openedFile ? '文件预览' : '示例文档';
  $('#page-count').textContent = activePage + ' / ' + (preview?.pages ?? 1);
  controls.previous.disabled = !preview || activePage <= 1 || loading;
  controls.next.disabled = !preview || activePage >= preview.pages || loading;
  controls.remove.hidden = !openedFile && !loading;
  $('#pick-file').textContent = openedFile || loading ? '更换文件' : '选择文件';
  $('#filename').textContent = openedFile?.name ?? '将文件拖到这里';
  $('#file-meta').textContent = openedFile ? describeFile(openedFile) : 'PDF、PNG 或 JPEG · 支持粘贴图片';
  $('#copy-minus').disabled = copies() <= 1;
  $('#copy-plus').disabled = copies() >= 99;
  $('#send-print').disabled = !openedFile || !preview || loading || !canPrint || Boolean(product?.sending);
  if (sheetViewport.clientWidth > 32 && sheetViewport.clientHeight > 32) updateSheet(paper, angle, gap);
}

function updateSheet(paper, angle, gap) {
  const ratio = Math.min((sheetViewport.clientWidth - 32) / paper.width,
    (sheetViewport.clientHeight - 32) / (paper.height + (gap ?? 0))) * Number(controls.zoom.value);
  const width = Math.max(1, Math.floor(paper.width * ratio));
  const height = Math.max(1, Math.floor(paper.height * ratio));
  const x = offset('x');
  const y = offset('y');
  sheet.style.setProperty('--paper-width', width + 'px');
  sheet.style.setProperty('--paper-height', height + 'px');
  sheet.style.setProperty('--gap-height', (gap ?? 0) * ratio + 'px');
  sheet.style.setProperty('--offset-x', x * width / paper.width + 'px');
  sheet.style.setProperty('--offset-y', y * height / paper.height + 'px');
  sheet.style.setProperty('--sample-rotation', angle + 'deg');
  $('#sheet-gap').hidden = !(gap > 0);
  $('#sample-office').hidden = Boolean(preview) || paper.label;
  $('#sample-label').hidden = Boolean(preview) || !paper.label;
  if (loading) {
    drawing++;
    showPreviewMessage('正在读取文件…');
  } else if (preview) {
    showPreviewMessage('');
    drawPage(preview, activePage, paper, angle, width, height, x, y);
  } else {
    drawing++;
    displayedSource = undefined;
    displayedPage = undefined;
    canvas.hidden = true;
    showPreviewMessage('');
  }
}

function showPreviewMessage(message) {
  sheet.style.visibility = message ? 'hidden' : 'visible';
  previewMessage.textContent = message;
  previewMessage.hidden = !message;
}

async function drawPage(source, page, paper, angle, width, height, x, y) {
  const ticket = ++drawing;
  if (displayedSource !== source || displayedPage !== page) canvas.hidden = true;
  try {
    const content = await source.page(page);
    if (ticket !== drawing) return;
    const density = Math.min(window.devicePixelRatio || 1, 3, 4096 / Math.max(width, height));
    canvas.width = Math.round(width * density);
    canvas.height = Math.round(height * density);
    const context = canvas.getContext('2d');
    const sideways = angle % 180 !== 0;
    const horizontal = canvas.width / (sideways ? content.height : content.width);
    const vertical = canvas.height / (sideways ? content.width : content.height);
    const scaling = controls.scaling.value;
    const scale = scaling === 'actual' ? canvas.width / paper.width
      : scaling === 'fill' ? Math.max(horizontal, vertical)
      : Math.min(horizontal, vertical);
    const imageWidth = content.width * scale;
    const imageHeight = content.height * scale;
    context.translate(
      canvas.width / 2 + x * canvas.width / paper.width,
      canvas.height / 2 + y * canvas.height / paper.height,
    );
    context.rotate(angle * Math.PI / 180);
    context.drawImage(content.bitmap, -imageWidth / 2, -imageHeight / 2, imageWidth, imageHeight);
    displayedSource = source;
    displayedPage = page;
    canvas.hidden = false;
  } catch {
    if (ticket === drawing) showPreviewMessage('此页无法预览，请尝试其他页面或更换文件。');
  }
}

function describeFile(file) {
  const size = file.size >= 1048576 ? (file.size / 1048576).toFixed(1) + ' MB' : Math.max(1, Math.round(file.size / 1024)) + ' KB';
  return (preview?.pages ?? 1) + ' 页 · ' + size;
}

async function openImage(file) {
  const url = URL.createObjectURL(file);
  try {
    const bitmap = new Image();
    bitmap.src = url;
    await bitmap.decode();
    const content = { bitmap, width: bitmap.naturalWidth * 25.4 / 96, height: bitmap.naturalHeight * 25.4 / 96 };
    return { pages: 1, page: async () => content, dispose: () => {} };
  } finally {
    URL.revokeObjectURL(url);
  }
}

function showFileError(message) {
  fileError.textContent = message;
  fileError.hidden = !message;
}

async function selectFile(file) {
  if (!file) return;
  const isPdf = file.type === 'application/pdf' || /\.pdf$/i.test(file.name);
  const isImage = ['image/png', 'image/jpeg'].includes(file.type) || /\.(png|jpe?g)$/i.test(file.name);
  if (!isPdf && !isImage) return showFileError('请选择 PDF、PNG 或 JPEG 文件。');
  if (!file.size || file.size > 48 * 1024 * 1024) return showFileError('请选择小于或等于 48 MB 的非空文件。');
  const ticket = ++fileChange;
  showFileError('');
  loading = true;
  refresh();
  try {
    let next;
    if (isPdf) {
      const { openPdf } = await import('./documents.js');
      next = await openPdf(file);
    } else {
      next = await openImage(file);
    }
    if (ticket !== fileChange) {
      void Promise.resolve(next.dispose()).catch(() => {});
      return;
    }
    const previous = preview;
    const readPage = next.page;
    let cachedNumber;
    let cachedPage;
    preview = {
      ...next,
      page(number) {
        if (number !== cachedNumber) {
          cachedNumber = number;
          cachedPage = readPage(number);
        }
        return cachedPage;
      },
    };
    openedFile = file;
    activePage = 1;
    void Promise.resolve(previous?.dispose()).catch(() => {});
  } catch {
    if (ticket === fileChange) showFileError('文件无法打开。请确认文件有效，且 PDF 未使用密码保护。');
  } finally {
    if (ticket === fileChange) {
      loading = false;
      refresh();
    }
  }
}

function previewA4Test(paper) {
  $('[data-print-view="preview"]').click();
  controls.media.value = paper;
  setDirection('portrait');
  const test = document.createElement('canvas');
  test.width = Math.round(210 * 96 / 25.4);
  test.height = Math.round(297 * 96 / 25.4);
  const ink = test.getContext('2d');
  const inset = 46;
  const right = test.width - inset;
  const bottom = test.height - inset;
  ink.fillStyle = '#fff';
  ink.fillRect(0, 0, test.width, test.height);
  ink.strokeStyle = '#000';
  ink.strokeRect(inset, inset, right - inset, bottom - inset);
  ink.fillStyle = '#000';
  ink.font = '600 32px system-ui, sans-serif';
  ink.fillText('A4 打印测试页', 76, 116);
  ink.font = '16px system-ui, sans-serif';
  ink.fillText('页坞打印 · 210 × 297 mm', 76, 151);

  ink.font = '600 20px system-ui, sans-serif';
  ink.fillText('线条与文字', 76, 239);
  for (const [index, width] of [1, 2, 3, 4].entries()) {
    ink.fillRect(76, 270 + index * 22, test.width - 152, width);
  }
  ink.font = '16px system-ui, sans-serif';
  ink.fillText('0123456789　ABCDEFGHIJKLMNOPQRSTUVWXYZ', 76, 388);
  ink.font = '600 20px system-ui, sans-serif';
  ink.fillText('灰阶', 76, 489);
  const blockWidth = (test.width - 152) / 6;
  for (const [index, shade] of [0, 51, 102, 153, 204, 255].entries()) {
    const x = 76 + index * blockWidth;
    ink.fillStyle = 'rgb(' + shade + ' ' + shade + ' ' + shade + ')';
    ink.fillRect(x, 520, blockWidth, 68);
    ink.strokeRect(x, 520, blockWidth, 68);
  }
  ink.fillStyle = '#000';
  ink.font = '16px system-ui, sans-serif';
  ink.fillText('核对边框是否完整、线条是否断开、灰阶能否区分。', 76, bottom - 28);

  const revision = fileChange;
  test.toBlob((blob) => {
    if (revision !== fileChange) return;
    if (blob) void selectFile(new File([blob], '页坞打印-A4测试页.png', { type: 'image/png' }));
    else showFileError('无法生成 A4 测试页，请重试。');
  }, 'image/png');
}

$('#pick-file').addEventListener('click', () => fileInput.click());
fileInput.addEventListener('change', () => {
  void selectFile(fileInput.files[0]);
  fileInput.value = '';
});
controls.remove.addEventListener('click', () => {
  fileChange++;
  void Promise.resolve(preview?.dispose()).catch(() => {});
  preview = undefined;
  openedFile = undefined;
  loading = false;
  activePage = 1;
  showFileError('');
  refresh();
  $('#pick-file').focus();
});
dropZone.addEventListener('dragover', (event) => {
  if (!event.dataTransfer.types.includes('Files')) return;
  event.preventDefault();
  event.dataTransfer.dropEffect = 'copy';
  dropZone.dataset.dragging = '';
});
dropZone.addEventListener('dragleave', (event) => {
  if (!dropZone.contains(event.relatedTarget)) delete dropZone.dataset.dragging;
});
dropZone.addEventListener('drop', (event) => {
  event.preventDefault();
  delete dropZone.dataset.dragging;
  void selectFile(event.dataTransfer.files[0]);
});
document.addEventListener('paste', (event) => {
  if ($('#print-title').closest('[hidden]')) return;
  const photo = [...event.clipboardData.files].find((file) => ['image/png', 'image/jpeg'].includes(file.type));
  if (photo) {
    event.preventDefault();
    void selectFile(photo);
  }
});
controls.device.addEventListener('change', () => chooseDevice(controls.device.value));
for (const name of ['media', 'width', 'height', 'rotation', 'scaling', 'copies', 'gap', 'x', 'y']) {
  controls[name].addEventListener('input', refresh);
}
controls.zoom.addEventListener('input', () => {
  const zoomed = Number(controls.zoom.value) > 1;
  sheetViewport.toggleAttribute('data-zoomed', zoomed);
  if (!zoomed) sheetViewport.scrollTo(0, 0);
  refresh();
});
const printViewButtons = $$('[data-print-view]');
for (const button of printViewButtons) button.addEventListener('click', () => {
  printGrid.dataset.printPane = button.dataset.printView;
  for (const choice of printViewButtons) choice.setAttribute('aria-pressed', String(choice === button));
  refresh();
});
for (const axis of ['x', 'y']) controls[axis].addEventListener('change', () => {
  controls[axis].value = offset(axis);
  refresh();
});
for (const button of $$('[data-nudge]')) button.addEventListener('click', () => {
  const axis = button.dataset.nudge;
  controls[axis].value = clamp(offset(axis) + Number(button.dataset.delta), -50, 50, 0).toFixed(1);
  refresh();
});
$('#reset-position').addEventListener('click', () => {
  controls.x.value = controls.y.value = '0';
  refresh();
});
for (const field of [controls.width, controls.height]) field.addEventListener('change', () => {
  field.value = field === controls.width ? currentPaper().width : currentPaper().height;
  refresh();
});
controls.copies.addEventListener('change', () => { controls.copies.value = copies(); refresh(); });
for (const button of directions) button.addEventListener('click', () => setDirection(button.dataset.direction));
$('#copy-minus').addEventListener('click', () => { controls.copies.value = copies() - 1; refresh(); });
$('#copy-plus').addEventListener('click', () => { controls.copies.value = copies() + 1; refresh(); });
controls.previous.addEventListener('click', () => { activePage--; refresh(); });
controls.next.addEventListener('click', () => { activePage++; refresh(); });
$('#reset-settings').addEventListener('click', resetSettings);
$('#settings-form').addEventListener('submit', (event) => {
  event.preventDefault();
  if ($('#send-print').disabled) return;
  const paper = currentPaper();
  const flag = (value) => value === '' ? null : value === 'true';
  void product.submit(openedFile, {
    printer: controls.device.value,
    copies: copies(),
    options: {
      paper: /^[0-9]+$/.test(paper.id) ? Number(paper.id) : null,
      landscape: paper.label ? null : orientation === 'landscape',
      color: flag($('#color').value),
      duplex: flag($('#duplex').value),
      width: paper.custom ? paper.width : null,
      height: paper.custom ? paper.height : null,
      rotation: paper.label ? Number(controls.rotation.value) : 0,
      scaling: controls.scaling.value,
      gap: labelGap(paper),
      offset_x: offset('x'),
      offset_y: offset('y'),
    },
  });
});

const localPreview = ['localhost', '127.0.0.1', '[::1]'].includes(location.hostname);
if (localPreview) {
  $('#maintenance-link').hidden = false;
  mountMaintenance($('#maintenance'));
}
const pages = $$('[data-view]').filter((page) => localPreview || page.dataset.view !== 'maintenance');
const nav = $$('.sidebar-nav a:not([hidden])');
const sidebar = $('#workspace-sidebar');
const menuButton = $('#sidebar-open');
const closeButton = $('#sidebar-close');
const compactLayout = window.matchMedia('(max-width: 760px)');

function setSidebarOpen(open, restoreFocus = false) {
  const drawerOpen = compactLayout.matches && open;
  document.body.classList.toggle('sidebar-open', drawerOpen);
  sidebar.inert = compactLayout.matches && !drawerOpen;
  $('#work-area').inert = drawerOpen;
  $('#mobile-header').inert = drawerOpen;
  menuButton.setAttribute('aria-expanded', String(drawerOpen));
  if (drawerOpen) {
    sidebar.setAttribute('role', 'dialog');
    sidebar.setAttribute('aria-modal', 'true');
    closeButton.focus();
  } else {
    sidebar.removeAttribute('role');
    sidebar.removeAttribute('aria-modal');
    if (restoreFocus && compactLayout.matches) menuButton.focus();
  }
}

menuButton.addEventListener('click', () => setSidebarOpen(true));
closeButton.addEventListener('click', () => setSidebarOpen(false, true));
$('#sidebar-scrim').addEventListener('click', () => setSidebarOpen(false, true));
compactLayout.addEventListener('change', () => setSidebarOpen(false));
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && document.body.classList.contains('sidebar-open')) {
    setSidebarOpen(false, true);
  }
});
for (const link of $$('.sidebar a')) {
  link.addEventListener('click', () => {
    if (document.body.classList.contains('sidebar-open')) setSidebarOpen(false, link.hash === location.hash);
  });
}

function showPage(moveFocus = false) {
  const name = location.hash.slice(1);
  const active = pages.find((page) => page.dataset.view === name) ?? pages[0];
  for (const page of pages) page.hidden = page !== active;
  for (const link of nav) {
    if (link.hash.slice(1) === active.dataset.view) link.setAttribute('aria-current', 'page');
    else link.removeAttribute('aria-current');
  }
  if (moveFocus) {
    setSidebarOpen(false);
    window.scrollTo(0, 0);
    active.querySelector('h1').focus({ preventScroll: true });
  }
  refresh();
  product?.showPage(active.dataset.view);
}
window.addEventListener('hashchange', () => showPage(true));
for (const button of $$('[data-select-device]')) button.addEventListener('click', () => {
  chooseDevice(button.dataset.selectDevice);
  location.hash = 'print';
});

function markSelected(buttons, selected) {
  for (const button of buttons) button.setAttribute('aria-pressed', String(button === selected));
}
const jobFilters = $$('[data-job-filter]');
for (const button of jobFilters) button.addEventListener('click', () => {
  markSelected(jobFilters, button);
  $('#jobs-empty').textContent = button.dataset.jobFilter === 'history' ? '暂无打印历史' : '暂无进行中的任务';
});

const guides = {
  windows: '打开「设置 → 蓝牙和设备 → 打印机和扫描仪」，手动添加打印机，然后填入服务提供的 IPP 地址。',
  macos: '打开「系统设置 → 打印机与扫描仪」，添加打印机，选择「IP」，输入共享地址并选择 IPP。',
  linux: '打开系统的打印机设置，选择添加网络打印机，输入共享队列的 IPP 地址。',
};
const osButtons = $$('[data-os]');
for (const button of osButtons) button.addEventListener('click', () => {
  markSelected(osButtons, button);
  $('#os-guide').textContent = guides[button.dataset.os];
});
$('#os-guide').textContent = guides.windows;

const address = $('#workspace-address');
const cleanUrl = new URL(location.href);
cleanUrl.hash = '';
address.value = cleanUrl.href;
$('#connection-note').textContent = localPreview
  ? '这是本机预览地址。服务接入后使用主机的局域网地址供其他设备访问。'
  : '其他设备可通过此地址打开工作台。';
let feedbackTimer;
$('#copy-address').addEventListener('click', async () => {
  const feedback = $('#feedback');
  try {
    await navigator.clipboard.writeText(address.value);
    feedback.textContent = '已复制网页地址';
  } catch {
    address.focus();
    address.select();
    feedback.textContent = '已选中网址，可按系统复制快捷键';
  }
  clearTimeout(feedbackTimer);
  feedbackTimer = setTimeout(() => { feedback.textContent = ''; }, 3000);
});

chooseDevice('office');
setSidebarOpen(false);
showPage();
new ResizeObserver(() => refresh()).observe(sheetViewport);

product = mountProduct({
  setDeviceList(queues, selected) {
    controls.device.replaceChildren(...queues.map((queue) => new Option(queue.name, queue.name)));
    if (!queues.length) controls.device.add(new Option('暂无可用打印机', ''));
    controls.device.value = selected ?? '';
    controls.device.disabled = !queues.length;
  },
  setCapabilities(model) {
    canPrint = Boolean(model && !model.offline);
    manualGap = model?.manual_gap === true;
    installedPapers = model ? model.papers : [];
    setProfile(model?.label ? 'label' : 'office');
    controls.media.replaceChildren(...(installedPapers.length ? installedPapers : papers.office).map((paper) => new Option(paper.name, paper.id)));
    $('#color-field').hidden = !model?.color;
    $('#duplex-field').hidden = !model?.duplex;
    resetSettings();
  },
  previewA4Test,
  refresh,
});
product.showPage(pages.find((page) => !page.hidden)?.dataset.view);
