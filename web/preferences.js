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
    document.querySelector('meta[name="theme-color"]').content=dark?'#161618':'#f5f5f7';
  }
  menu.onchange=()=>{save('theme',menu.value);apply();};
  system.addEventListener('change',apply);
  apply();
}

export function completed(pending,jobs){
  return jobs.filter(j=>pending.has(j.id)&&['handed_off','failed','uncertain','canceled'].includes(j.status));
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
      const done=completed(pending,jobs);
      for(const j of done)pending.delete(j.id);
      // The endpoint returns only recent tasks. Do not poll forever for an expired receipt.
      for(const id of pending)if(!jobs.some(j=>j.id===id))pending.delete(id);
      persist();
      if(!done.length)return;
      const counts=Object.entries({failed:'提交失败',uncertain:'输出待确认',handed_off:'已交给 Windows',canceled:'已请求取消'})
        .map(([status,label])=>[done.filter(j=>j.status===status).length,label])
        .filter(([n])=>n).map(([n,label])=>n+' 项'+label).join(' · ');
      message(counts+'，查看任务');
      if(enabled()&&document.hidden){
        try{new Notification('页坞打印',{body:counts}).onclick=()=>{window.focus();location.hash='jobs';};}catch{}
      }
    },
    message
  };
}
