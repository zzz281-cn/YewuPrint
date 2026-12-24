import {mountSettingsPopups} from './settings-popup.js';
import {makeProof} from './proof.js';
import {labelPreview} from './label-preview.js';
import {core} from './core.js';
import {display,mountTheme,confirmDialog} from './preferences.js';
import {checkFiles, inspectPage, sizeText} from './preflight.js';
import {estimate, presetIssue, planPrint, mediaRule, presetRule, documentSettings} from './planning.js';
import { identify } from './batch.js';
import { mountPreviewTools, drawRulers, cropContent } from './preview-tools.js';
import { matchingForm, sheetPages, trimPage, thumbnail } from './layout.js';
import { pageNumbers } from './print-state.js';
import { mountMaintenance } from './maintenance.js';
import { mountProduct } from './product.js';
import {
  defaultAdvancedState,
  resolvePageIndices,
  buildOutputSheets,
  applyMargins,
  needsClientComposite,
  countAdvancedActive,
  countOverlayActive,
  renderSheetToCanvas,
  exportCompositePdf,
  MARGIN_PRESETS,
} from './print-engine.js';

const $ = (selector) => document.querySelector(selector);
const $$ = (selector) => [...document.querySelectorAll(selector)];

mountTheme();
const paths = {
  expand: '<path d="M9 4H4v5m11-5h5v5M4 15v5h5m6 0h5v-5"/>',
  shrink: '<path d="M4 9h5V4m6 0v5h5M4 15h5v5m6 0v-5h5"/>',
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
  warning: '<path d="M10.3 3.9 1.8 18.2A2 2 0 0 0 3.5 21h17a2 2 0 0 0 1.7-2.8L13.7 3.9a2 2 0 0 0-3.4 0Z"/><path d="M12 9v4m0 4h.01"/>',
  crop: '<path d="M6 2v14a2 2 0 0 0 2 2h14M18 22V8a2 2 0 0 0-2-2H2"/>',
  camera: '<path d="M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2z"/><circle cx="12" cy="13" r="4"/>',
  edit: '<path d="M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z"/>',
  check: '<path d="m5 12 5 5L20 7"/>',
  first: '<path d="M6 6v12M18 6l-6 6 6 6"/>',
  last: '<path d="M18 6v12M6 6l6 6-6 6"/>',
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
let autoLandscape = false;
let activePage = 1;
let activeSheetIndex = 0;
let adv = defaultAdvancedState();
let openedFile;
let batch = [];
let batchBusy = false;
let preview;
let fileChange = 0;
let drawing = 0;
let loading = false;
let displayedSource;
let displayedPage;
let profile = 'office';
let historyPositions=[], moving=false;
const viewOnly=()=>window.matchMedia('(max-width:960px),(pointer:coarse)').matches;
let detectedProfile='office', pendingResume;
const currentItem=()=>batch.find(item=>item.file===openedFile);
const effectiveOrientation=()=>orientation==='auto'?(autoLandscape?'landscape':'portrait'):orientation;
function syncProfile(){
  const selected=installedPapers.find(p=>p.id===controls.media.value);
  const picker=$('#print-profile');
  picker.disabled=selected?.id==='custom';
  const next=mediaRule({kind:'profile',selected,mode:picker.value,detected:detectedProfile});
  const impose=$('#impose-label');
  if(impose)impose.hidden=next==='label';
  const bookletTab=$('[data-print-mode="booklet"]');
  if(bookletTab)bookletTab.hidden=next==='label';
  if(next==='label'&&adv.printMode==='booklet')setPrintMode('size');
  if(installedPapers.length&&profile!==next)setProfile(next);
}
let installedPapers = [];
let product;
let canPrint = false;
let manualGap = false;
let layoutKey;
let driverArea;
let areaPending = false;
const dragOffset={x:0,y:0};
const isPDF=file=>file?.type==='application/pdf'||/\.pdf$/i.test(file?.name??'');
function geometry(){
  const sc=controls.scaling.value;
  return {rotation:profile==='label'?Number(controls.rotation.value):0,nup:perSide(),
    scaling:['fit','actual','fill'].includes(sc)?sc:'fit',
    offset_x:offset('x'),offset_y:offset('y'),auto_rotate:$('#auto-rotate').checked,trim:$('#trim').checked};
}
function processed(content,crop,trim){
  if(crop)content=cropContent(content,crop);
  return trim?trimPage(content):content;
}
async function openForCheck(file){
  const pdf=isPDF(file);
  const doc=file===openedFile?preview:pdf?await (await import('./documents.js')).openPdf(file):await openImage(file);
  return {pages:doc.pages,pdf,dispose:doc===preview?()=>{}:()=>doc.dispose(),
    async dimensions(n,crop,trim){
      if(pdf&&!trim){
        const size=await doc.size(n);
        return crop?{width:size.width*crop[2],height:size.height*crop[3]}:size;
      }
      return processed(await doc.page(n),crop,trim);
    }};
}
async function preflight(files,options){
  const paper={...currentPaper(),...driverArea};
  const progress=$('#checking');
  let canceled=false, result;
  const show=setTimeout(()=>{if(!canceled)progress.showModal();},600);
  progress.onsubmit=progress.oncancel=()=>{canceled=true;};
  try{
    result=await checkFiles(files,paper,options,openForCheck,(n,i,total)=>{
      if(canceled)throw Error('取消检查');
      $('#check-progress').textContent='正在检查文件 '+(i+1)+' / '+total+' · 第 '+n+' 页';
    });
  }catch(error){
    if(canceled)return false;
    throw Error('无法检查打印页面，请核对文件后重试。'+error.message);
  }finally{
    clearTimeout(show);
    progress.onsubmit=progress.oncancel=null;
    progress.close();
  }
  if(canceled)return false;
  const {issues,clipped}=result;
  if(!issues.length)return true;
  const modal=$('#preflight');
  $('#check-title').textContent='内容可能被裁切';
  $('#check-summary').textContent='所选纸张 '+sizeText(paper)+' · '+issues.length+' 页需核对';
  const grouped=[];
  for(const raw of issues){
    const [head='',detail='']=raw.split('\n');
    const match=head.match(/^(.*) · 第 (\d+) 页$/);
    const file=match?match[1]:head, page=match?Number(match[2]):null;
    const prev=grouped.at(-1);
    if(prev&&prev.file===file&&prev.detail===detail&&page!=null&&prev.end!=null&&page===prev.end+1){
      prev.end=page;
    }else{
      grouped.push({file,start:page,end:page,head,detail});
    }
  }
  const container=$('#check-issues');
  container.replaceChildren(...grouped.slice(0,20).map(item=>{
    const card=document.createElement('div');
    card.className='issue-card';
    const top=document.createElement('div');
    top.className='issue-card-head';
    const title=document.createElement('span');
    title.textContent=item.start==null?item.head:item.start===item.end?item.file+' · 第 '+item.start+' 页':item.file+' · 第 '+item.start+'–'+item.end+' 页';
    top.append(title);
    card.append(top);
    const parts=item.detail.split('，').filter(Boolean);
    for(const part of parts){
      if(part.startsWith('超出可打印区 ')){
        const edges=part.slice('超出可打印区 '.length).replace(/ mm$/,'').split('、');
        const row=document.createElement('div');
        row.className='issue-edges';
        const prefix=document.createElement('span');
        prefix.className='issue-card-meta';
        prefix.textContent='超出可打印区：';
        row.append(prefix);
        for(const edge of edges){
          const chip=document.createElement('span');
          chip.className='edge-chip';
          chip.textContent=edge+' mm';
          row.append(chip);
        }
        card.append(row);
      }else{
        const meta=document.createElement('div');
        meta.className='issue-card-meta';
        meta.textContent=part;
        card.append(meta);
      }
    }
    return card;
  }));
  if(grouped.length>20){
    const more=document.createElement('p');
    more.className='muted';
    more.textContent='其余 '+(grouped.length-20)+' 组未列出';
    container.append(more);
  }
  $('#check-advice').textContent=clipped?'适应并居中会归零偏移，返回预览后可再次提交。':'请确认缩放符合预期，或返回修改纸张和方向。';
  $('#check-fit').hidden=!clipped;
  modal.returnValue='cancel';
  const answer=await new Promise(resolve=>{modal.onclose=()=>resolve(modal.returnValue);modal.showModal();});
  if(answer==='fit'){center(true);$('[data-print-view="preview"]').click();}
  return answer==='proceed';
}
let layoutRevision = 0;

function updateArea(paper) {
  const name = controls.device.value;
  const ui={orientation:effectiveOrientation(),color:$('#color').value,duplex:$('#duplex').value};
  const query=new URLSearchParams(planPrint({kind:'layout',paper,ui}));
  const key = product?.driverLayout && canPrint && !(paper.custom && manualGap)
    ? JSON.stringify([name, query.toString()]) : null;
  if (layoutKey === key) return;
  layoutKey = key;
  const revision = ++layoutRevision;
  driverArea = undefined;
  areaPending = Boolean(key);
  if (!key) return;
  product.layout(name, query).then(area => {
    if (revision !== layoutRevision) return;
    driverArea = area;
    if (['纸张设置不可用', 'Paper settings unavailable'].includes($('#submit-state').textContent)) $('#submit-state').textContent = '可以打印';
    areaPending = false;
    refresh();
  }).catch(error => {
    if (revision !== layoutRevision) return;
    showMessageForArea(error.message);
  });
}

function showMessageForArea(message) {
  areaPending = true;
  $('#submit-state').textContent = '纸张设置不可用';
  showPreviewMessage(message);
  layoutKey = undefined;
}

const clamp = (value, min, max, fallback) => Number.isFinite(value) ? Math.min(max, Math.max(min, value)) : fallback;
const copies = () => Math.round(clamp(controls.copies.valueAsNumber, 1, 99, 1));
const millimeters = new Intl.NumberFormat('zh-CN', { maximumFractionDigits: 1 });
const offset = (axis) => Number(clamp(dragOffset[axis], -50, 50, 0).toFixed(1));
const gapAllowed = (paper) => product?.online ? manualGap && paper.custom : paper.label;
const labelGap = (paper) => gapAllowed(paper) ? Number(controls.gap.value) : null;

function currentPaper() {
  const label = profile === 'label';
  const options = installedPapers.length ? installedPapers : papers[profile];
  const media = options.find((entry) => entry.id === controls.media.value) ?? options[0];
  return mediaRule({kind:'select',media,label,landscape:effectiveOrientation()==='landscape',
    width:controls.width.valueAsNumber,height:controls.height.valueAsNumber});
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
  $('#keep-layout').checked=false;
  $('#print-profile').value='auto';
  $('#nup').value='1';
  $('#auto-rotate').checked=$('#trim').checked=false;
  controls.media.selectedIndex = 0;
  controls.width.value = '100';
  controls.height.value = '30';
  controls.rotation.value = '0';
  controls.scaling.value = 'fit';
  $('#color').value = '';
  $('#duplex').value = '';
  controls.copies.value = '1';
  $('#collate').checked=false;
  controls.gap.value = '2';
  dragOffset.x = dragOffset.y = 0;
  adv = defaultAdvancedState();
  syncAdvancedControls();
  setDirection(product?.landscape ? 'landscape' : 'portrait');
}

function setDirection(direction) {
  orientation = direction;
  adv.orientationMode = direction;
  for (const button of directions) {
    button.setAttribute('aria-pressed', String(button.dataset.direction === orientation));
  }
  refresh();
}

function perSide(){
  if(profile==='label'&&adv.printMode!=='nup')return 1;
  if(adv.printMode==='nup')return Math.max(2,Number($('#nup').value)||2);
  if(adv.printMode==='booklet')return 2;
  return Number($('#nup').value)||1;
}
function activeSheets(){
  const item=currentItem();
  if(!preview||!item)return [];
  const paper=currentPaper();
  try{
    const indices=resolvePageIndices(item.pages,{
      rangeMode:adv.rangeMode,
      rangeText:item.range||'',
      currentPage:activePage,
      parity:adv.parity,
      reverse:adv.reverse,
    },pageNumbers);
    return buildOutputSheets(indices,adv,paper.width>paper.height);
  }catch{return [];}
}
function sides() {
  if (!preview) return null;
  const out=activeSheets();
  return out.length?out.map(s=>s.slots.filter(Boolean)):null;
}
function singlePageMode(){
  return adv.rangeMode==='current'||adv.rangeMode==='view';
}
function pageCopies(item,indices){
  if(!item.page_copies)return undefined;
  const pages=indices??Array.from({length:item.pages},(_,i)=>i+1);
  return Object.fromEntries(pages.map((n,i)=>[i+1,item.page_copies[n]??item.copies??copies()]));
}
function plan(){
  const printer=controls.device.value;
  const duplex=$('#duplex-field').hidden ? false : $('#duplex').value===''?null:$('#duplex').value==='true';
  try{
    if(batch.some(i=>i.page_copies)||singlePageMode()||needsClientComposite(adv,{isLabel:profile==='label'})){
      let totalPages=0,totalSheets=0,duplexSheets=0;
      for(const item of singlePageMode()?[currentItem()]:batch){
        const indices=resolvePageIndices(item.pages,{
          rangeMode:item.range&&!singlePageMode()?'custom':adv.rangeMode,
          rangeText:item.range||'',
          currentPage:item.file===openedFile?activePage:1,
          parity:adv.parity,
          reverse:adv.reverse,
        },pageNumbers);
        if(item.page_copies){
          const count=Object.values(pageCopies(item,indices)).reduce((a,b)=>a+b,0);
          totalPages+=count;totalSheets+=count;duplexSheets+=Math.ceil(count/2);
          continue;
        }
        const sCount=buildOutputSheets(indices,adv,currentPaper().width>currentPaper().height).length;
        const c=item.copies??copies();
        totalPages+=indices.length*c;
        totalSheets+=sCount*c;duplexSheets+=Math.ceil(sCount/2)*c;
      }
      const low=duplex===false?totalSheets:duplexSheets;
      const high=duplex===null&&!$('#duplex-field').hidden?totalSheets:low;
      const sheetsText=low===high?low:low+'–'+high;
      return totalPages+' 页 · '+totalSheets+' 面 · 约 '+sheetsText+' 张';
    }
    const {pages,sides,low,high,skipped}=estimate(batch,copies(),perSide(),duplex,
      item=>product?.status(item.file)==='已接收'&&product.original(item.file)===printer);
    if(skipped===batch.length&&skipped)return '已接收 '+skipped+' 个 · 请核对';
    const sheets=low===high?low:low+'–'+high;
    return pages+' 页 · '+sides+' 面 · 约 '+sheets+' 张'+(skipped?' · 跳过 '+skipped+' 个':'');
  }catch{return '请检查页码';}
}
const rangeMode=$('#quick-range'),rangeText=$('#quick-pages'),advanced=$('#advanced-print');
let rangeOwner,rangeApplied;
function setPrintMode(mode){
  adv.printMode=mode;
  for(const tab of $$('[data-print-mode]')){
    tab.setAttribute('aria-selected',String(tab.dataset.printMode===mode));
  }
  $('#mode-panel-size').hidden=mode!=='size';
  $('#mode-panel-nup').hidden=mode!=='nup';
  $('#mode-panel-booklet').hidden=mode!=='booklet';
  $('#mode-sub-nup').hidden=mode!=='nup';
  $('#mode-sub-booklet').hidden=mode!=='booklet';
  $('#custom-scale-row').hidden=mode!=='size'||controls.scaling.value!=='custom';
  if(mode==='nup'&&Number($('#nup').value)<2)$('#nup').value='2';
  if(mode==='size'&&Number($('#nup').value)>1)$('#nup').value='1';
  adv.nupCount=Number($('#nup').value)||1;
}
function syncAdvancedControls(){
  $('#page-parity').value=adv.parity;
  $('#reverse-order').checked=adv.reverse;
  setPrintMode(adv.printMode);
  $('#custom-scale').value=String(adv.customScale);
  $('#custom-scale-row').hidden=controls.scaling.value!=='custom';
  $('#nup-order').value=adv.nupOrder;
  $('#nup-border').checked=adv.nupBorder;
  $('#booklet-subset').value=adv.bookletSubset;
  $('#booklet-binding').value=adv.bookletBinding;
  $('#auto-center').checked=adv.autoCenter;
  $('#hide-bg').checked=adv.hideBg;
  $('#grayscale-print').checked=adv.grayscale;
  $('#smart-sharpen').checked=adv.smartSharpen;
  $('#lowres-enhance').checked=adv.lowResEnhance;
  $('#as-image').checked=adv.asImage;
  syncMarginControls();
  syncOverlayControls();
}
function syncMarginControls(){
  for(const btn of $$('[data-margin-preset]'))btn.setAttribute('aria-pressed',String(btn.dataset.marginPreset===adv.marginPreset));
  $('#margin-top').value=String(adv.margins.top);
  $('#margin-bottom').value=String(adv.margins.bottom);
  $('#margin-left').value=String(adv.margins.left);
  $('#margin-right').value=String(adv.margins.right);
  const badge=$('#margin-badge');
  if(badge){
    badge.textContent=adv.marginPreset==='custom'
      ?`${adv.margins.top}/${adv.margins.left}mm`
      :(MARGIN_PRESETS[adv.marginPreset]?.label.split(' ')[0]||'自定义');
  }
}
function syncOverlayControls(){
  $('#wm-enabled').checked=adv.watermark.enabled;
  $('#wm-text').value=adv.watermark.text;
  $('#wm-layout').value=adv.watermark.layout;
  $('#wm-size').value=String(adv.watermark.size);
  $('#wm-opacity').value=String(Math.round(adv.watermark.opacity*100));
  $('#wm-angle').value=String(adv.watermark.angle);
  $('#hdr-enabled').checked=adv.header.enabled;
  $('#hdr-text').value=adv.header.text;
  $('#hdr-align').value=adv.header.align;
  $('#hdr-size').value=String(adv.header.size);
  $('#pn-enabled').checked=adv.pageNum.enabled;
  $('#pn-format').value=adv.pageNum.format;
  $('#pn-pos').value=adv.pageNum.pos;
  $('#pn-size').value=String(adv.pageNum.size);
  $('#split-enabled').checked=adv.split.enabled;
  $('#split-cols').value=String(adv.split.cols);
  $('#split-rows').value=String(adv.split.rows);
  $('#split-overlap').value=String(adv.split.overlapMm);
}
function syncQuick(){
  const item=currentItem();
  rangeMode.disabled=rangeText.disabled=$('#more-print').disabled=$('#page-parity').disabled=$('#reverse-order').disabled=!item||loading;
  $('#restore-source').hidden=!item?.original;
  $('#properties').disabled=!controls.device.value;
  $('#open-overlay').hidden=!item;
  $('#run-preflight').hidden=!item;
  $('#content-scope-wrap').hidden=!isPDF(item?.file);
  if(rangeOwner!==item||rangeApplied!==item?.range){
    rangeOwner=item;rangeApplied=item?.range;
    rangeText.value=rangeApplied||'';
    if(rangeApplied){
      rangeMode.value='custom';
      adv.rangeMode='custom';
    }else if(adv.rangeMode==='custom'){
      rangeMode.value='all';
      adv.rangeMode='all';
    }
    rangeText.setCustomValidity('');
  }
  rangeText.hidden=rangeMode.value!=='custom';
}
function applyRange(){
  const item=currentItem();
  if(!item)return;
  try{
    const mode=rangeMode.value;
    if(mode==='view'){
      adv.rangeMode='view';
      item.range=rangeApplied='';
      rangeText.hidden=true;
      rangeText.setCustomValidity('');
      refresh();
      return;
    }
    if(mode==='odd'||mode==='even'){
      adv.rangeMode='all';
      adv.parity=mode;
      $('#page-parity').value=mode;
      item.range=rangeApplied='';
      rangeText.hidden=true;
      rangeText.setCustomValidity('');
      refresh();
      return;
    }
    if(mode==='all'){
      adv.rangeMode='all';
      item.range=rangeApplied='';
      rangeText.hidden=true;
      rangeText.setCustomValidity('');
      refresh();
      return;
    }
    if(mode==='current'){
      adv.rangeMode='current';
      item.range=rangeApplied='';
      rangeText.hidden=true;
      rangeText.setCustomValidity('');
      refresh();
      return;
    }
    rangeText.hidden=false;
    const value=rangeText.value.trim();
    if(!value)throw Error('请输入页码，例如 1,3-5');
    const pages=pageNumbers(value,item.pages);
    adv.rangeMode='custom';
    item.range=rangeApplied=value;rangeText.value=value;
    activePage=pages[0]||1;activeSheetIndex=0;
    rangeText.setCustomValidity('');refresh();
  }catch(err){
    rangeText.setCustomValidity(err.message);if(document.activeElement!==rangeText)rangeText.reportValidity();
  }
}
rangeMode.onchange=()=>{
  if(rangeMode.value==='custom'){rangeText.hidden=false;rangeText.focus();rangeText.select();rangeText.setCustomValidity('请输入页码');}
  else applyRange();
};
rangeText.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();rangeText.reportValidity();}};
rangeText.oninput=()=>{rangeMode.value=rangeText.value?'custom':'all';applyRange();};
$('#page-parity').onchange=()=>{
  adv.parity=$('#page-parity').value;
  if(rangeMode.value==='odd'||rangeMode.value==='even')rangeMode.value='all';
  activeSheetIndex=0;refresh();
};
$('#reverse-order').onchange=()=>{adv.reverse=$('#reverse-order').checked;activeSheetIndex=0;refresh();};
for(const tab of $$('[data-print-mode]')){
  tab.onclick=()=>{setPrintMode(tab.dataset.printMode);activeSheetIndex=0;refresh();};
}
$('#custom-scale').oninput=()=>{adv.customScale=clamp($('#custom-scale').valueAsNumber,10,400,100);refresh();};
$('#nup-order').onchange=()=>{adv.nupOrder=$('#nup-order').value;refresh();};
$('#nup-border').onchange=()=>{adv.nupBorder=$('#nup-border').checked;refresh();};
$('#booklet-subset').onchange=()=>{adv.bookletSubset=$('#booklet-subset').value;activeSheetIndex=0;refresh();};
$('#booklet-binding').onchange=()=>{adv.bookletBinding=$('#booklet-binding').value;refresh();};
mountSettingsPopups();
$('#auto-center').onchange=()=>{adv.autoCenter=$('#auto-center').checked;refresh();};
$('#hide-bg').onchange=()=>{adv.hideBg=$('#hide-bg').checked;refresh();};
$('#grayscale-print').onchange=()=>{adv.grayscale=$('#grayscale-print').checked;refresh();};
$('#smart-sharpen').onchange=()=>{adv.smartSharpen=$('#smart-sharpen').checked;refresh();};
$('#lowres-enhance').onchange=()=>{adv.lowResEnhance=$('#lowres-enhance').checked;refresh();};
$('#as-image').onchange=()=>{adv.asImage=$('#as-image').checked;refresh();};
$('#content-annotations').onchange=()=>{refresh();};
$('#open-rectify').onclick=()=>openEditor(true).catch(()=>{});

