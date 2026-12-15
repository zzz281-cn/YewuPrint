// A worker gets a structured clone of the compiled code. Each realm creates
// its own instance, so the mutable image and JSON buffers are never shared.
let compiled;
export function provideModule(module){
  if(module instanceof WebAssembly.Module)compiled=Promise.resolve(module);
}
export function getModule(load){
  return compiled??=load().then(bytes=>WebAssembly.compile(bytes));
}
