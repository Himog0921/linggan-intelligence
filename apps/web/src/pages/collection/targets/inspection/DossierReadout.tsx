import { useState,type ReactNode } from 'react';
import { ActionButton } from '../../../../shared/ActionButton';
import { API_ROOT } from '../../../corpus/evidence/evidencePaths';
import { parseDossierPayload } from '../../../corpus/evidence/dossierDecode';
import { DossierReading } from '../../../corpus/evidence/DossierReading';
import { EvidenceLink,ReadFeedback } from './ResearchParts';
import { useTargetResearch } from './researchContext';
import { useInspectionRead } from './useInspectionRead';
import styles from './TargetResearch.module.css';
/** `extra` sits on the same line as the toggle (e.g. an original link or a picker). */
export function DossierReadout({work,cutoff,extra}:{work:string;cutoff?:string;extra?:ReactNode}) {
  const context=useTargetResearch();const [open,setOpen]=useState(false);
  const selectedCutoff=cutoff??context.scope.cutoff;
  const params=new URLSearchParams();if(context.scope.domain!=='all')params.set('domain',context.scope.domain);if(selectedCutoff)params.set('asOf',selectedCutoff);
  const read=useInspectionRead(open?`${API_ROOT}/${encodeURIComponent(work)}/research-dossier?${params}`:null,value=>{const payload=parseDossierPayload(value);if(payload.dossier.workRef!==work||(selectedCutoff&&Date.parse(payload.dossier.asOf)!==Date.parse(selectedCutoff)))throw new Error('正文与所选作品不符');return payload;},true);
  return <div><div className={styles.dossierBar}><ActionButton variant="quiet" aria-expanded={open} onClick={()=>setOpen(value=>!value)}>{open?'收起正文':'展开正文'}</ActionButton>{extra}</div>
    {open&&<><ReadFeedback read={read}/>{read.data&&<>
      <h4>{read.data.dossier.note.displayTitle ?? '无标题'}</h4>
      {read.data.dossier.note.displayTitleBasis === 'cover' ? <p className={styles.meta}>标题取自封面</p> : null}
      <DossierReading dossier={read.data.dossier} titleRendered />
      <p><EvidenceLink work={work}>在证据库查看原图</EvidenceLink></p>
    </>}</>}
  </div>;
}