$('#properties').onclick=()=>{
  const size=currentPaper();
  const caps=product?.caps;
  const propsDialog=$('#device-props-dialog');
  const queueText=controls.device.value?(product?.online?display(controls.device.value):(controls.device.selectedOptions[0]?.textContent||display(controls.device.value))):'未选择打印机';
  $('#props-name').textContent=queueText;
  const qs=$('#queue-state');
  const ps=$('#props-status');
  ps.textContent=qs.textContent||$('#submit-state').textContent||'预览模式';
  ps.dataset.tone=qs.dataset.tone||'muted';
  $('#props-port').textContent=caps?.port||(profile==='label'?'USB（模拟）':'网络 IPP（模拟）');
  $('#props-paper').textContent=size.name+' · '+sizeText(size);
  const area=driverArea??size;
  $('#props-area').textContent=millimeters.format(area.printable_width??area.width)+' × '+millimeters.format(area.printable_height??area.height)+' mm';
  const colorSupport=caps?caps.color:!$('#color-field').hidden;
  const duplexSupport=caps?caps.duplex:!$('#duplex-field').hidden;
  $('#props-caps').textContent=(colorSupport?'支持彩色':'黑白/未报告')+' · '+(duplexSupport?'支持自动双面':'单面/未报告');
  const formsList=(installedPapers.length?installedPapers:papers[profile]).map(p=>p.name);
  $('#props-forms').textContent=formsList.slice(0,12).join('、')+(formsList.length>12?' 等 '+formsList.length+' 种':'');
  propsDialog.showModal();
};
$('#props-close').onclick=$('#props-done').onclick=()=>$('#device-props-dialog').close();

