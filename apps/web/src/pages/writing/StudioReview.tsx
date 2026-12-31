import { useVectorQuery } from './evidence/useVectorQuery';
import { StudioVoices } from './StudioVoices';
import { useState } from 'react';
import { inspectDraft, type DraftLine, type ReviewFinding } from '../workbench/review/inspectDraft';
import { readableParagraphs } from './presentation';
import type { Plan, Paragraph } from './api';
import { artwork, readDeck, storeDeck } from './editions/graphics';
import { MemoAction } from './editions';
import { useEvidence, rankEvidence } from './evidence';
import { WritingDialog } from './WritingDialogs';
import { StudioIcon } from './StudioIcon';
import s from './StudioReview.module.css';

interface Props {
  draft: Plan;
  onLocate: (id: string, text?: string) => void;
  onChange: (id: string, value: string) => void;
  onLab: () => void;
  write: (rows:Paragraph[])=>void;
  shared:(id:string)=>void;
  cover:()=>void;
  onClose: () => void;
}

function content(draft: Plan) {
  const readable = new Set(readableParagraphs(draft));
  const hidden: string[] = [];
  const lines: (DraftLine & {label:string; heading?:string})[] = [{id:'title',kind:'title',label:'标题',text:draft.title}];
  draft.document.paragraphs.forEach((p,i)=>{
    const visible = readable.has(p) && (!p.material_id || draft.document.materials.some(m=>m.id===p.material_id));
    if (!visible) hidden.push(p.id);
    lines.push({id:p.id,kind:'body',label:'第 '+(i+1)+' 段',text:visible?p.text:''});
  });
  const deck = readDeck(draft);
  if (deck.heading) lines.push({id:'cover',kind:'cover',label:'封面大字',text:deck.heading});
  if (deck.subtitle) lines.push({id:'subtitle',kind:'cover',label:'封面副标题',text:deck.subtitle});
  artwork(draft,deck).forEach((page,i)=>{
    if(i && page) lines.push({id:'page-'+i,kind:'page',label:'内页 '+i,heading:page.title,text:page.title+'\n'+page.body});
  });
  return {hidden,lines};
}

export function StudioReview(props: Props) {
  const {hidden,lines}=content(props.draft);
  return <Report key={JSON.stringify([props.draft.plan_ref,hidden])} {...props} hidden={hidden} lines={lines} />;
}

function Voices({ line, mode, onLocate }: {line: DraftLine; mode: '反例' | '边界' | '现场' | '追问'; onLocate: Props['onLocate']}) {
  const {library,paragraphs,inspect,attach,notes}=useEvidence();
  const [index,setIndex]=useState(0);
  const semantic=useVectorQuery(library,line.text);
  const rows=rankEvidence(library.items.filter(item=>item.kind==='reader'),mode,line.text,'',semantic.scores).slice(0,5);
  const item=rows[index%rows.length];
  if (!item) return <p className={s.note}>{library.readerLoading || semantic.state==='pending'?'正在核对读者原话…':library.readerError||'暂无贴合原声'}</p>;
  const id=paragraphs.find(p=>p.id===line.id)?.id ?? paragraphs[0]?.id;
  return <div className={s.voices}>
    <button onClick={()=>onLocate(line.id)}>{line.text.slice(0,75)}</button>
    <p>{item.text}</p>
    <div className={s.actions12}>
      <button disabled={!id} onClick={()=>id && inspect(id,item.id)}>查看出处</button>
      <button disabled={!id} onClick={()=>id && attach(id,item)}>{notes.some(n=>n.paragraphId===id && n.sourceId===item.id)?'已挂段旁':'挂到段旁'}</button>
      {rows.length>1 && <button onClick={()=>setIndex(index+1)}>换一条</button>}
    </div>
  </div>;
}

