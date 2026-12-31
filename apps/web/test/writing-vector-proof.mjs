// Offline, worktree-only: node test/writing-vector-proof.mjs <unzipped V7 排序复验包> [dist]
// Only aggregated measurements leave memory. No credentials, server or external inference.
import assert from 'node:assert/strict';
import {readFileSync, readdirSync} from 'node:fs';
import path from 'node:path';
import {pathToFileURL} from 'node:url';
import {rankEvidence} from '../src/pages/writing/evidence/model.ts';
import {cosine} from '../src/pages/writing/evidence/bge.ts';

const [fixture,build='dist']=process.argv.slice(2);
assert(fixture,'请传入解压后的 V7 排序复验包路径');
const bytes=file=>readFileSync(path.resolve(fixture,file));
const json=file=>JSON.parse(bytes(file).toString());
const source=json('B.json');
const drafts=json('H.json');
const split='2026-09-15';
const docs=source.map(([id,text,work,title,date],index)=>({id,text,work,title,date,index,kind:'reader',label:'原话'}))
  .filter(row=>row.date && row.date<split);
const cases=drafts.map(([id,title,body,date,work],index)=>({id,text:title+'。'+body,date,work,index})).filter(row=>row.date>=split);
assert(docs.length && cases.length);
assert(cases.every(c=>docs.every(d=>d.work!==c.work && d.date<c.date)));
const raw=new Int8Array(bytes('raw.bin'));
const queries=new Int8Array(bytes('query.bin'));
assert.equal(raw.length,source.length*512);
assert.equal(queries.length,drafts.length*512);

// Execute the actual deployed worker entry in Node, mapping its one static asset
// request to the local build. No substitute encoder, server or test embeddings.
const asset=prefix=>{
  const names=readdirSync(build).filter(name=>name.startsWith(prefix));
  assert.equal(names.length,1,'需要干净构建中的 '+prefix);
  return pathToFileURL(path.resolve(build,names[0])).href;
};
const dataUrl=asset('bge-small-zh-'),moduleUrl=asset('ort-wasm-');
globalThis.self=globalThis;
globalThis.location={origin:'https://localhost',href:'https://localhost/ui-assets/worker.js'};
globalThis.fetch=async url=>{
  assert.equal(url,dataUrl);
  return new Response(readFileSync(new URL(url)),{headers:{'Content-Type':'application/json'}});
};
await import(asset('vectorWorker-'));
const run=async(id,documents,queries)=>{
  let result;
  globalThis.postMessage=message=>{result=message;};
  await self.onmessage({data:{id,dataUrl,moduleUrl,documents,queries}});
  assert.equal(result.id,id);
  assert(!result.failed);
  assert(result.scores.every(scores=>scores.length===documents.length && scores.every(Number.isFinite)));
  return result;
};
const texts=docs.map(d=>d.text.trim().slice(0,180));
const questions=cases.map(c=>c.text.trim().slice(0,180));
const cold=await run(1,texts,questions);
const warm=await run(2,texts,questions);
assert.deepEqual(cold.scores,warm.scores);
const extra=source.filter(r=>r[4]>=split).slice(0,10);
const page=await run(3,[...texts,...extra.map(row=>row[1])],[questions[0]]);
assert.deepEqual(page.scores[0].slice(0,texts.length),cold.scores[0]);
const edits=await run(4,texts,[questions[0]+'。下一步呢？']);
assert.notDeepEqual(edits.scores[0],cold.scores[0]);

const vector=(matrix,i)=>matrix.subarray(i*512,(i+1)*512);
const top=a=>Array.from(a.keys()).sort((i,j)=>a[j]-a[i]).slice(0,3);
let diff=0,top1=0,top3=0,firstChanged=0,added=0,more=0;
for (const [i,c] of cases.entries()) {
  const ref=docs.map(d=>cosine(vector(queries,c.index),vector(raw,d.index)));
  const scores=cold.scores[i];
  const measured=top(scores),frozen=top(ref);
  diff+=ref.reduce((sum,r,j)=>sum+Math.abs(scores[j]-r),0);
  top1+=Number(measured[0]===frozen[0]);
  top3+=measured.filter(k=>frozen.includes(k)).length;
  const map=new Map(docs.map((d,j)=>[d.id,scores[j]]));
  const literal=new Set(rankEvidence(docs,'相似',c.text));
  const hybrid=rankEvidence(docs,'相似',c.text,'',map);
  firstChanged+=Number(hybrid[0]!==literal.values().next().value);
  added+=hybrid.slice(0,3).filter(d=>!literal.has(d)).length;
  more+=hybrid.filter(d=>!literal.has(d)).length;
}
const pairs=docs.length*cases.length;
console.log(JSON.stringify({
  split, drafts:cases.length, comments:docs.length,pairs,
  unchangedOnRepeat:true,previousPageRetained:true,addedComments:extra.length,
  timingsMs:{cold:cold.elapsed,warm:warm.elapsed,append:page.elapsed,edit:edits.elapsed},
  frozenVectorComparison:{averageAbsoluteCosineDifference:diff/pairs,sameFirst:top1,sharedTopThree:top3},
  changesVsLexical:{changedFirst:firstChanged,newInTopThree:added,newAcrossAllRanked:more},
  note:'测量向量执行、缓存和冻结结果一致性，不代表人工可用率。新增页单独验证缓存，不参与截断评测。'
},null,2));