const marginsDialog=$('#margins-dialog');
$('#open-margins').onclick=()=>marginsDialog.showModal();
$('#margins-close').onclick=$('#margins-done').onclick=()=>marginsDialog.close();
for(const btn of $$('[data-margin-preset]')){
  btn.onclick=()=>{
    const preset=btn.dataset.marginPreset;
    adv.marginPreset=preset;
    if(MARGIN_PRESETS[preset]){
      const p=MARGIN_PRESETS[preset];
      adv.margins={top:p.top,right:p.right,bottom:p.bottom,left:p.left};
    }
    syncMarginControls();refresh();
  };
}
for(const sideName of ['top','bottom','left','right']){
  $('#margin-'+sideName).oninput=()=>{
    adv.marginPreset='custom';
    adv.margins[sideName]=clamp($('#margin-'+sideName).valueAsNumber,0,60,0);
    syncMarginControls();refresh();
  };
}
$('#margins-reset').onclick=()=>{
  adv.marginPreset='default';
  adv.margins={top:0,right:0,bottom:0,left:0};
  syncMarginControls();refresh();
};

const overlayDialog=$('#overlay-dialog');
function switchOverlayTab(pane){
  for(const tab of $$('[data-overlay-pane]'))tab.setAttribute('aria-selected',String(tab.dataset.overlayPane===pane));
  for(const panelEl of $$('.overlay-pane'))panelEl.hidden=panelEl.dataset.pane!==pane;
}
function openOverlay(pane='watermark'){
  switchOverlayTab(pane);
  const item=currentItem();
  $('#overlay-crop-status').textContent=item?.crop||item?.page_crops?.[activePage]
    ?'当前页面已应用区域裁剪，可继续微调或清除。'
    :'可在可视裁剪编辑器中框选页面区域、按厘米/毫米/英寸微调边界或执行拍照四角纠偏。';
  overlayDialog.showModal();
}
$('#open-overlay').onclick=()=>openOverlay('watermark');
for(const btn of $$('[data-overlay-tab]')){
  btn.onclick=()=>openOverlay(btn.dataset.overlayTab);
}
for(const tab of $$('[data-overlay-pane]')){
  tab.onclick=()=>switchOverlayTab(tab.dataset.overlayPane);
}
$('#overlay-close').onclick=$('#overlay-done').onclick=()=>overlayDialog.close();
$('#overlay-open-crop').onclick=()=>{overlayDialog.close();openEditor(false).catch(()=>{});};
$('#overlay-clear-crop').onclick=()=>{
  const item=currentItem();
  if(!item)return;
  item.crop=null;item.page_crops=undefined;
  overlayDialog.close();refresh();
};
$('#overlay-clear-all').onclick=()=>{
  const d=defaultAdvancedState();
  adv.watermark=d.watermark;adv.header=d.header;adv.pageNum=d.pageNum;adv.split=d.split;
  syncOverlayControls();activeSheetIndex=0;refresh();
};
$('#wm-enabled').onchange=()=>{adv.watermark.enabled=$('#wm-enabled').checked;refresh();};
$('#wm-text').oninput=()=>{adv.watermark.text=$('#wm-text').value;refresh();};
$('#wm-layout').onchange=()=>{adv.watermark.layout=$('#wm-layout').value;refresh();};
$('#wm-size').oninput=()=>{adv.watermark.size=clamp($('#wm-size').valueAsNumber,10,96,32);refresh();};
$('#wm-opacity').oninput=()=>{adv.watermark.opacity=clamp($('#wm-opacity').valueAsNumber,5,80,16)/100;refresh();};
$('#wm-angle').oninput=()=>{adv.watermark.angle=clamp($('#wm-angle').valueAsNumber,-90,90,-35);refresh();};
$('#hdr-enabled').onchange=()=>{adv.header.enabled=$('#hdr-enabled').checked;refresh();};
$('#hdr-text').oninput=()=>{adv.header.text=$('#hdr-text').value;refresh();};
$('#hdr-align').onchange=()=>{adv.header.align=$('#hdr-align').value;refresh();};
$('#hdr-size').oninput=()=>{adv.header.size=clamp($('#hdr-size').valueAsNumber,6,28,10);refresh();};
$('#pn-enabled').onchange=()=>{adv.pageNum.enabled=$('#pn-enabled').checked;refresh();};
$('#pn-format').onchange=()=>{adv.pageNum.format=$('#pn-format').value;refresh();};
$('#pn-pos').onchange=()=>{adv.pageNum.pos=$('#pn-pos').value;refresh();};
$('#pn-size').oninput=()=>{adv.pageNum.size=clamp($('#pn-size').valueAsNumber,6,28,10);refresh();};
$('#split-enabled').onchange=()=>{adv.split.enabled=$('#split-enabled').checked;activeSheetIndex=0;refresh();};
$('#split-cols').oninput=()=>{adv.split.cols=Math.round(clamp($('#split-cols').valueAsNumber,1,4,2));activeSheetIndex=0;refresh();};
$('#split-rows').oninput=()=>{adv.split.rows=Math.round(clamp($('#split-rows').valueAsNumber,1,4,1));activeSheetIndex=0;refresh();};
$('#split-overlap').oninput=()=>{adv.split.overlapMm=clamp($('#split-overlap').valueAsNumber,0,30,0);refresh();};

$('#run-preflight').onclick=async()=>{
  if(!openedFile||!preview)return;
  try{
    const options={...geometry(),scaling:adv.scaleMode==='shrink'?'fit':geometry().scaling};
    const ok=await preflight(batch.map(documentSettings),options,{reportClean:true});
    if(ok){
      const fb=$('#feedback');
      fb.textContent='校对完成：当前文档符合纸张尺寸，无裁切风险。';
      setTimeout(() => {
        if (/^(校对完成|Check complete|Paper size matches)/.test(fb.textContent)) fb.textContent = '';
      }, 3200);
    }
  }catch(err){showFileError(err.message);}
};
$('#more-print').onclick=()=>{
  if(!currentItem()||!rangeText.reportValidity())return;
  $('#advanced-form').reset();
  $('#advanced-note').textContent='按所选纸张生成。比例超过 100% 可能裁切内容。页眉和页码会覆盖页面，请预留边距。';
  $('#arrange').querySelector('[value=book]').disabled=profile==='label';
  $('#arrange').querySelector('[value=view]').disabled=canvas.hidden||!canvas.clientWidth;
  advanced.showModal();
};
$('#advanced-close').onclick=()=>advanced.close();
$('#arrange').onchange=()=>{
  $('#advanced-note').textContent=$('#arrange').value==='book'?'按左侧装订顺序补空白页，每面两页。请核对横向、双面翻转方式后再提交。':'仅处理当前文件的选定页面。';
};
$('#restore-source').onclick=()=>{
  const item=currentItem();
  if(item?.original)void selectFile(item.original.file,batch.map(entry=>entry===item?item.original:entry));
};
$('#advanced-form').onsubmit=async e=>{
  e.preventDefault();
  const item=currentItem(),doc=preview,note=$('#advanced-note'),form=e.currentTarget;
  if(!item||loading||product.sending)return;
  let extra;
  const controller=new AbortController();
  const abort=()=>controller.abort();
  advanced.addEventListener('cancel',abort,{once:true});
  form.inert=true;
  try{
    const paper=currentPaper(),mode=$('#arrange').value,book=mode==='book';
    const w=book?Math.max(paper.width,paper.height):paper.width,h=book?Math.min(paper.width,paper.height):paper.height;
    let pages=pageNumbers(item.range,item.pages);
    if(!pages.length)pages=Array.from({length:item.pages},(_,i)=>i+1);
    if($('#backwards').checked)pages.reverse();
    let view;
    if(mode==='view'){
      const r=canvas.getBoundingClientRect(),v=sheetViewport.getBoundingClientRect();
      const x=Math.max(r.left,v.left),y=Math.max(r.top,v.top);
      const width=Math.min(r.right,v.right)-x,height=Math.min(r.bottom,v.bottom)-y;
      if(width<=0||height<=0)throw Error('请先将纸张移入可见区域。');
      view=cropContent({bitmap:canvas,width:paper.width,height:paper.height},
        [(x-r.left)/r.width,(y-r.top)/r.height,width/r.width,height/r.height]);
      pages=[activePage];
    }
    if(isPDF(item.file)&&$('#annotations').value==='no')extra=await (await import('./documents.js')).openPdf(item.file);
    const read=async n=>view??processed(await (extra?extra.page(n,4096,false):doc.page(n)),item.page_crops?.[n]??item.crop,$('#trim').checked);
    const opts={mode:view?'normal':mode,w,h,filename:item.file.name.replace(/\.[^.]+$/,''),inset:+$('#inset').value,percent:+$('#percent').value,
      title:$('#heading-text').value,stamp:$('#stamp').value,number:$('#page-id').checked,gray:$('#mono').checked,
      clean:$('#clean').checked,contrast:$('#sharpen').checked,center:$('#anchor').checked,shrink:$('#shrink').checked};
    if(view)opts.filename+='-当前视图';
    const file=await makeProof(pages,read,opts,(i,total)=>{
      if(controller.signal.aborted||doc!==preview)throw Error('处理已取消');
      note.textContent='正在生成第 '+i+' / '+total+' 面…';
    });
    if(controller.signal.aborted||doc!==preview)return;
    const test=await (await import('./documents.js')).openPdf(file);
    let thumb;
    try{thumb=thumbnail(await test.page(1,120));}finally{await test.dispose();}
    if(!advanced.open||doc!==preview)return;
    const copy={file,pages:test.pages,range:'',copies:item.copies,thumb,original:item.original??item};
    $('#nup').value='1';$('#trim').checked=$('#auto-rotate').checked=false;
    controls.rotation.value='0';controls.scaling.value='fit';center();
    if(book)setDirection('landscape');
    advanced.close();
    await selectFile(file,batch.map(entry=>entry===item?copy:entry));
  }catch(error){note.textContent=error.message;}
  finally{advanced.removeEventListener('cancel',abort);form.inert=false;await extra?.dispose();}
};

