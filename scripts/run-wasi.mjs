#!/usr/bin/env node
// Runs a wasm32-wasip1 program on V8, the engine Chromium uses, for timings that wasmtime can't give:
//   node scripts/run-wasi.mjs target/wasm32-wasip1/release/examples/bot_cost.wasm [args]
import { readFile } from 'node:fs/promises';
import { WASI } from 'node:wasi';

const [file, ...args] = process.argv.slice(2);
const wasi = new WASI({ version: 'preview1', args: [file, ...args], returnOnExit: true });
const { instance } = await WebAssembly.instantiate(await readFile(file), wasi.getImportObject());
process.exitCode = wasi.start(instance);
