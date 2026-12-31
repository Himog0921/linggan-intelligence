import { useQuery } from '@tanstack/react-query';
import { formatCountBoundary } from '../../shared/formatting';
import { resolveMaterials } from '../workbench/workbenchApi';
import type { WorkDocument } from '../workbench/workbenchModel';
import s from './HistoryEditor.module.css';

export function HistoryContext({doc, domain, memberRef, workId}:{
  doc:WorkDocument; domain:string; memberRef:string; workId:string;
}) {
  const {angle,materials}=doc;
  const sources=useQuery({
    queryKey:['writing',memberRef,domain,'history-sources',workId,materials],
    enabled:materials.length>0, gcTime:0,
    queryFn:({signal})=>resolveMaterials({domainRef:domain,selections:materials},signal),
  });
  if(!angle && !materials.length) return null;
  return <div className={s.context}>
    {angle && <p><strong>选题意图</strong> {angle}</p>}
    {!!materials.length && <details>
      <summary>关联素材 · {formatCountBoundary(materials.length).exact}</summary>
      {sources.isPending ? '正在核对出处…' : sources.isError ?
        <button onClick={()=>void sources.refetch()}>重新核对出处</button> :
        materials.map(item=>{
          const source=sources.data.documents.find(row=>row.documentId===item.documentId);
          return <p key={item.documentId}>{source?.qualification==='readable' ?
            [source.title,source.authorLabel].filter(Boolean).join(' · ')||'未命名素材' : '来源待核对'}</p>;
        })}
    </details>}
  </div>;
}