function refresh() {
  syncProfile();
  syncQuick();
  $('#settings-form').inert=Boolean(product?.sending);
  $('#reset-settings').disabled=Boolean(product?.sending);
  adv.scaleMode=controls.scaling.value;
  $('#custom-scale-row').hidden=controls.scaling.value!=='custom'||adv.printMode!=='size';
  const sheets=activeSheets();
  if(sheets.length){
    activeSheetIndex=Math.max(0,Math.min(sheets.length-1,activeSheetIndex));
    const currentSlot=sheets[activeSheetIndex].slots.find(Boolean);
    if(currentSlot)activePage=currentSlot;
  }else{
    activeSheetIndex=0;
  }
  const paper = currentPaper();
  updateArea(paper);
  if (driverArea) Object.assign(paper, driverArea);
  const measurement = millimeters.format(paper.width) + ' × ' + millimeters.format(paper.height) + ' mm';
  const angle = paper.label ? Number(controls.rotation.value) : 0;
  const gap = labelGap(paper);
  const effDir=effectiveOrientation();
  $('#custom-media').hidden = !paper.custom;
  $('#gap-field').hidden = controls.gap.disabled = !gapAllowed(paper);
  $('#stage-format').textContent = paper.label ? '标签 · ' + angle + '°' : paper.name + (orientation==='auto'?(effDir==='portrait'?' · 自动(纵)':' · 自动(横)'):(effDir === 'portrait' ? ' · 纵向' : ' · 横向'));
  $('#stage-size').textContent = measurement + (gap === null ? '' : ' · 间隙 ' + gap + ' mm');
  $('#sample-label-size').textContent = measurement;
  const summary=batch.length?plan():measurement+' · '+copies()+' 份';
  const sideMode=$('#duplex-field').hidden?'':$('#duplex').value===''?'单双面随驱动':$('#duplex').selectedOptions[0].textContent;
  const modeLabel=adv.printMode==='booklet'?'小册子':adv.printMode==='nup'?'每面 '+perSide()+' 页':controls.scaling.value==='custom'?'比例 '+adv.customScale+'%':controls.scaling.selectedOptions[0]?.textContent;
  $('#parameter-summary').textContent=[measurement,paper.label?angle+'°':effDir==='portrait'?'纵向':'横向',gap===null?'':'间隙 '+gap+' mm',modeLabel,adv.grayscale?'灰度':'',sideMode].filter(Boolean).join(' · ');
  const queueName=controls.device.value?(product?.online?display(controls.device.value):(controls.device.selectedOptions[0]?.textContent||display(controls.device.value))):'';
  $('#summary-printer').textContent=queueName?queueName+' · '+measurement:'';
  $('#settings-summary').textContent=summary;
  $('#settings-summary').title=(queueName||'请选择打印机')+' · '+measurement+' · '+summary+
    (!$('#duplex-field').hidden&&!$('#duplex').value?' · 单双面取决于驱动默认值':'');
  $('#batch-selection').textContent=batch.length>1?'共 '+batch.length+' 个文件':'页码留空打印全部页面';
  $('#batch-info').textContent=(queueName||'请选择打印机')+' · '+summary+
    (!$('#duplex-field').hidden&&!$('#duplex').value?'（单双面按驱动默认）':'');
  const separate=batch.some(item=>item.copies!=null);
  $('#copies-label').textContent=separate?'默认份数':'份数';
  const collate=$('#collate');
  const order=$('#copy-order');
  const booklet=adv.printMode==='booklet';
  const custom=batch.some(i=>i.page_copies);
  collate.disabled=booklet||batch.every(i=>i.page_copies)&&custom;
  order.hidden=!custom&&(singlePageMode()||!batch.some(entry=>(entry.copies??copies())>1 && entry.pages>1));
  order.textContent=custom?'逐页份数 · 按页连续打印，留空沿用文件份数':booklet?'小册子按整份打印':collate.checked?'逐份打印 · 每份打完再打下一份':
    $('#duplex').value==='true'||perSide()>1?'逐张打印 · 同一张纸重复后再打下一张':'按页连打 · 同一页打完全部份数再打下一页';
  $('#preview-actions').hidden=!openedFile;
  $('#filmstrip').inert=Boolean(product?.sending);
  renderStrip();
  $('#preview-actions').inert=Boolean(product?.sending);
  $('#undo-position').disabled=!historyPositions.length;
  $('#open-presets').disabled=!controls.device.value||!installedPapers.length||Boolean(product?.sending);
  if(!preview)$('#clip-warning').hidden=true;

  $('#auto-direction-note').hidden=paper.label||orientation!=='auto';
  $('#auto-direction-note').textContent=effDir==='landscape'?'当前横向':'当前纵向';
  $('#open-rectify').disabled=!openedFile||loading||Boolean(product?.sending);
  const contentFlags=[];
  if($('#auto-rotate').checked)contentFlags.push('旋转');
  if($('#keep-layout').checked)contentFlags.push('沿用');
  if($('#print-profile').value!=='auto')contentFlags.push($('#print-profile').value==='label'?'标签':'办公');
  if(!adv.autoCenter)contentFlags.push('左上对齐');
  if(adv.hideBg)contentFlags.push('去背景');
  if(adv.grayscale)contentFlags.push('灰度');
  if($('#trim').checked)contentFlags.push('裁白边');
  const cSummary=$('#content-summary');
  if(cSummary){
    cSummary.textContent=contentFlags.length>1?contentFlags.length+' 项':contentFlags[0]||'居中';
    cSummary.dataset.tone=contentFlags.length?'info':'muted';
  }
  const advCount=countAdvancedActive(adv);
  const advSummary=$('#advanced-summary');
  if(advSummary){
    advSummary.textContent=advCount?advCount+' 项':'默认';
    advSummary.dataset.tone=advCount?'info':'muted';
  }
  const ovCount=countOverlayActive(adv);
  $('#open-overlay').toggleAttribute('data-active',ovCount>0);
  const ovBadge=$('#overlay-badge');
  if(ovBadge){ovBadge.hidden=!ovCount;ovBadge.textContent=String(ovCount);}
  for(const btn of $$('[data-overlay-tab]')){
    const k=btn.dataset.overlayTab;
    const active=k==='watermark'?adv.watermark.enabled:k==='header'?adv.header.enabled:k==='pagenum'?adv.pageNum.enabled:adv.split.enabled&&(adv.split.rows>1||adv.split.cols>1);
    btn.toggleAttribute('data-active',Boolean(active));
  }

  $('#feed-indicator').hidden = !paper.label;
  $('#pick-file').disabled = controls.remove.disabled = Boolean(product?.sending);
  $('#pages-button').disabled = Boolean(product?.sending);
  $('#pages-button').hidden = !openedFile;
  $('#edit-media').hidden=!openedFile;
  $('#camera').disabled=$('#edit-media').disabled=Boolean(product?.sending)||loading;
  $('#edit-media-label').textContent=openedFile?.type==='application/pdf'||/\.pdf$/i.test(openedFile?.name??'')?'裁剪':'裁剪纠偏';
  $('#edit-media').toggleAttribute('data-active',Boolean(currentItem()?.crop||currentItem()?.page_crops?.[activePage]));
  $('#pages-button-label').textContent = batch.length > 1 ? batch.length + ' 个文件' : batch[0]?.page_copies ? '逐页份数' : batch[0]?.range ? '已选页码' : '多文档 / 范围';
  $('#pages-button').toggleAttribute('data-active',batch.length>1||Boolean(batch[0]?.range));
  $('#retry-selected').disabled=!canPrint||areaPending;
  $('#trial').disabled = !canPrint || areaPending || !openedFile || Boolean(product?.sending);
  $('#preview-kind').hidden=Boolean(openedFile);
  $('#preview-kind').textContent='示例文档';
  const totalOut=Math.max(1,sheets.length);
  $('#page-jump').value=String(sheets.length?activeSheetIndex+1:1);
  $('#page-jump').max=String(totalOut);
  $('#page-jump').disabled=!preview||sheets.length<=1||loading;
  $('#page-count').textContent=String(totalOut);
  const atStart=!preview||activeSheetIndex<=0||loading;
  const atEnd=!preview||activeSheetIndex>=sheets.length-1||loading;
  $('#first-page').disabled=controls.previous.disabled=atStart;
  $('#last-page').disabled=controls.next.disabled=atEnd;
  controls.remove.hidden = !openedFile && !loading;
  const hasFile=Boolean(openedFile||loading);
  $('#pick-file').textContent = hasFile ? '更换文件' : '选择文件';
  $('#pick-file').classList.toggle('button-primary',!hasFile);
  $('#pick-file').classList.toggle('button-secondary',hasFile);
  $('#filename').textContent = openedFile?.name ?? (viewOnly()?'选择文档或图片':'拖入一个或多个文件');
  if (!product?.sending){
    const prior=batch.filter(item=>product?.status(item.file));
    const conflict=prior.length&&(prior.length!==batch.length||prior.every(i=>product.status(i.file)==='已接收')||prior.some(i=>product.original(i.file)!==controls.device.value));
    $('#send-label').textContent=conflict?'核对原批次':prior.length?'继续未提交的文件':batch.length>1?'提交 '+batch.length+' 个文件':'提交打印';
  }
  $('#file-meta').textContent = openedFile ? describeFile(openedFile) : viewOnly()?'PDF、PNG、JPEG':'PDF、PNG 或 JPEG · 支持粘贴图片';
  $('#copy-minus').disabled = copies() <= 1;
  $('#copy-plus').disabled = copies() >= 99;
  $('#send-print').disabled = batchBusy || !openedFile || !preview || loading || areaPending || !canPrint || Boolean(product?.sending);
  $('#choose-printer').hidden=!!controls.device.value||controls.device.disabled;
  $('#send-print').hidden=!$('#choose-printer').hidden;
  $('#device-select').title=controls.device.selectedOptions[0]?.textContent||'';
  controls.media.title=controls.media.selectedOptions[0]?.textContent||'';
  if (sheetViewport.clientWidth > 32 && sheetViewport.clientHeight > 32) updateSheet(paper, angle, gap);
}

