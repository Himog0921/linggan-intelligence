import * as ort from 'onnxruntime-web/wasm';
import { encoder, cosine } from './bge';

export type Job = { id:number; moduleUrl:string; dataUrl:string; queries:string[]; documents:string[] };
export type Result = { id:number; scores:Float32Array[]; elapsed:number } | { id:number; failed:true };

async function unpack(base64:string) {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i=0;i<binary.length;i++) bytes[i]=binary.charCodeAt(i);
  return new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'))).arrayBuffer();
}

async function load({moduleUrl,dataUrl}:Job) {
  const assets = await fetch(dataUrl);
  if (!assets.ok) throw new Error('本地模型资源不可用');
  const {model,wasm,vocab} = await assets.json() as {model:string;wasm:string;vocab:string[]};
  ort.env.wasm.numThreads = 1;
  ort.env.wasm.wasmPaths = {mjs: new URL(moduleUrl, self.location.origin).href};
  ort.env.wasm.wasmBinary = await unpack(wasm);
  const session = await ort.InferenceSession.create(await unpack(model),{executionProviders:['wasm']});
  return encoder(session, ort.Tensor, vocab);
}

// Only the current authenticated library owns this worker. Reuse sentence
// vectors across the editor, command menu and outline while it is mounted.
const cache = new Map<string, Int8Array>();
const pending = new Map<number,Job>();
let running = false;
let ready: ReturnType<typeof load> | undefined;
async function run(job:Job) {
  const start = performance.now();
  const encode = await (ready ??= load(job));
  const texts = [...new Set([...job.queries,...job.documents])];
  const vectors = new Map<string,Int8Array>();
  const missing = texts.filter(text=>{
    const cached = cache.get(text);
    if (cached) vectors.set(text,cached);
    return !cached;
  }).sort((a,b)=>a.length-b.length);
  for (let i=0;i<missing.length;) {
    if (!pending.has(job.id)) return;
    const batch = missing.slice(i, i + (missing[i]!.length > 90 ? 4 : 9));
    const values = await encode(batch);
    batch.forEach((text,index)=>{
      const vector = values[index]!;
      vectors.set(text,vector);
      cache.set(text,vector);
      if(cache.size>8192) cache.delete(cache.keys().next().value!);
    });
    i += batch.length;
    // Yield between CPU batches so a new caret or closed panel can cancel work.
    if (i<missing.length) await new Promise(resolve=>setTimeout(resolve,0));
  }
  const scores = job.queries.map(q => Float32Array.from(job.documents, doc => cosine(vectors.get(q)!,vectors.get(doc)!)));
  postMessage({id:job.id, scores, elapsed:Math.round(performance.now()-start)} satisfies Result);
}
self.onmessage = async ({data}:MessageEvent<Job|{cancel:number}>) => {
  if ('cancel' in data) { pending.delete(data.cancel); return; }
  pending.set(data.id,data);
  if (running) return;
  running = true;
  while(pending.size) {
    const job = pending.values().next().value!;
    try { await run(job); }
    catch { postMessage({id:job.id,failed:true} satisfies Result); }
    pending.delete(job.id);
  }
  running = false;
};
