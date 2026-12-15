import {provideModule} from './wasm-module.js';
// Register synchronously. Module workers may dispatch the first message
// while a static import is still awaiting the WASM fetch.
self.onmessage=async({data:{pixels,quad,module}})=>{
  try{
    provideModule(module);
    const {rectifyPixels}=await import('./geometry.js');
    const result=rectifyPixels(pixels,quad);
    self.postMessage(result,[result.data.buffer]);
  }catch(e){
    self.postMessage({error:e.message});
  }
};