function updateSheet(paper, angle, gap) {
  const inset=sheetViewport.clientHeight<135?10:32;
  sheetViewport.style.setProperty('--pan-x',sheetViewport.clientWidth/2+'px');
  sheetViewport.style.setProperty('--pan-y',sheetViewport.clientHeight/2+'px');
  sheetViewport.toggleAttribute('data-small',inset===10);
  const ratio = Math.min((sheetViewport.clientWidth - inset) / paper.width,
    (sheetViewport.clientHeight - inset) / (paper.height + (gap ?? 0))) * Number(controls.zoom.value);
  const width = Math.max(1, Math.floor(paper.width * ratio));
  const height = Math.max(1, Math.floor(paper.height * ratio));
  const x = offset('x');
  const y = offset('y');
  drawRulers(paper,width,height);
  sheet.style.setProperty('--paper-width', width + 'px');
  sheet.style.setProperty('--paper-height', height + 'px');
  sheet.style.setProperty('--gap-height', (gap ?? 0) * ratio + 'px');
  sheet.style.setProperty('--offset-x', x * width / paper.width + 'px');
  sheet.style.setProperty('--offset-y', y * height / paper.height + 'px');
  sheet.style.setProperty('--sample-rotation', angle + 'deg');
  $('#sheet-gap').hidden = !(gap > 0);
  $('#sample-office').hidden = Boolean(preview) || paper.label;
  $('#sample-label').hidden = Boolean(preview) || !paper.label;
  if (areaPending && preview) {
    drawing++;
    showPreviewMessage('正在读取可打印区域…');
  } else if (loading) {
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
    const sheets=activeSheets();
    const sheetIndex=Math.max(0,Math.min(Math.max(0,sheets.length-1),activeSheetIndex));
    const sheetSpec=sheets[sheetIndex]??{kind:'size',cols:1,rows:1,slots:[page]};
    const firstPageNum=sheetSpec.slots.find(Boolean)??page;
    const firstContent=await source.page(firstPageNum);
    if(ticket!==drawing)return;
    const nextAutoLand=firstContent.width>firstContent.height;
    if(orientation==='auto'&&nextAutoLand!==autoLandscape){
      autoLandscape=nextAutoLand;
      refresh();
      return;
    }
    const density=Math.min(Math.max(2,window.devicePixelRatio||1),3,4096/Math.max(width,height));
    const pxW=Math.max(1,Math.round(width*density));
    const pxH=Math.max(1,Math.round(height*density));
    let frame, edges=[0,0,0,0];
    if(manualGap && paper.custom && !needsClientComposite(adv,{isLabel:true})){
      frame=document.createElement('canvas');
      frame.width=pxW;frame.height=pxH;
      const ctx=frame.getContext('2d');
      ctx.imageSmoothingQuality='high';
      ctx.fillStyle='white';ctx.fillRect(0,0,pxW,pxH);
      ctx.scale(pxW/paper.width,pxH/paper.height);
      const options=geometry();
      const content=processed(firstContent,currentItem()?.page_crops?.[firstPageNum]??currentItem()?.crop,options.trim);
      const {rotation,box,edges:spill}=inspectPage(content,paper,options,0,isPDF(openedFile));
      edges=spill;
      const dots=labelPreview(content,paper,rotation,box);
      ctx.imageSmoothingEnabled=pxW<dots.width||pxH<dots.height;
      ctx.drawImage(dots,0,0,paper.width,paper.height);
    }else{
      const options=geometry();
      const rendered=await renderSheetToCanvas({
        doc:source,
        sheetSpec,
        sheetIndex,
        totalSheets:Math.max(1,sheets.length),
        paper,
        state:adv,
        pixelWidth:pxW,
        pixelHeight:pxH,
        rotation:profile==='label'?Number(controls.rotation.value):0,
        autoRotate:$('#auto-rotate').checked,
        offsetX:x,
        offsetY:y,
        processSource:(c,num)=>processed(c,currentItem()?.page_crops?.[num]??currentItem()?.crop,$('#trim').checked),
        inspectFn:(c,slot)=>inspectPage(c,paper,options,slot,isPDF(openedFile)),
        showGuides:true,
      });
      if(ticket!==drawing)return;
      frame=rendered.canvas;
      edges=rendered.edges;
    }
    const ctx=frame.getContext('2d');
    const cropped=edges.some(Boolean);
    $('#clip-warning').hidden=!cropped;
    $('#clip-warning .warn-text').textContent='超出 '+edges.map((v,i)=>v?['左','上','右','下'][i]+v:'').filter(Boolean).join('、')+' mm';
    if(cropped){
      ctx.fillStyle='#0071e3';
      const area=applyMargins(paper,adv);
      const line=2*paper.width/width;
      if(edges[0])ctx.fillRect(area.x,area.y,line,area.h);
      if(edges[1])ctx.fillRect(area.x,area.y,area.w,line);
      if(edges[2])ctx.fillRect(area.x+area.w-line,area.y,line,area.h);
      if(edges[3])ctx.fillRect(area.x,area.y+area.h-line,area.w,line);
    }
    canvas.width=frame.width;canvas.height=frame.height;
    canvas.getContext('2d').drawImage(frame,0,0);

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

function resumeSettings(){
  if(!pendingResume||!installedPapers.length||controls.device.value!==pendingResume.printer)return;
  const row=pendingResume;
  pendingResume=undefined;
  if(row.ui){
    const issue=presetIssue(row.ui,installedPapers,!$('#color-field').hidden,!$('#duplex-field').hidden);
    if(!issue)restore(row.ui);
  }
  $('#nup').value=String(row.options.nup||1);
  $('#trim').checked=!!row.options.trim;
  $('#auto-rotate').checked=!!row.options.auto_rotate;
  controls.copies.value=row.copies;
  $('#collate').checked=row.options.collate===true;
}
async function selectFiles(files) {
  const list = Array.from(files);
  if (!list.length || product.sending) return;
  if (list.length===1) return selectFile(list[0]);
  clearFile();
  const ticket = fileChange;
  if (list.length > 20) return showFileError('每批最多选择 20 个文件。');
  batchBusy = loading = true;
  refresh();
  const entries = [];
  try {
    for (const file of list) {
      if (!file.size || file.size > 48 * 1024 * 1024) throw Error(file.name + ' 为空或超过 48 MB。');
      const pdf = file.type === 'application/pdf' || /\.pdf$/i.test(file.name);
      if (!pdf && !/\.(png|jpg|jpeg)$/i.test(file.name) && !['image/png','image/jpeg'].includes(file.type)) throw Error('请选择 PDF、PNG 或 JPEG 文件。');
      const doc = pdf ? await (await import('./documents.js')).openPdf(file) : await openImage(file);
      const pages = doc.pages;
      let thumb;
      try { thumb=thumbnail(await doc.page(1,120)); } finally {await doc.dispose();}
      if (ticket !== fileChange) return;
      if (pages > 200) throw Error('PDF 最多支持 200 页。');
      await identify(file);
      if(ticket!==fileChange)return;
      entries.push({file, pages, thumb, range:''});
    }
    batchBusy = false;
    const resumed=product.restore(entries);
    await selectFile(entries[0].file, entries,resumed);
  } catch (error) {
    if (ticket !== fileChange) return;
    clearFile();
    showFileError('无法载入所选文件。' + error.message);
  }
}

async function selectFile(file, entries,resumed) {
  if (!file || product?.sending) return;
  clearFile(Boolean(entries));
  const ticket = fileChange;
  const isPdf = file.type === 'application/pdf' || /\.pdf$/i.test(file.name);
  const isImage = ['image/png', 'image/jpeg'].includes(file.type) || /\.(png|jpe?g)$/i.test(file.name);
  if (!isPdf && !isImage) return showFileError('请选择 PDF、PNG 或 JPEG 文件。');
  if (!file.size || file.size > 48 * 1024 * 1024) return showFileError('请选择小于或等于 48 MB 的非空文件。');
  showFileError('');
  loading = true;
  refresh();
  try {
    let next;
    await identify(file);
    if(ticket!==fileChange)return;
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
    if (next.pages > 200) {
      void Promise.resolve(next.dispose()).catch(() => {});
      showFileError('PDF 最多支持 200 页，请拆分后打印。');
      return;
    }
    const readPage = next.page;
    const cache=new Map();
    preview = {
      ...next,
      page(number, maxSize=4096, annotations) {
        const withAnn = annotations ?? ($('#content-annotations')?.value !== 'no');
        const key = number + ':' + (withAnn ? '1' : '0');
        if(!cache.has(key)){
          if(cache.size>=6)cache.delete(cache.keys().next().value);
          cache.set(key,readPage(number, maxSize, withAnn));
        }
        return cache.get(key);
      },
    };
    batch = entries ?? [{file,pages:next.pages,range:''}];
    openedFile = file;
    if(!entries)resumed=product.restore(batch);
    activePage=pageNumbers(currentItem().range,next.pages)[0]??1;
    if(resumed){
      pendingResume=resumed;
      resumeSettings();
      showFileError(pendingResume?'原批次使用「'+pendingResume.printer+'」，请核对打印机和参数。':'已恢复未完成批次，请核对页码和排版。');
    }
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

  clearFile();
  const revision = fileChange;
  test.toBlob((blob) => {
    if (revision !== fileChange) return;
    if (blob) void selectFile(new File([blob], '页坞打印-A4测试页.png', { type: 'image/png' }));
    else showFileError('无法生成 A4 测试页，请重试。');
  }, 'image/png');
}

$('#pick-file').addEventListener('click', () => fileInput.click());
fileInput.addEventListener('change', () => {
  void selectFiles(fileInput.files);
  fileInput.value = '';
});
function clearFile(preserve=false) {
  if(!preserve&&openedFile){
    controls.copies.value='1';
    if(!$('#keep-layout').checked){
      $('#nup').value='1';
      $('#trim').checked=$('#auto-rotate').checked=false;
    }
    dragOffset.x=dragOffset.y=0;
    historyPositions=[];
    setMoveMode(false);
    controls.zoom.value='1';
    sheetViewport.removeAttribute('data-zoomed');sheetViewport.scrollTo(0,0);
  }
  fileChange++;
  pendingResume=undefined;
  batch = [];
  batchBusy = false;
  void Promise.resolve(preview?.dispose()).catch(() => {});
  preview = undefined;
  openedFile = undefined;
  loading = false;
  activePage = 1;
  showFileError('');
  refresh();
  displayedSource = undefined;
}
controls.remove.addEventListener('click', () => {
  clearFile();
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
  void selectFiles(event.dataTransfer.files);
});
document.addEventListener('paste', (event) => {
  if ($('#print-title').closest('[hidden]') || document.querySelector('dialog[open]') || product?.sending || event.target.closest?.('input,textarea,select,[contenteditable]')) return;
  const photo = [...event.clipboardData.files].find((file) => ['image/png', 'image/jpeg'].includes(file.type));
  if (photo) {
    event.preventDefault();
    void selectFile(photo);
  }
});
controls.media.addEventListener('change',()=>{refresh();});
controls.device.addEventListener('change', () => chooseDevice(controls.device.value));
for (const name of ['media', 'width', 'height', 'rotation', 'scaling', 'copies', 'gap']) {
  controls[name].addEventListener('input', refresh);
}
for (const field of ['#color', '#duplex']) $(field).addEventListener('change', refresh);
controls.zoom.addEventListener('input', () => {
  const zoomed = Number(controls.zoom.value) > 1;
  sheetViewport.toggleAttribute('data-zoomed', zoomed);
  setMoveMode(false);
  refresh();
  sheetViewport.scrollTo(zoomed?(sheetViewport.scrollWidth-sheetViewport.clientWidth)/2:0,
    zoomed?(sheetViewport.scrollHeight-sheetViewport.clientHeight)/2:0);
});
$('#choose-printer').onclick=()=>{
  $('[data-print-view="settings"]').click();
  controls.device.focus();
  try{controls.device.showPicker?.();}catch{}
};
const fullscreen=document.createElement('dialog');
fullscreen.id='fullscreen-preview';
fullscreen.setAttribute('aria-label','全屏预览');
document.body.append(fullscreen);
const panel=$('#preview-stage'),expand=$('#expand');
const placeholder=document.createComment('preview');
function expandIcon(open){
  setIcon(expand,open?'shrink':'expand');
  expand.title=open?'退出全屏':'全屏预览';
  expand.setAttribute('aria-label',expand.title);
}
expand.onclick=()=>{
  if(fullscreen.open){fullscreen.close();return;}
  panel.before(placeholder);
  fullscreen.append(panel);expandIcon(true);
  fullscreen.showModal();expand.focus();
};
fullscreen.onclose=()=>{
  placeholder.replaceWith(panel);expandIcon(false);
  expand.focus({preventScroll:true});
};
window.addEventListener('hashchange',()=>fullscreen.close());
const printViewButtons = $$('[data-print-view]');
for (const button of printViewButtons) button.addEventListener('click', () => {
  printGrid.dataset.printPane = button.dataset.printView;
  for (const choice of printViewButtons) choice.setAttribute('aria-pressed', String(choice === button));
  refresh();
});
function position(){
  return {x:offset('x'),y:offset('y'),scale:controls.scaling.value};
}
function checkpoint(before){
  if(!before||JSON.stringify(before)===JSON.stringify(position()))return;
  historyPositions.push(before);
  if(historyPositions.length>20)historyPositions.shift();
  $('#undo-position').disabled=false;
}
function center(fit=false){
  const old=position();
  dragOffset.x=dragOffset.y=0;
  if(fit)controls.scaling.value='fit';
  checkpoint(old);refresh();
}
function setMoveMode(value){
  moving=value;
  $('#pan-view').setAttribute('aria-pressed',String(!moving));
  $('#move-print').setAttribute('aria-pressed',String(moving));
  canvas.toggleAttribute('data-moving',moving);
}
setMoveMode(false);
window.matchMedia('(max-width:960px),(pointer:coarse)').addEventListener('change',()=>setMoveMode(false));
$('#pan-view').onclick=()=>setMoveMode(false);
$('#move-print').onclick=()=>setMoveMode(true);
$('#undo-position').onclick=()=>{
  const old=historyPositions.pop();
  if(!old)return;
  dragOffset.x=old.x;dragOffset.y=old.y;controls.scaling.value=old.scale;refresh();
};
$('#center-print').onclick=()=>center();
$('#fix-clip').onclick=()=>center(true);
for (const field of [controls.width, controls.height]) field.addEventListener('change', () => {
  field.value = field === controls.width ? currentPaper().width : currentPaper().height;
  refresh();
});
$('#collate').onchange=refresh;
controls.copies.addEventListener('change', () => { controls.copies.value = copies(); refresh(); });
for (const button of directions) button.addEventListener('click', () => setDirection(button.dataset.direction));
$('#copy-minus').addEventListener('click', () => { controls.copies.value = copies() - 1; refresh(); });
$('#copy-plus').addEventListener('click', () => { controls.copies.value = copies() + 1; refresh(); });
function stepPreview(delta){
  const sheets=activeSheets();
  if(!sheets.length)return;
  activeSheetIndex=Math.max(0,Math.min(sheets.length-1,activeSheetIndex+delta));
  const slot=sheets[activeSheetIndex].slots.find(Boolean);
  if(slot)activePage=slot;
  refresh();
}
$('#first-page').onclick=()=>{activeSheetIndex=0;stepPreview(0);};
controls.previous.onclick=()=>stepPreview(-1);
controls.next.onclick=()=>stepPreview(1);
$('#last-page').onclick=()=>{const s=activeSheets();activeSheetIndex=Math.max(0,s.length-1);stepPreview(0);};
$('#page-jump').onchange=()=>{
  const sheets=activeSheets();
  if(!sheets.length)return;
  const target=Math.round(clamp($('#page-jump').valueAsNumber,1,sheets.length,activeSheetIndex+1))-1;
  activeSheetIndex=target;
  stepPreview(0);
};
$('#reset-settings').addEventListener('click', () => {
  historyPositions=[];
  for(const item of batch){delete item.page_copies;item.copies=undefined;item.range='';}
  rangeOwner=null;
  resetSettings();remember();
});
$('#settings-form').addEventListener('submit', event => {event.preventDefault(); sendBatch(false);});
function computeViewCrop(){
  if(canvas.hidden||!canvas.clientWidth)return null;
  const r=canvas.getBoundingClientRect(),v=sheetViewport.getBoundingClientRect();
  const x=Math.max(r.left,v.left),y=Math.max(r.top,v.top);
  const w=Math.min(r.right,v.right)-x,h=Math.min(r.bottom,v.bottom)-y;
  if(w<=2||h<=2)throw Error('请先将纸张移入可见区域。');
  return [(x-r.left)/r.width,(y-r.top)/r.height,w/r.width,h/r.height];
}
function submitOrdered(files,settings){
  if(!settings.options.trial&&files.some(file=>(file.copies??settings.copies)>1)){
    settings.options.collate=adv.printMode==='booklet'||$('#collate').checked;
  }
  void product.submit(files,settings);
}
async function sendBatch(trial,only=false) {
  if ($('#send-print').disabled) return;
  try{
    const paper=currentPaper();
    if(batch.some(i=>i.page_copies)&&(adv.printMode!=='size'||adv.split?.enabled)){
      throw Error('逐页份数请使用「大小」模式并关闭分割，或在文件范围中清除逐页份数。');
    }
    const viewCrop=adv.rangeMode==='view'?computeViewCrop():null;
    const annNo=isPDF(openedFile)&&$('#content-annotations')?.value==='no';
    const useComposite=needsClientComposite(adv,{viewCrop,isLabel:profile==='label'})||annNo;
    const effOri=effectiveOrientation();
    if(useComposite){
      const targetItems=(trial||only||singlePageMode())?[currentItem()]:batch;
      const progress=$('#checking');
      let canceled=false;
      progress.onsubmit=progress.oncancel=()=>{canceled=true;};
      $('#check-progress').textContent='正在合成打印页面…';
      progress.showModal();
      const builtFiles=[];
      try{
        const isLabel=profile==='label';
        const areaPaper={...paper,...driverArea};
        for(const [idx,entry] of targetItems.entries()){
          if(canceled)throw Error('已取消合成');
          const doc=entry.file===openedFile?preview:isPDF(entry.file)?await (await import('./documents.js')).openPdf(entry.file):await openImage(entry.file);
          try{
            const indices=resolvePageIndices(doc.pages,{
              rangeMode:entry.range&&!singlePageMode()?'custom':adv.rangeMode,
              rangeText:entry.range||'',
              currentPage:entry.file===openedFile?activePage:1,
              parity:adv.parity,
              reverse:adv.reverse,
            },pageNumbers);
            if(!indices.length)throw Error(entry.file.name+' 没有符合条件的页面。');
            let sheets=buildOutputSheets(indices,adv,areaPaper.width>areaPaper.height);
            if(trial)sheets=sheets.slice(0,1);
            const pdfBytes=await exportCompositePdf({
              doc,
              sheets,
              paper:areaPaper,
              state:adv,
              isLabel,
              rotation:isLabel?Number(controls.rotation.value):0,
              autoRotate:$('#auto-rotate').checked,
              offsetX:offset('x'),
              offsetY:offset('y'),
              processSource:(c,num)=>{
                const crop=viewCrop??entry.page_crops?.[num]??entry.crop;
                return processed(c,crop,$('#trim').checked);
              },
              onProgress:(p,total)=>{
                if(canceled)throw Error('已取消合成');
                $('#check-progress').textContent=`正在合成第 ${idx+1}/${targetItems.length} 个文件 · 第 ${p}/${total} 面…`;
              },
            });
            const outName=entry.file.name.replace(/\.[^.]+$/,'')+'-打印合成.pdf';
            const outFile=new File([pdfBytes],outName,{type:'application/pdf'});
            builtFiles.push({
              file:outFile,page_copies:trial?undefined:pageCopies(entry,indices),
              pages:sheets.length,
              copies:trial?1:(entry.copies??copies()),
              crop:null,
            });
          }finally{
            if(doc!==preview)await doc.dispose();
          }
        }
      }finally{
        progress.onsubmit=progress.oncancel=null;
        progress.close();
      }
      if(canceled)return;
      const baseUi={...snapshot(),orientation:effOri,scaling:'fit',rotation:'0',x:'0',y:'0'};
      const normRequest={
        printer:controls.device.value,
        ui:baseUi,
        paper,
        geometry:{rotation:0,nup:1,scaling:'fit',offset_x:0,offset_y:0,auto_rotate:false,trim:false},
        copies:trial?1:copies(),
        gap:labelGap(paper),
        items:builtFiles.map((b,i)=>({name:b.file.name,pages:b.pages,range:'',total:1,copies:b.copies,index:i})),
        current:0,
        trial,
        only:trial||only,
        pageSelection:product.pageSelection,
      };
      const plan=planPrint({kind:'submit',request:normRequest});
      if(plan.confirm&&!await confirmDialog({title:'确认提交打印',message:plan.confirm,okText:'确认打印'}))return;
      const submitFiles=plan.documents.map(({index,...item})=>({...item,page_copies:builtFiles[index].page_copies,file:builtFiles[index].file}));
      remember();
      submitOrdered(submitFiles,plan.settings);
      return;
    }

    const request={printer:controls.device.value,ui:{...snapshot(),orientation:effOri},paper,geometry:geometry(),
      copies:copies(),gap:labelGap(paper),items:batch.map(entry=>entry===currentItem()&&singlePageMode()?{...documentSettings(entry),range:String(activePage)}:documentSettings(entry)),
      current:batch.findIndex(item=>item.file===openedFile),trial,only:only||singlePageMode(),pageSelection:product.pageSelection};
    const plan=planPrint({kind:'submit',request});
    if(plan.confirm&&!await confirmDialog({title:'确认提交打印',message:plan.confirm,okText:'确认打印'}))return;
    const files=plan.documents.map(({index,...item})=>({...item,page_copies:trial?undefined:pageCopies(batch[index]),page_crops:batch[index].page_crops,file:batch[index].file}));
    remember();
    submitOrdered(files,plan.settings);
  } catch(error){showFileError(error.message);}
}

const tools = $('#print-tools');
const storageKey = () => 'yewu:settings:' + controls.device.value;
const fields = ['media','width','height','rotation','gap','scaling'];
function readLocal(key, fallback) {
  try {return JSON.parse(localStorage.getItem(key)) ?? fallback;} catch {return fallback;}
}
function writeLocal(key, value) {
  try {localStorage.setItem(key,JSON.stringify(value));return true;} catch {showFileError('浏览器未允许保存偏好。');}
}
const advStorageKey = () => 'yewu:adv:' + controls.device.value;
function snapshot() {
  const sc=controls.scaling.value;
  return {x:String(offset('x')),y:String(offset('y')),...Object.fromEntries(fields.map(key=>[key,key==='scaling'&&!['fit','fill','actual'].includes(sc)?'fit':controls[key].value])),orientation:effectiveOrientation(),
    formWidth:String(installedPapers.find(p=>p.id===controls.media.value)?.width??''),
    formHeight:String(installedPapers.find(p=>p.id===controls.media.value)?.height??''),
    mode:$('#print-profile').value,color:$('#color').value,duplex:$('#duplex').value};
}
function remember() {
  if (!installedPapers.length||!controls.device.value)return;
  writeLocal(storageKey(),{...snapshot(),x:'0',y:'0'});
  writeLocal(advStorageKey(),adv);
}
function presetDevice(){
  return {forms:installedPapers,color:!$('#color-field').hidden,duplex:!$('#duplex-field').hidden};
}
function restore(value) {
  if(value===undefined){
    const saved=readLocal(storageKey(),null);
    if(!saved)return;
    value={...saved,x:0,y:0};
    const savedAdv=readLocal(advStorageKey(),null);
    if(savedAdv)value={...value,adv:savedAdv};
  }
  if(!value)return;
  const {adv:advancedSettings,...item}=value;
  const restored=presetRule({kind:'restore',device:presetDevice(),item});
  if(!restored.fields)return;
  const saved=restored.fields;
  dragOffset.x=Number(value?.x)||0;dragOffset.y=Number(value?.y)||0;
  $('#print-profile').value=saved.mode;
  for(const key of fields)if(saved[key]!=null)controls[key].value=saved[key];
  for(const key of ['color','duplex'])if(saved[key]!=null)$('#'+key).value=saved[key];
  if(advancedSettings){
    try{
      const parsed=typeof advancedSettings==='string'?JSON.parse(advancedSettings):advancedSettings;
      adv={...defaultAdvancedState(),...parsed,
        margins:{...defaultAdvancedState().margins,...parsed.margins},
        watermark:{...defaultAdvancedState().watermark,...parsed.watermark},
        header:{...defaultAdvancedState().header,...parsed.header},
        pageNum:{...defaultAdvancedState().pageNum,...parsed.pageNum},
        split:{...defaultAdvancedState().split,...parsed.split},
      };
      if(['fit','actual','fill','shrink','custom'].includes(adv.scaleMode))controls.scaling.value=adv.scaleMode;
      syncAdvancedControls();
    }catch{}
  }
  setDirection(saved.orientation);
}
$('#settings-form').addEventListener('change',event=>{
  if (event.target !== controls.device) remember();
});
$('#settings-form').addEventListener('click',event=>{
  if (event.target.closest('[data-direction]')) remember();
});
function action(text,handler) {
  const button=document.createElement('button');
  button.className='text-button press';
  button.textContent=text;
  button.onclick=handler;
  return button;
}
let dragged,stripItems=[],stripCurrent;
function renderStrip(){
  const strip=$('#filmstrip');
  strip.hidden=batch.length<2;
  if(strip.hidden){strip.replaceChildren();stripItems=[];stripCurrent=null;return;}
  if(stripCurrent===openedFile&&batch.length===stripItems.length&&batch.every((it,i)=>it===stripItems[i]))return;
  stripItems=batch.slice();stripCurrent=openedFile;
  strip.replaceChildren(...batch.map((item,i)=>{
    const button=action('',()=>{if(item.file!==openedFile&&!product.sending)void selectFile(item.file,batch,pendingResume);});
    button.type='button';
    button.title=item.file.name;
    button.setAttribute('aria-label','预览 '+item.file.name);
    button.setAttribute('aria-pressed',String(item.file===openedFile));
    const badge=document.createElement('span');badge.textContent=i+1;
    const img=document.createElement('img');img.src=item.thumb;img.alt='';
    button.append(img,badge);
    reorder(button,item,i);
    return button;
  }));
  const selected=strip.querySelector('[aria-pressed=true]');
  if(selected)strip.scrollLeft=selected.offsetLeft-(strip.clientWidth-selected.clientWidth)/2;
}
function reorder(row,item,index){
  row.draggable=batch.length>1;
  row.ondragstart=e=>{
    if(e.target.closest('input')||product.sending){e.preventDefault();return;}
    dragged=item;e.dataTransfer.effectAllowed='move';e.dataTransfer.setData('text/plain',String(index));
  };
  row.ondragend=()=>{dragged=null;for(const b of document.querySelectorAll('[data-target]'))delete b.dataset.target;};
  row.ondragover=e=>{if(dragged){e.preventDefault();row.dataset.target='';}};
  row.ondragleave=()=>delete row.dataset.target;
  row.ondrop=e=>{
    e.preventDefault();
    if(!dragged||!batch.includes(dragged)||product.sending)return;
    batch.splice(batch.indexOf(dragged),1);batch.splice(index,0,dragged);
    dragged=null;renderList();
  };
}
function useFileRanges(){
  adv.parity='all';$('#page-parity').value='all';
  adv.rangeMode=currentItem()?.range?'custom':'all';
  rangeMode.value=adv.rangeMode;rangeOwner=null;activeSheetIndex=0;
}
$('#batch-clear').onclick=()=>{
  for(const item of batch){item.range='';delete item.page_copies;item.copies=undefined;}
  controls.copies.value='1';
  $('#bulk-range').value=$('#bulk-copies').value='';
  useFileRanges();renderList();
};
function renderList() {
  const list=$('#batch-list');
  const scroll=tools.open?list.scrollTop:0;
  list.replaceChildren();
  batch.forEach((item,index)=>{
    const row=document.createElement('div');
    row.className='tool-item document-row';
    row.classList.toggle('current-document',item===currentItem());
    const head=document.createElement('div');
    head.className='document-head';
    const serial=document.createElement('span');
    serial.className='document-number';
    serial.textContent=String(index+1).padStart(2,'0');
    head.append(serial);
    row.append(head);
    if(item.thumb) {
      const img=document.createElement('img');
      img.src=item.thumb;img.alt='';img.draggable=false;
      head.append(img);
    }
    const input=document.createElement('input');
    input.className='control press';
    reorder(row,item,index);
    input.placeholder='全部页，或输入 1,3-5';
    input.value=item.range;
    input.setAttribute('aria-label',item.file.name+' 页码');
    input.oninput=()=>{chosen=null;item.range=input.value;useFileRanges();update();};
    const qty=document.createElement('input');
    qty.type='number';qty.min=1;qty.max=99;qty.placeholder=copies()+' 份';
    qty.className='control press item-qty';qty.value=item.copies??'';
    qty.setAttribute('aria-label',item.file.name+' 份数');
    qty.oninput=()=>{item.copies=qty.value===''?undefined:Number(qty.value);update();};
    const titleBtn=action(item.file.name,()=>{
      if (validateRanges()) {tools.close();if(item.file!==openedFile)void selectFile(item.file,batch,pendingResume);}
    });
    titleBtn.className='text-button press item-title';
    titleBtn.title=item.file.name;
    const identity=document.createElement('div');
    identity.className='document-name';
    const meta=document.createElement('small');
    meta.textContent=[item.pages+' 页',item===currentItem()?'当前预览':'',product.status(item.file)].filter(Boolean).join(' · ');
    identity.append(titleBtn,meta);head.append(identity);
    const fields=document.createElement('div');
    fields.className='document-fields';row.append(fields);
    for(const [name,field] of [['页码',input],['份数',qty]]){
      const label=document.createElement('label');
      label.textContent=name;label.append(field);fields.append(label);
    }
    const rowActions=document.createElement('div');
    rowActions.className='tool-item-actions';
    for (const delta of [-1,1]) {
      const target=index+delta;
      const move=action(delta<0?'上移':'下移',()=>{
        [batch[index],batch[target]]=[batch[target],batch[index]];renderList();
      });
      move.className='button-subtle press';
      move.disabled=!batch[target];rowActions.append(move);
    }
    if(batch.length>1){
      const removeBtn=action('移除',()=>{
        const remaining=batch.filter(v=>v!==item);
        if(remaining.length===1&&remaining[0].copies!=null&&Number.isInteger(remaining[0].copies)&&remaining[0].copies>=1&&remaining[0].copies<=99){
          controls.copies.value=remaining[0].copies;remaining[0].copies=undefined;
        }
        if(item!==currentItem()){batch=remaining;renderList();return;}
        const next=remaining.find(v=>{try{pageNumbers(v.range,v.pages);return true;}catch{return false;}});
        if(!next){$('#tools-error').textContent='请先更正其他文件的页码。';return;}
        tools.close();
        void selectFile(next.file,remaining,pendingResume);
      });
      removeBtn.className='text-button text-button-danger press';
      rowActions.append(removeBtn);
    }
    if(batch.length>1)head.append(rowActions);
    const bar=document.createElement('div');
    bar.className='page-picks';
    const current=activePage;
    let chosen;
    const choices=[['all','全部页'],['first','第 1 页'],['current','当前页'],['odd','奇数页'],['even','偶数页']];
    for(const [mode,text] of choices){
      if(mode==='current'&&item!==currentItem())continue;
      if(item.pages===1&&mode!=='all')continue;
      const pick=action(text,()=>{
        input.value=mode==='first'?'1':mode==='current'?String(current):
          planPrint({kind:'shortcut',item:documentSettings(item),mode,current:activePage,nup:1});
        input.oninput();chosen=mode;update();
      });
      pick.type='button';pick.className='button-subtle';pick.dataset.pick=mode;
      bar.append(pick);
    }
    row.append(bar);
    const panel=document.createElement('div'),grid=document.createElement('div');
    panel.className='page-counts';grid.className='page-count-grid';
    const toggle=action('逐页份数',()=>{panel.hidden=!panel.hidden;update();});
    toggle.type='button';toggle.className='button-subtle';
    const reset=action('清除逐页份数',()=>{
      delete item.page_copies;
      for(const field of grid.querySelectorAll('input'))field.value='';
      update();
    });
    reset.type='button';reset.className='button-subtle';
    const note=document.createElement('small');
    note.textContent='留空沿用文件份数，仅打印所选页。';
    panel.append(note,reset,grid);
    panel.hidden=!item.page_copies;
    if(item.pages>1){bar.append(toggle);row.append(panel);}
    function createFields(){
      for(let n=1;n<=item.pages;n++){
        const label=document.createElement('label');
        const field=document.createElement('input');
        field.type='number';field.min='1';field.max='99';field.className='control';
        field.value=item.page_copies?.[n]??'';
        field.oninput=()=>{
          if(field.validity.valid){
            if(field.value)(item.page_copies??={})[n]=field.valueAsNumber;
            else if(item.page_copies){
              delete item.page_copies[n];
              if(!Object.keys(item.page_copies).length)delete item.page_copies;
            }
          }
          update();
        };
        label.append('第 '+n+' 页',field);grid.append(label);
      }
    }
    const hint=document.createElement('small');hint.className='row-hint';row.append(hint);
    function update(){
      let selected;
      try{selected=pageNumbers(item.range,item.pages);}catch{}
      if(!panel.hidden&&!grid.childElementCount)createFields();
      const included=selected?.length?new Set(selected):null;
      let total=0,invalid=!selected||!qty.validity.valid;
      for(const [i,field] of grid.querySelectorAll('input').entries()){
        field.placeholder=String(item.copies??copies());
        field.disabled=!!included&&!included.has(i+1);
        field.setAttribute('aria-invalid',String(!field.validity.valid));
        if(!field.validity.valid){invalid=true;panel.hidden=false;}
        if(!field.disabled)total+=item.page_copies?.[i+1]??item.copies??copies();
      }
      toggle.setAttribute('aria-expanded',String(!panel.hidden));
      toggle.textContent=item.page_copies?'逐页份数 · 已设置':'逐页份数';
      reset.disabled=!grid.querySelector('input[aria-invalid=true]')&&!item.page_copies;
      input.setAttribute('aria-invalid',String(!selected));
      qty.setAttribute('aria-invalid',String(!qty.validity.valid));
      hint.classList.toggle('field-error',invalid);
      const n=selected?.length||item.pages;
      hint.textContent=!selected?'页码需在 1 到 '+item.pages+' 之间，例如 1 或 1-'+item.pages:
        invalid?'请输入 1 到 99 的整数份数':item.page_copies?'已选 '+n+' 页 · 共 '+total+' 份':'已选 '+n+' 页 × '+(item.copies??copies())+' 份';
      const matches={
        all:!item.range,first:item.range==='1',current:item.range===String(current)
      };
      if(item.pages>1)for(const mode of ['odd','even']){
        matches[mode]=item.range===planPrint({kind:'shortcut',item:documentSettings(item),mode,current,nup:1});
      }
      const active=invalid?null:matches[chosen]?chosen:['all','first','odd','even','current'].find(k=>matches[k]);
      for(const b of bar.querySelectorAll('[data-pick]'))b.setAttribute('aria-pressed',String(b.dataset.pick===active));
      $('#tools-error').textContent='';
      if(row.isConnected)refresh();
    }
    update();
    list.append(row);
  });
  list.scrollTop=scroll;
  $('#sort-tip').hidden=$('#batch-bulk').hidden=batch.length<2;
  refresh();
}
$('#bulk-apply').onclick=()=>{
  const value=$('#bulk-copies').value,range=$('#bulk-range').value.trim();
  if(!$('#bulk-copies').checkValidity()){ $('#tools-error').textContent='请输入 1 至 99 份。';return;}
  try{
    if(!range&&!value){$('#tools-error').textContent='请填写统一页码或份数。';return;}
    if(range)for(const item of batch)pageNumbers(range,item.pages);
    for(const item of batch){
      if(range)item.range=range;
      if(value){delete item.page_copies;item.copies=Number(value);}
    }
    if(range)useFileRanges();
    $('#tools-error').textContent='';renderList();
  }catch(error){$('#tools-error').textContent=error.message;}
};
function validateRanges() {
  try {
    const invalid=$('#batch-list input[aria-invalid="true"]');
    if(invalid){invalid.focus();return false;}
    planPrint({kind:'validate',items:batch.map(documentSettings)});
    if(batch.length===1&&batch[0].copies!=null){
      controls.copies.value=String(batch[0].copies);batch[0].copies=undefined;
    }
    $('#tools-error').textContent='';
    showFileError('');
    return true;
  } catch(error) { $('#tools-error').textContent=error.message; return false; }
}
function openTools() {
  if(adv.rangeMode==='current'&&batch.length===1){batch[0].range=String(activePage);useFileRanges();}
  $('#tool-title').textContent=batch.length===1?'页码与份数':'文件顺序与页码 · '+batch.length+' 个文件';
  $('#preset-tools').hidden=true;
  $('#bulk-range').value=$('#bulk-copies').value='';
  $('#page-tools').hidden=false;
  $('#page-footer-actions').hidden=false;
  $('#tools-error').textContent='';
  $('#impose-label')?.toggleAttribute('hidden',profile==='label');
  $('#forget-trial').hidden=!product.hasTrial(openedFile);
  $('#forget-batch').hidden=!batch.some(i=>product.status(i.file));
  $('#retry-selected').hidden=!['待重试','待核对'].includes(product.status(openedFile));
  $('#match-result').textContent='试打只打印当前文件所选范围的第一面。';
  renderList();
  tools.showModal();
}
$('#pages-button').onclick=()=>openTools();
const closeTools=()=>{if ($('#page-tools').hidden || validateRanges()) tools.close();};
$('#close-tools').onclick=$('#close-tools-x').onclick=closeTools;
tools.oncancel=event=>{if (!$('#page-tools').hidden && !validateRanges()) event.preventDefault();};
tools.onclose=refresh;
function trySubmit(trial) {
  if(!validateRanges()) return;
  if(!$('#settings-form').checkValidity()) {$('#tools-error').textContent='请先检查纸张尺寸、位置和份数。';return;}
  tools.close(); void sendBatch(trial,!trial);
}
$('#trial').onclick=()=>trySubmit(true);
$('#forget-trial').onclick=async()=>{
  if(await confirmDialog({title:'清除试打回执',message:'确认已检查任务和实际出纸？清除后再次试打会生成新任务。',okText:'清除回执',danger:true})){
    product.forget([openedFile],true);tools.close();showFileError('');refresh();
  }
};
$('#forget-batch').onclick=async()=>{
  if(await confirmDialog({title:'放弃旧批次',message:'将清除本批次的网页回执。已接收的文件可能重复打印，确认已核对任务列表并重新开始吗？',okText:'确认放弃',danger:true})){
    product.forget(batch.map(i=>i.file));tools.close();refresh();
  }
};
$('#retry-selected').onclick=()=>trySubmit(false);
$('#print-profile').onchange=()=>{refresh();remember();};
for(const field of ['nup','auto-rotate','trim'])$('#'+field).onchange=()=>{
  if(field==='nup'){
    const n=Number($('#nup').value)||1;
    adv.nupCount=n;
    if(n>1&&adv.printMode!=='nup')setPrintMode('nup');
    else if(n===1&&adv.printMode==='nup')setPrintMode('size');
  }
  activeSheetIndex=0;refresh();remember();
};
$('#match-paper').onclick=async()=>{
  const file=openedFile;
  try {
    const page=await preview.page(activePage);
    if(file!==openedFile || !tools.open) return;
    const match=matchingForm(installedPapers,page.width,page.height);
    const message=$('#match-result');
    const dims=millimeters.format(page.width)+' × '+millimeters.format(page.height)+' mm';
    if(profile==='label' && manualGap && core.label(page.width,page.height)) {
      if(!await confirmDialog({title:'匹配自定义标签尺寸',message:'将本批次的自定义标签设为 '+dims+'？图片以 96 dpi 估算，请确认与实物匹配。',okText:'应用尺寸'})) return;
      controls.media.value='custom';
      controls.width.value=page.width.toFixed(1);
      controls.height.value=page.height.toFixed(1);
      refresh();remember();message.textContent='已匹配自定义标签 · '+dims;return;
    }
    if(!match || (profile==='label' && match.direction==='landscape')) {
      message.textContent=dims+' · 未匹配到合适的驱动纸型，保留当前设置。';return;
    }
    const form=installedPapers.find(p=>p.id===match.id);
    if(!await confirmDialog({title:'匹配驱动纸型',message:'按当前页 '+dims+' 为本批次选择「'+form.name+'」？图片以 96 dpi 估算。',okText:'应用纸型'})) return;
    controls.media.value=match.id;
    setDirection(match.direction); remember();
    message.textContent='已选择 '+form.name+' · '+dims;
  }catch{ $('#tools-error').textContent='无法读取当前页尺寸。'; }
};
const presetKey=()=>'yewu:presets:'+controls.device.value;
function renderPresets(){
  const list=$('#preset-list');
  list.replaceChildren();
  const entries=presetRule({kind:'menu',device:presetDevice(),saved:readLocal(presetKey(),[])});
  const items=entries.filter(e=>e.saved).map(e=>e.item);
  for(const {item,saved} of entries){
    if(!saved && item.media==='custom')continue;
    const row=document.createElement('div');
    row.className='tool-item';
    row.append(action(item.name,async()=>{
      const issue=presetIssue(item,installedPapers,!$('#color-field').hidden,!$('#duplex-field').hidden);
      if(issue){$('#tools-error').textContent=issue;return;}
      if((copies()>1||batch.some(entry=>entry.copies!=null))&&!await confirmDialog({title:'应用常用方案',message:'应用方案「'+item.name+'」将把本批次的份数统一重置为 1，继续吗？',okText:'应用方案'}))return;
      historyPositions=[];
      $('#nup').value=item.nup||'1';
      $('#trim').checked=item.trim==='true';
      $('#auto-rotate').checked=item.auto==='true';
      controls.copies.value='1';
      for(const entry of batch){delete entry.page_copies;entry.copies=undefined;}
      restore(item);refresh();tools.close();
    }));
    if(saved){
      const del=action('删除',async()=>{
        if(!await confirmDialog({title:'删除方案',message:'确定删除常用方案「'+item.name+'」？',okText:'删除',danger:true}))return;
        writeLocal(presetKey(),items.filter(v=>v!==item));renderPresets();
      });
      del.className='text-button text-button-danger press';
      row.append(del);
    }
    list.append(row);
  }
  $('#preset-heading').hidden=!list.childElementCount;
  const labels=installedPapers.some(p=>p.id==='custom');
  $('#template-tools').hidden=!labels;
  if(labels)renderTemplates();
  $('#preset-kind').hidden=!labels||controls.media.value!=='custom';
  if($('#preset-kind').hidden)$('#preset-kind').value='preset';
  syncPresetKind();
}
function syncPresetKind(){
  const size=$('#preset-kind').value==='template';
  $('#preset-name').placeholder=size?'例如 货架标签':'输入方案名称';
  $('#preset-save').textContent=size?'保存尺寸':'保存当前方案';
  $('#preset-help').textContent=size?'保存当前标签尺寸、间隙与位置，可在支持自定义标签的打印机上使用。':'保存这台打印机的纸张、方向、缩放、色彩、双面、排版和位置。套用方案时份数重置为 1。';
}
$('#preset-kind').onchange=syncPresetKind;
$('#open-presets').onclick=()=>{
  $('#page-tools').hidden=true;
  $('#preset-kind').value='preset';
  $('#preset-tools').hidden=false;
  $('#page-footer-actions').hidden=true;
  $('#tool-title').textContent='常用方案';
  $('#preset-queue').textContent=product?.online?controls.device.value:(controls.device.selectedOptions[0]?.textContent||controls.device.value);
  $('#preset-name').value='';$('#tools-error').textContent='';
  renderPresets();tools.showModal();
};
$('#preset-save').onclick=async()=>{
  const name=$('#preset-name').value.trim();
  if(!name||!$('#settings-form').checkValidity()){
    $('#tools-error').textContent='请填写名称，确认打印参数和纸型有效。';return;
  }
  if($('#preset-kind').value==='template'){
    if(controls.media.value!=='custom')return;
    if(await savePreset(templateKey,{...snapshot(),name},true)){
      $('#preset-name').value='';$('#tools-error').textContent='';renderTemplates();
    }
    return;
  }
  const safeNup=['1','2','4'].includes(String(perSide()))?String(perSide()):'1';
  const item={...snapshot(),name,nup:safeNup,trim:String($('#trim').checked),auto:String($('#auto-rotate').checked)};
  if(await savePreset(presetKey(),item,false)){
    $('#preset-name').value='';$('#tools-error').textContent='';renderPresets();
  }
};
async function savePreset(key,item,template){
  try{
    const {replace,items}=presetRule({kind:'save',item,saved:readLocal(key,[]),template});
    if(replace&&!await confirmDialog({title:'覆盖同名方案',message:'已存在名为「'+item.name+'」的方案，是否覆盖？',okText:'覆盖'}))return false;
    return writeLocal(key,items);
  }catch(error){$('#tools-error').textContent=error.message;return false;}
}
const templateKey='yewu:templates';
function renderTemplates(){
  const list=$('#template-list');
  list.replaceChildren();
  const {items,count}=presetRule({kind:'templates',saved:readLocal(templateKey,[])});
  const custom=items.slice(0,count);
  items.forEach((item,i)=>{
    const row=document.createElement('div');
    row.className='tool-item';
    row.append(action(item.name,()=>{historyPositions=[];restore(item);refresh();remember();tools.close();}));
    if(i<custom.length){
      const del=action('删除',async()=>{
        if(!await confirmDialog({title:'删除标签模板',message:'确定删除模板「'+item.name+'」？',okText:'删除',danger:true}))return;
        custom.splice(i,1);writeLocal(templateKey,custom);renderTemplates();
      });
      del.className='text-button text-button-danger press';
      row.append(del);
    }
    list.append(row);
  });
}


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

let moveFrame;
const openEditor=mountPreviewTools({
  source:()=>({item:currentItem(),number:activePage,page:()=>preview.page(activePage),dx:offset('x'),dy:offset('y'),paper:driverArea??currentPaper()}),
  busy:()=>loading||product?.sending||!preview,
  moving:()=>moving,
  change:async (file,item)=>{
    const thumb=thumbnail(await (await openImage(file)).page(1));
    if(item!==currentItem())return;
    const entries=batch.map(other=>other===item?{file,range:'',pages:1,thumb,copies:item.copies}:other);
    await selectFile(file,entries);
  },
  apply:refresh,zoom:controls.zoom,
  move:(x,y,done)=>{
    if(done){checkpoint({x:done.dx,y:done.dy,scale:controls.scaling.value});return;}
    dragOffset.x=clamp(x,-50,50,0);
    dragOffset.y=clamp(y,-50,50,0);
    cancelAnimationFrame(moveFrame);moveFrame=requestAnimationFrame(refresh);
  }
});
$('#camera').onclick=()=>$('#photo-input').click();
$('#photo-input').onchange=async e=>{
  const file=e.target.files[0];e.target.value='';
  if(!file||product?.sending)return;
  try{
    let photo=file;
    if(!['image/jpeg','image/png'].includes(photo.type)){
      const content=await openImage(photo),img=content.bitmap,frame=document.createElement('canvas');
      frame.width=img.width;frame.height=img.height;frame.getContext('2d').drawImage(img,0,0);
      const blob=await new Promise(resolve=>frame.toBlob(resolve,'image/jpeg',.96));
      if(!blob)throw Error();
      photo=new File([blob],'拍照.jpg',{type:'image/jpeg'});
    }
    await selectFile(photo);
    if(openedFile===photo)await openEditor(true);
  }catch{showFileError('照片无法解码，请使用 JPEG 或 PNG。');}
};
chooseDevice('office');
setSidebarOpen(false);
showPage();
new ResizeObserver(() => refresh()).observe(sheetViewport);
new MutationObserver(()=>refresh()).observe(document.documentElement,{attributes:true,attributeFilter:['data-theme']});

product = mountProduct({
  icon:setIcon,
  setDeviceList(queues, selected) {
    const extra = selected ? 0 : 1;
    if (controls.device.value === (selected ?? '') &&
        controls.device.options.length === queues.length + extra &&
        controls.device.disabled === !queues.length &&
        queues.every((q, i) => controls.device.options[i + extra].value === q.name && controls.device.options[i + extra].text === display(q.name))) return;
    controls.device.replaceChildren(...queues.map((queue) => new Option(display(queue.name), queue.name)));
    if (queues.length && !selected) controls.device.add(new Option('请选择打印机', ''), 0);
    if (!queues.length) controls.device.add(new Option('暂无可用打印机', ''));
    controls.device.value = selected ?? '';
    controls.device.disabled = !queues.length;
  },
  preflight,
  chooseBatch(message,printer){
    const dialog=$('#batch-choice');
    $('#choice-info').textContent=message;
    dialog.returnValue='cancel';
    return new Promise(resolve=>{
      dialog.onclose=()=>{
        const choice=dialog.returnValue;
        if(choice==='resume'){
          if(Array.from(controls.device.options).some(o=>o.value===printer)){
            const same=controls.device.value===printer;
            controls.device.value=printer;
            const row=product.restore(batch,printer);
            if(row)pendingResume=row;
            if(same)resumeSettings();
            else void product.selectQueue(printer);
            showFileError('请重新选择原批次文件并核对已接收项。');
          }else showFileError('原打印机不可用，请先检查设备。');
        }
        resolve(choice);
      };
      dialog.showModal();
    });
  },
  ready(){return canPrint&&Boolean(layoutKey||!areaPending);},
  unavailable() { canPrint = false; refresh(); },
  setCapabilities(model, preserve = false) {
    const media = controls.media.value;
    if(!preserve){historyPositions=[];}
    const sameForms = preserve && JSON.stringify(installedPapers) === JSON.stringify(model.papers);
    canPrint = Boolean(model && !model.offline);
    manualGap = model?.manual_gap === true;
    installedPapers = model ? model.papers : [];
    detectedProfile=model?.label?'label':'office';
    setProfile(detectedProfile);
    if (!sameForms) controls.media.replaceChildren(...(installedPapers.length ? installedPapers : papers.office).map((paper) => new Option(paper.name, paper.id)));
    $('#color-field').hidden = !model?.color;
    $('#duplex-field').hidden = !model?.duplex;
    renderPresets();
    if (!preserve) {
      resetSettings();
      if (model) {restore();resumeSettings();refresh();}
    } else {
      if (!model.color) $('#color').value = '';
      if (!model.duplex) $('#duplex').value = '';
      if (!sameForms) {
        layoutKey = undefined;
        const selected=installedPapers.find(p=>p.id===media);
        if(selected) controls.media.value=media;
      }
      refresh();
    }
  },
  previewA4Test,
  refresh,
});
product.showPage(pages.find((page) => !page.hidden)?.dataset.view);
document.addEventListener('yewu-language-change', refresh);
