import { useEffect, useMemo, useState } from 'react';
import { moduleUrl, dataUrl } from 'virtual:writing-model';
import type { EvidenceItem } from './model';
import type { Job, Result } from './vectorWorker';

type Callback = (result:Result)=>void;
export type Scores = ReadonlyMap<string,number>;

export class LocalVectors {
  private worker?: Worker;
  private next = 0;
  private callbacks = new Map<number,Callback>();
  private unavailable = false;
  private launch() {
    const worker = new Worker(new URL('./vectorWorker.ts', import.meta.url), {type:'module'});
    worker.onmessage = ({data}: MessageEvent<Result>) => {
      this.callbacks.get(data.id)?.(data);
      this.callbacks.delete(data.id);
    };
    worker.onerror = () => {
      this.unavailable = true;
      for(const [id,notify] of this.callbacks) notify({id,failed:true});
      this.close();
    };
    return worker;
  }
  request(queries:string[],documents:string[],callback:Callback) {
    const id=++this.next;
    try {
      if(this.unavailable) throw new Error();
      this.worker ??= this.launch();
      this.callbacks.set(id,callback);
      this.worker.postMessage({id,queries,documents,moduleUrl,dataUrl} satisfies Job);
    } catch {
      this.callbacks.delete(id);
      callback({id,failed:true});
    }
    return () => {
      if(this.callbacks.delete(id)) this.worker?.postMessage({cancel:id});
    };
  }
  close() {
    this.worker?.terminate();
    this.worker=undefined;
    this.callbacks.clear();
  }
}

export function useVectorEngine(scope:string) {
  const vectors = useMemo(()=>scope && typeof Worker !== 'undefined' ? new LocalVectors() : undefined,[scope]);
  useEffect(()=>()=>vectors?.close(),[vectors]);
  return vectors;
}

export type SemanticMatch = {
  state: 'idle' | 'pending' | 'ready' | 'fallback';
  scores?: Scores;
  rows?: Scores[];
  elapsed?: number;
};

type Library = { vectors?: LocalVectors; items:EvidenceItem[] };
type Snapshot = { engine: LocalVectors; key:string; questions:string; documents?: Map<string,string>; result:SemanticMatch };
export function useVectorQuery({vectors,items}:Library, input:string|string[]):SemanticMatch {
  const [snapshot, set] = useState<Snapshot>();
  const queries = (typeof input === 'string' ? [input] : input).map(text=>{
    const q=text.trim();
    return q.length>148 ? q.slice(0,40)+'。'+q.slice(-105) : q;
  });
  // The library assembles fresh objects on each render. Tie the result to the
  // exact readable text and identifiers, not array identity or a previous draft.
  const questionKey = JSON.stringify(queries);
  const key = vectors && queries.some(Boolean) && items.length
    ? JSON.stringify([queries,items.map(i=>[i.id,i.text.trim().slice(0,180)])]) : '';
  useEffect(()=>{
    if(!vectors || !key) return;
    let cancel: (()=>void)|undefined;
    const timer = setTimeout(()=>{
      const [questions,docs] = JSON.parse(key) as [string[],[string,string][]];
      cancel = vectors.request(questions,docs.map(d=>d[1]),response=>{
        if('failed' in response) {
          set({engine:vectors,key,questions:questionKey,result:{state:'fallback'}});
          return;
        }
        const rows = response.scores.map(scores=>new Map(docs.map(([id],i)=>[id,scores[i]!])));
        set({engine:vectors,key,questions:questionKey,documents:new Map(docs),result:{state:'ready',scores:rows[0],rows,elapsed:response.elapsed}});
      });
    },140);
    return ()=>{clearTimeout(timer);cancel?.();};
  },[key,questionKey,vectors]);
  if(!vectors) return {state:'fallback'};
  if(!key) return {state:'idle'};
  if(snapshot?.engine!==vectors || snapshot.questions!==questionKey) return {state:'pending'};
  if(snapshot.key===key) return snapshot.result;
  // A new search result page should not reorder the already indexed portion.
  // Reuse only visible rows whose source text is still the same.
  const existing = items.filter(i=>snapshot.documents?.get(i.id)===i.text.trim().slice(0,180));
  const rows = snapshot.result.rows?.map(scores=>new Map(existing.map(i=>[i.id,scores.get(i.id)!])));
  return {state:'pending',rows,scores:rows?.[0]};
}
