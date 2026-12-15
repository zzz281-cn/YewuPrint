import {run} from './core.js';
export function read(key,fallback=''){
  try{return localStorage.getItem('yewu:'+key)??fallback;}catch{return fallback;}
}
export function save(key,value){
  try{localStorage.setItem('yewu:'+key,value);return true;}catch{return false;}
}
export const alias=name=>read('alias:'+name).trim().slice(0,24);
export const display=name=>alias(name)?alias(name)+' · '+name:name;

export function mountTheme(){
  const system=matchMedia('(prefers-color-scheme: dark)');
  const menu=document.querySelector('#theme');
  const current=read('theme');
  menu.value=['dark','light'].includes(current)?current:'system';
  function apply(){
    const dark=menu.value==='system'?system.matches:menu.value==='dark';
    document.documentElement.dataset.theme=dark?'dark':'light';
    document.querySelector('meta[name="theme-color"]').content=dark?'#17192c':'#f8fafc';
  }
  menu.onchange=()=>{save('theme',menu.value);apply();};
  system.addEventListener('change',apply);
  apply();
}

export function confirmDialog({title='请确认',message='',okText='确认',cancelText='取消',danger=false}={}){
  const dialog=document.querySelector('#confirm-dialog');
  if(!dialog?.showModal)return Promise.resolve(globalThis.confirm?.(message)??false);
  const titleEl=dialog.querySelector('#confirm-title');
  const msgEl=dialog.querySelector('#confirm-message');
  const inputWrap=dialog.querySelector('#confirm-input-wrap');
  const okBtn=dialog.querySelector('#confirm-ok');
  const cancelBtn=dialog.querySelector('#confirm-cancel');
  titleEl.textContent=title;
  msgEl.textContent=message;
  msgEl.hidden=!message;
  inputWrap.hidden=true;
  okBtn.textContent=okText;
  okBtn.className='button press '+(danger?'button-danger':'button-primary');
  cancelBtn.textContent=cancelText;
  dialog.returnValue='cancel';
  return new Promise(resolve=>{
    cancelBtn.onclick=()=>dialog.close('cancel');
    dialog.onclose=()=>{cancelBtn.onclick=null;dialog.onclose=null;resolve(dialog.returnValue==='ok');};
    dialog.showModal();
  });
}

export function promptDialog({title='请输入',label='',message='',value='',placeholder='',okText='保存'}={}){
  const dialog=document.querySelector('#confirm-dialog');
  if(!dialog?.showModal)return Promise.resolve(globalThis.prompt?.(title,value)??null);
  const titleEl=dialog.querySelector('#confirm-title');
  const msgEl=dialog.querySelector('#confirm-message');
  const inputWrap=dialog.querySelector('#confirm-input-wrap');
  const inputLabel=dialog.querySelector('#confirm-input-label');
  const input=dialog.querySelector('#confirm-input');
  const okBtn=dialog.querySelector('#confirm-ok');
  const cancelBtn=dialog.querySelector('#confirm-cancel');
  titleEl.textContent=title;
  msgEl.textContent=message;
  msgEl.hidden=!message;
  inputWrap.hidden=false;
  inputLabel.textContent=label;
  inputLabel.hidden=!label;
  input.value=value;
  input.placeholder=placeholder;
  okBtn.textContent=okText;
  okBtn.className='button button-primary press';
  cancelBtn.textContent='取消';
  dialog.returnValue='cancel';
  return new Promise(resolve=>{
    cancelBtn.onclick=()=>dialog.close('cancel');
    dialog.onclose=()=>{
      const ok=dialog.returnValue==='ok';
      cancelBtn.onclick=null;dialog.onclose=null;
      resolve(ok?input.value:null);
    };
    dialog.showModal();
    input.focus();
    input.select();
  });
}

const notifications=(pending,items)=>run('reports',{kind:'notifications',watch:[...pending],items});
export function completed(pending,jobs){
  return notifications(pending,jobs).indices.map(i=>jobs[i]);
}

export function mountAlerts(){
  const toast=document.querySelector('#job-toast'),link=toast.querySelector('a');
  const mode=document.querySelector('#notify-mode');
  let timer;
  const hide=()=>{toast.hidden=true;clearTimeout(timer);};
  link.onclick=toast.querySelector('button').onclick=hide;
  const enabled=()=>window.isSecureContext && window.Notification?.permission==='granted' && read('notify')==='yes';
  function message(text){
    clearTimeout(timer);
    link.textContent=text;
    toast.hidden=false;
    timer=setTimeout(hide,8000);
  }
  function sync(){
    mode.textContent=enabled()?'桌面通知已开':'开启桌面通知';
    mode.setAttribute('aria-pressed',String(!!enabled()));
    mode.hidden=!window.isSecureContext||!window.Notification;
  }
  sync();
  mode.onclick=async()=>{
    if(enabled())save('notify','no');
    else {
      try{
        if(await Notification.requestPermission()!=='granted'||!save('notify','yes')) throw Error();
        message('已开启桌面通知，请保持工作台打开。');
      }catch{message('无法启用桌面通知，仍会提供页内提醒。');}
    }
    sync();
  };
  let prior=[];
  try{prior=JSON.parse(sessionStorage.getItem('yewu:watch')||'[]');}catch{}
  const pending=new Set(Array.isArray(prior)?prior:[]);
  function persist(){
    try{sessionStorage.setItem('yewu:watch',JSON.stringify([...pending]));}catch{}
  }
  return {
    get waiting(){return pending.size>0;},
    watch(ids){for(const id of ids)pending.add(id);persist();},
    update(jobs){
      const {pending:remaining,summary:counts}=notifications(pending,jobs);
      pending.clear();
      for(const id of remaining)pending.add(id);
      persist();
      if(!counts)return;
      message(counts+'，查看任务');
      if(enabled()&&document.hidden){
        try{new Notification('页坞打印',{body:counts}).onclick=()=>{window.focus();location.hash='jobs';};}catch{}
      }
    },
    message
  };
}
