import english from './en.json';

const key = 'yewu.language';
const toggle = document.getElementById('language-switch');
const attributes = ['title', 'aria-label', 'placeholder', 'alt', 'aria-description'];
const originals = new WeakMap();
let active = false;

function translate(source) {
  if (Object.hasOwn(english, source)) return english[source];
  if (!/[\u3400-\u9fff]/.test(source)) return source;
  return source.split(/(\s*·\s*)/).map(part => {
    if (Object.hasOwn(english, part)) return english[part];
    return part
      .replace(/^已共享「(.+)」。$/, 'Shared “$1”.')
      .replace(/^已停止共享「(.+)」。$/, 'Stopped sharing “$1”.')
      .replace(/^预计 /, 'Estimated: ')
      .replace(/^已清除 (\d+) 个文件。$/, 'Removed $1 files.')
      .replace(/^自动\(纵\)$/, 'Auto (portrait)')
      .replace(/^自动\(横\)$/, 'Auto (landscape)')
      .replace(/^比例 /, 'Scale ')
      .replace(/^每面 (\d+) 页$/, '$1 pages per side')
      .replace(/^超出 /, 'Overflow: ')
      .replace(/([左上右下])(?=\d)/g, edge => english[edge] + ' ')
      .replace(/^已选页码 /, 'Pages ')
      .replace(/^选择打印机$/, 'Select printer')
      .replace(/^第 (\d+) 页 \/ 共 (\d+) 页$/, 'Page $1 of $2')
      .replace(/^共\s*(\d+)\s*个文件$/, '$1 files')
      .replace(/^已选 /, 'Selected: ')
      .replace(/^当前页$/, 'Current')
      .replace(/^预览 /, 'Preview ')
      .replace(/^提交 /, 'Print ')
      .replace(/^按驱动默认（(.+)）$/, 'Driver default ($1)')
      .replace(/^已共享 (\d+) 台$/, 'Shared: $1')
      .replace(/^间隙 /, 'Gap ')
      .replace(/^共享 /, 'Share ')
      .replace(/^单双面随驱动$/, 'Driver controls duplex')
      .replace(/^正在检查文件/, 'Checking file')
      .replace(/^(\d+) 个文件/, '$1 files')
      .replace(/^(\d+) 份$/, (_, count) => count + (count === '1' ? ' copy' : ' copies'))
      .replace(/第\s*(\d+)\s*页/g, 'Page $1')
      .replace(/共\s*(\d+)/g, '$1 total')
      .replace(/约\s*(\d+)/g, '≈ $1')
      .replace(/(\d+)\s*(个文件|份|页|张|面|项|台|种)/g, (_, n, unit) => {
        const names = {'个文件':'file','份':'copy','页':'page','张':'sheet','面':'side','项':'item','台':'printer','种':'type'};
        const word = names[unit];
        return n + ' ' + (Number(n) === 1 ? word : unit === '份' ? 'copies' : word + 's');
      })
      .replace(/^服务 v/, 'Service v').replace(/^网页 v/, 'Web v')
      .replace(/^其他 Windows 队列（(\d+)）/, 'Other Windows queues ($1)')
      .replace(/^文件顺序与页码/, 'File order and pages')
      .replace(/^队列 (\d+)/, 'Queue: $1')
      .replace(/驱动未报告耗材警告。?\s*每 15 秒检查一次。/, 'No supply warnings. Checked every 15 seconds.');
  }).join('');
}

// Keep the source alongside the last rendered value. Application updates replace
// that source, even when an existing text node is reused for a different job.
function render(node, attribute, current) {
  const record = originals.get(node) || {};
  const previous = record[attribute];
  const source = previous?.output === current ? previous.source : current;
  const output = active ? source.replace(/\S(?:.*\S)?/s, translate) : source;
  if (output !== current) {
    if (attribute === 'text') node.data = output;
    else node.setAttribute(attribute, output);
  }
  if (source !== output) {
    record[attribute] = {source, output};
    originals.set(node, record);
  } else delete record[attribute];
}

function localize(node) {
  if (node.nodeType === Node.TEXT_NODE) {
    if (node.parentElement?.id === 'filename' && /\.(pdf|png|jpe?g)$/i.test(node.data)) return;
    if (!node.parentElement?.closest('script, style, textarea, code, [translate="no"], [contenteditable], #device-select option:not([value=""]), #live-device-list strong, #share-choices strong, #batch-list strong, #job-list strong')) {
      render(node, 'text', node.data);
    }
    return;
  }
  if (node.nodeType !== Node.ELEMENT_NODE || node === toggle) return;
  for (const attr of attributes) {
    if (node.hasAttribute(attr)) render(node, attr, node.getAttribute(attr));
  }
  for (const child of node.childNodes) localize(child);
}

const observer = new MutationObserver(records => {
  for (const change of records) {
    if (change.type === 'childList') change.addedNodes.forEach(localize);
    else if (change.type === 'attributes') {
      const name = change.attributeName;
      if (change.target.hasAttribute(name)) render(change.target, name, change.target.getAttribute(name));
    } else localize(change.target);
  }
});

function setLanguage(useEnglish) {
  observer.disconnect();
  active = useEnglish;
  document.documentElement.lang = active ? 'en' : 'zh-CN';
  toggle.textContent = active ? '简体中文' : 'English';
  toggle.lang = active ? 'zh-CN' : 'en';
  localize(document.documentElement);
  if (active) observer.observe(document.documentElement, {
    subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: attributes,
  });
}

toggle.addEventListener('click', () => {
  setLanguage(!active);
  document.dispatchEvent(new Event('yewu-language-change'));
  try { localStorage.setItem(key, document.documentElement.lang); } catch { /* Session only. */ }
});
let language;
try { language = localStorage.getItem(key); } catch { /* Browser storage disabled. */ }
setLanguage(language === 'en');
