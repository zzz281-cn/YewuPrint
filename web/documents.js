import { getDocument, GlobalWorkerOptions } from 'pdfjs-dist/legacy/build/pdf.mjs';
import workerUrl from 'pdfjs-dist/legacy/build/pdf.worker.min.mjs?url';

import resources from 'virtual:pdf-data';

class LocalPdfData {
  async fetch({filename}){
    if(!Object.hasOwn(resources,filename))throw Error('缺少 PDF 资源 '+filename);
    return Uint8Array.from(atob(resources[filename]),c=>c.charCodeAt(0));
  }
}

GlobalWorkerOptions.workerSrc = workerUrl;

export async function openPdf(file) {
  const task = getDocument({ data: await file.arrayBuffer(), BinaryDataFactory:LocalPdfData, useWorkerFetch:false, cMapPacked:true, useSystemFonts:true, isEvalSupported: false });
  try {
    const document = await task.promise;
    return {
      pages: document.numPages,
      dispose: () => task.destroy(),
      async size(number) {
        const view=(await document.getPage(number)).getViewport({scale:1});
        return {width:view.width*25.4/72,height:view.height*25.4/72};
      },
      async page(number, maxSize=4096, annotations=true) {
        const page = await document.getPage(number);
        const original = page.getViewport({ scale: 1 });
        const scale = Math.min(240/72, maxSize / Math.max(original.width, original.height));
        const viewport = page.getViewport({ scale });
        const canvas = window.document.createElement('canvas');
        canvas.width = Math.ceil(viewport.width);
        canvas.height = Math.ceil(viewport.height);
        await page.render({ canvas, viewport, intent:'print', annotationMode:annotations?1:0, background:'#fff' }).promise;
        return { bitmap: canvas, width: original.width * 25.4 / 72, height: original.height * 25.4 / 72 };
      },
    };
  } catch (error) {
    await task.destroy();
    throw error;
  }
}
