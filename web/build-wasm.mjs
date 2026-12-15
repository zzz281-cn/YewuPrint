import {execFileSync} from 'node:child_process';
import {copyFileSync} from 'node:fs';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';

const cwd=fileURLToPath(new URL('../',import.meta.url));
const args=['--locked','--profile','wasm','-p','print-core','--target','wasm32-unknown-unknown','--message-format=json'];
const output=execFileSync('cargo',['build',...args],{cwd,encoding:'utf8',stdio:['ignore','pipe','inherit']});
const wasm=output.trim().split('\n').map(line=>JSON.parse(line)).flatMap(x=>x.filenames||[]).find(path=>path.endsWith('.wasm'));
if(!wasm)throw Error('未找到 print-core 的 WASM 产物');
copyFileSync(wasm,join(cwd,'web','print_core.wasm'));
