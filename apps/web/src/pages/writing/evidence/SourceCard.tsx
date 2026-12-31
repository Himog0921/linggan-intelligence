import type { ReactNode } from 'react';
import { StudioIcon } from '../StudioIcon';
import { useEvidence } from './context';
import type { EvidenceItem } from './model';
import s from './Evidence.module.css';

export function Quote({text}: {text:string}) {
  return <>{text.split(/(周一|周日|[一二三四五六七八九十\d]+(?:年级|分钟|点钟|小时|遍)|\d+:\d+|反而|但是|没用|没办法|做不到|后来|怎么|为什么|没时间|不愿意|没效果|却|记不住)/gu)
    .map((part,i)=>i%2 ? <mark key={i}>{part}</mark> : part)}</>;
}

export function SourceCard({item,paragraphId,children,number}:{
  item:EvidenceItem; paragraphId?:string|null; children?:ReactNode; number?:string;
}) {
  const {inspect,paragraphs,docked} = useEvidence();
  return <section className={s.quote}>
    <div className={s.head}><span>{number} {item.label}</span>{children}</div>
    <blockquote>{number && !docked ? item.text : <Quote text={item.text}/>}</blockquote>
    <button type="button" className={s.from} title={item.title}
      onClick={()=>inspect(paragraphId || paragraphs[0]?.id || '',item.id)}>
      <StudioIcon name="link" size={13}/>{item.title.length > 35 ? item.title.slice(0,35)+'…' : item.title}
    </button>
  </section>;
}
