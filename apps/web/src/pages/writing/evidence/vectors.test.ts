import { act, renderHook } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { cosine, tokenize } from './bge';
import { type EvidenceItem, rankEvidence } from './model';
import { useVectorEngine, useVectorQuery } from './useVectorQuery';
import type { Job, Result } from './vectorWorker';

const a: EvidenceItem = {id:'a',kind:'reader',label:'原话',text:'我儿子直到天黑也没动笔。',title:'居家学习'};
const b: EvidenceItem = {id:'b',kind:'personal',label:'手记',text:'夜里下班后才能陪伴。',title:'双职工'};
const query='功课总是拖到很晚';
afterEach(()=>{ vi.useRealTimers(); vi.unstubAllGlobals(); });

it('保留 V13 的汉字、英文子词、未知词和 150 token 截断',()=>{
  const dict = new Map([['小',5],['a',6],['##b',7],['。',8]]);
  expect(tokenize('小 ab。zz',dict)).toEqual([101,5,6,7,8,100,102]);
  const long=tokenize('小'.repeat(160),dict);
  expect(long).toHaveLength(150);
  expect(long.at(-1)).toBe(102);
  expect(cosine(Int8Array.of(-3,4),Int8Array.of(-6,8))).toBe(1);
});

it('无共同词也能召回，但低相似度、错误用途和未授权条目不能靠向量混入',()=>{
  const scores = new Map([['a',.75],['b',.82],['revoked',1]]);
  expect(rankEvidence([a,b],'相似',query)).toEqual([]);
  expect(rankEvidence([a,b],'相似',query,'',scores)).toEqual([b,a]);
  expect(rankEvidence([a,b],'现场',query,'',scores)).toEqual([a]);
  expect(rankEvidence([a,b],'反例',query,'',scores)).toEqual([]);
  expect(rankEvidence([a,b],'积累','',query,scores)).toEqual([b]);
  expect(rankEvidence([a],'相似',query,'',new Map([['a',.2]]))).toEqual([]);
  expect(rankEvidence([a,b],'相似','','天黑',scores)[0]).toBe(a);
});

it('首次匹配异步完成，翻页保留同文分数，改文和切账号立即隔离',()=>{
  vi.useFakeTimers();
  const requests:Job[]=[];
  const terminate=vi.fn();
  let dispatch: (data:Result)=>void;
  class WorkerStub {
    onmessage?: (event:{data:Result})=>void;
    postMessage(data:Job|{cancel:number}) {
      if('cancel' in data) return;
      requests.push(data);
      dispatch=message=>this.onmessage?.({data:message});
    }
    terminate=terminate;
  }
  vi.stubGlobal('Worker', WorkerStub);
  const {result,rerender,unmount}=renderHook(({scope,items,input})=>{
    const vectors=useVectorEngine(scope);
    return useVectorQuery({vectors,items},input);
  },{initialProps:{scope:'A',items:[a],input:query}});
  expect(result.current.state).toBe('pending');
  rerender({scope:'A',items:[a],input:query+'呀'});
  act(()=>vi.advanceTimersByTime(145));
  expect(requests.map(job=>job.queries)).toEqual([[query+'呀']]);
  act(()=>dispatch({id:requests[0]!.id,elapsed:137,scores:[Float32Array.of(.75)]}));
  expect(result.current.state).toBe('ready');
  rerender({scope:'A',items:[a,b],input:query+'呀'});
  expect(result.current.state).toBe('pending');
  expect(result.current.scores?.get(a.id)).toBe(.75);
  expect(result.current.scores?.has(b.id)).toBe(false);
  rerender({scope:'A',items:[{...a,text:'更新后的原话'},b],input:query+'呀'});
  expect(result.current.scores?.has(a.id)).toBe(false);
  rerender({scope:'B',items:[a],input:query+'呀'});
  expect(terminate).toHaveBeenCalledOnce();
  expect(result.current.scores).toBeUndefined();
  act(()=>vi.advanceTimersByTime(145));
  act(()=>dispatch({id:requests.at(-1)!.id,failed:true}));
  expect(result.current.state).toBe('fallback');
  unmount();
  expect(terminate).toHaveBeenCalledTimes(2);
});
