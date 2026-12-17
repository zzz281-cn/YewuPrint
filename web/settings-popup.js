// The two triggers keep their grid cells while the options float over the form.
export function mountSettingsPopups(){
  let active;
  function close(restore=false){
    if(!active)return;
    const {button,panel}=active;
    active=null;
    panel.hidden=true;
    button.setAttribute('aria-expanded','false');
    if(restore)button.focus({preventScroll:true});
  }
  function place(){
    if(!active)return;
    const {button,panel}=active;
    const rect=button.getBoundingClientRect();
    const fields=button.closest('.settings-fields').getBoundingClientRect();
    if(!rect.width||rect.bottom<fields.top||rect.top>fields.bottom){close();return;}
    const below=innerHeight-rect.bottom-18,above=rect.top-18;
    panel.style.width=Math.min(innerWidth-24,Math.max(330,fields.width))+'px';
    panel.style.left=Math.max(12,Math.min(fields.left,innerWidth-panel.offsetWidth-12))+'px';
    panel.style.maxHeight=Math.max(above,below)+'px';
    const height=panel.offsetHeight;
    panel.style.top=(below>=height||below>=above?rect.bottom+6:rect.top-height-6)+'px';
  }
  for(const button of document.querySelectorAll('.settings-trigger')){
    const panel=document.getElementById(button.getAttribute('aria-controls'));
    button.onclick=()=>{
      const same=active?.button===button;
      close();
      if(same)return;
      active={button,panel};
      button.setAttribute('aria-expanded','true');
      panel.hidden=false;
      panel.scrollTop=0;
      place();
    };
    panel.querySelector('[data-reset-options]').onclick=()=>{
      for(const field of panel.querySelectorAll('input[type=checkbox],select')){
        if(field.type==='checkbox')field.checked=field.defaultChecked;
        else field.selectedIndex=0;
        field.dispatchEvent(new Event('change',{bubbles:true}));
      }
      place();
    };
    panel.addEventListener('click',e=>{
      if(e.target.closest('[data-close-options],.toolset button'))close(true);
    });
  }
  function outside(e){
    if(active&&!active.panel.contains(e.target)&&!active.button.contains(e.target))close();
  }
  document.addEventListener('pointerdown',outside,true);
  document.addEventListener('focusin',outside);
  document.addEventListener('keydown',e=>{
    if(active&&e.key==='Escape'){e.preventDefault();close(true);}
  });
  window.addEventListener('resize',place);
  window.addEventListener('hashchange',()=>close());
  document.addEventListener('scroll',e=>{
    if(active&&!active.panel.contains(e.target))place();
  },true);
}