function Report({draft,lines,hidden,onLocate,onChange,onLab,onClose,write,shared,cover}: Props & ReturnType<typeof content>) {
  const {onRequestLibrary}=useEvidence();
  const [voices,setVoices]=useState(false);
  const [saved,setSaved]=useState(lines);
  const [previous,setPrevious]=useState<ReviewFinding[]>();
  const [skips,setSkips]=useState<string[]>([]);
  const [source,setSource]=useState('');
  const [edit,setEdit]=useState<ReviewFinding>();
  const [error,setError]=useState('');
  const [text,setText]=useState('');
  const [heading,setHeading]=useState('');
  const stale=JSON.stringify(lines)!==JSON.stringify(saved);
  const hasBody=saved.some(l=>(l.kind==='body'||l.kind==='page') && l.text.trim());
  const findings=hasBody ? inspectDraft(saved,'explicit') : [];
  const body=saved.filter(l=>l.kind==='body' && l.text.trim());
  const label=(item:ReviewFinding)=>saved.find(l=>l.id===item.anchor)!;
  const pending=findings.filter(f=>!skips.includes(JSON.stringify(f)));
  function refresh(next=lines){
    setPrevious(findings);
    setSaved(next);
    setSource('');
    setSkips(skips.filter(key=>inspectDraft(next,'explicit').some(f=>JSON.stringify(f)===key)));
  }
  function revise(item:ReviewFinding){
    const line=label(item);
    setHeading(line.heading??'');
    setText(line.kind==='page'?line.text.slice(line.text.indexOf('\n')+1):line.text);
    setEdit(item);
    setError('');
  }
  function apply(item:ReviewFinding){
    const line=label(item);
    const value=text.trim();
    if (line.kind==='cover'||line.kind==='page'){
      const deck=readDeck(draft);
      if(line.kind==='page'){
        const i=Number(line.id.slice(5))-1;
        deck.pages[i]={...deck.pages[i],title:heading.trim(),body:value};
      } else if(line.id==='cover') deck.heading=value;
      else deck.subtitle=value;
      if(!storeDeck(draft,deck)){setError('图文未保存，请检查浏览器存储。');return;}
      cover();
      refresh(content(draft).lines);
    }else{
      onChange(item.anchor,value);
      refresh(lines.map(row=>row.id===item.anchor?{...row,text:value}:row));
    }
    setEdit(undefined);
  }
  function listen(){onRequestLibrary?.();setVoices(!voices);}
  const resolved=previous?.filter(f=>!findings.some(n=>n.code===f.code && n.anchor===f.anchor)).length;
  const added=findings.filter(f=>!previous?.some(n=>n.code===f.code && n.anchor===f.anchor)).length;
  return <section className={s.panel} aria-label="发布前审稿">
    <header className={s.head}><strong>{voices?'原声参考':'发布前审稿'}</strong><div>
      <button onClick={listen}>{!voices && <StudioIcon name="talk"/>}{voices?'返回审稿':'原声参考'}</button>
      <button aria-label="收起审稿" onClick={onClose}><StudioIcon name="x"/></button>
    </div></header>
    <div className={s.list}>
      {voices ? <StudioVoices plan={draft} locate={onLocate} write={write} shared={shared} cover={cover} lab={onLab}
        count={lines.filter(l=>l.kind!=='body' && l.text.trim()).length}/> : <>
      <div className={s.bar}><b>{hasBody?'待核对 '+pending.length:'还没有可检查的正文'}</b>
        <small>{body.length} 段正文 · {saved.filter(l=>l.kind!=='body' && l.text.trim()).length} 处标题与图文</small>
        <button onClick={()=>refresh()}><StudioIcon name="fresh"/>重新检查</button></div>
      {stale?<p role="status" className={s.warn}>稿件已变，请重新检查</p>:previous && <div className={s.delta13}>已解决 {resolved} · 新增 {added} · 仍需核对 {findings.length-added}</div>}
      <div data-proof-list="" className={s.proofList13} inert={stale} data-stale={stale}>
        {findings.map(item=>{
          const k=JSON.stringify(item),done=skips.includes(k),line=label(item);
          const locate=()=>line.kind==='page'||line.kind==='cover'?revise(item):onLocate(item.anchor,item.quote);
          return <article key={k} aria-label={item.kind} data-kind={item.kind} className={s.proof13+' '+(done?s.seen13:'')}>
            <div className={s.bar}><div><span className={s.family13}>{item.kind}</span>
              <button className={s.at13} onClick={locate}>{line.label}<StudioIcon name="arrow"/></button></div>
              <button onClick={()=>setSkips(done?skips.filter(x=>x!==k):[...skips,k])}>{done?'已略过 · 恢复':'略过'}</button></div>
            {!done && <><h4>{item.question}</h4><button className={s.quoted13} onClick={locate}>{item.quote}</button>
              <p>{item.hint}</p><div className={s.actions12}>
                <button className={s.green} onClick={()=>revise(item)}>就地修改</button>
                <button onClick={()=>{onRequestLibrary?.();setSource(source===k?'':k);}}><StudioIcon name="talk"/>查原声</button>
                <button aria-label="定位修改" onClick={locate}>定位原句</button></div>
              {source===k && <Voices line={line} mode={item.kind==='执行条件'?'边界':item.kind==='承诺兑现'?'反例':'追问'} onLocate={onLocate}/>}</>}
          </article>;
        })}
        {!findings.length && <div className={s.empty13}>{hasBody?<><strong>暂未发现明确缺口</strong><p>再读一次，读者知道第一步怎么做、需要什么条件、上哪里找材料吗？</p></>:'写下正文或内页文字，再来检查承诺、条件和信息缺口。'}</div>}
      </div>
      <p className={s.note}>仅核对可编辑文字。请另查配图中的信息，建议不影响交付。{hidden.length>0 && '已跳过来源不可用的段落。'}</p>
      <div className={s.bar}><button onClick={listen}><StudioIcon name="talk"/>共鸣与追问</button><MemoAction plan={draft} label="置顶备忘"/><button onClick={onLab}>看盲测 ›</button></div></>}
    </div>
    {edit && <WritingDialog variant="revise" title={label(edit).label+' · '+edit.kind} onClose={()=>setEdit(undefined)}>
      <div className={s.form}><h3>{edit.question}</h3><p>{edit.hint}</p>
      {label(edit).kind==='page' && <label>页标题<input value={heading} onChange={e=>setHeading(e.target.value)}/></label>}
      <textarea aria-label="修改原句" rows={label(edit).kind==='body'?5:label(edit).kind==='page'?4:2} value={text} maxLength={edit.anchor==='title'?200:4000} onChange={e=>setText(e.target.value)}/>
      {error && <p role="alert">{error}</p>}<div className={s.bar}><small>仅修改这里，确认后重新检查全文</small><div><button onClick={()=>setEdit(undefined)}>取消</button>
      <button className={s.green} disabled={stale || !text.trim()} onClick={()=>apply(edit)}>应用并复查</button></div></div></div>
    </WritingDialog>}
  </section>;
}
