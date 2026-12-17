import {readdirSync,readFileSync} from 'node:fs';
import {join} from 'node:path';

// Embed the offline PDF resources in the lazy documents chunk. The Windows
// installer only serves hashed assets, with no node_modules or CDN access.
const pdfData={
  name:'local-pdf-data',
  resolveId(id){if(id==='virtual:pdf-data')return '\0'+id;},
  load(id){
    if(id!=='\0virtual:pdf-data')return;
    const data={};
    for(const folder of ['cmaps','standard_fonts','wasm']){
      const dir=join(import.meta.dirname,'node_modules/pdfjs-dist',folder);
      for(const name of readdirSync(dir)){
        if(/\.(bcmap|ttf|pfb|wasm)$/.test(name))data[name]=readFileSync(join(dir,name),'base64');
      }
    }
    return 'export default '+JSON.stringify(data);
  }
};
export default {
  plugins:[pdfData],
  worker:{format:'es'},
  build:{target:'esnext',assetsInlineLimit:0}
};