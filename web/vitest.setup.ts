/// <reference types="node" />
import { readFileSync } from 'node:fs';
import { initSync } from '#lib/wasm.ts';

// Node cannot `fetch` a file, so `loadWasm` works only in a browser.
const path = new URL('src/lib/wasm/bc_wasm_bg.wasm', import.meta.url);
initSync({ module: readFileSync(path) });
