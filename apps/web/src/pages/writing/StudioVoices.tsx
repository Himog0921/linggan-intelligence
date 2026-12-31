import { useVectorQuery } from './evidence/useVectorQuery';
import { useMemo, useRef, useState } from 'react';
import { rankEvidence, useEvidence } from './evidence';
import type { Paragraph, Plan } from './api';
import { MemoAction } from './editions';
import { Preview } from './editions/Preview';
import { readDeck, storeDeck } from './editions/graphics';
import { StudioIcon } from './StudioIcon';
import { WritingDialog } from './WritingDialogs';
import s from './StudioReview.module.css';

const roles = [
  ['反例','反例参考','对照这段经历，原句的结论是否说得太满？先核实两边的具体做法。'],
  ['边界','适用边界','这一步需要什么前提？做不到的时候还能怎么选？'],
  ['现场','共鸣细节','这段里的具体动作，适合拿来试试封面或开头。'],
  ['追问','追问参考','全文是否已经回答了这个问题？可以补在正文，也可以留到评论区。'],
] as const;
type Mode = typeof roles[number][0];
type Task = '补条件' | '补正文' | '结尾互动' | '试放封面' | '试放前三行';
type Props = {
  plan: Plan;
  count: number;
  locate: (anchor:string)=>void;
  write:(rows:Paragraph[])=>void;
  lab:()=>void;
  shared:(id:string)=>void;
  cover:()=>void;
};

export function StudioVoices({plan,count,locate,write,lab,shared,cover}:Props){
  const {library,paragraphs,onRequestLibrary,inspect,notes}=useEvidence();
  const [round,next]=useState(0);
  const [choice,choose]=useState<Partial<Record<Mode,number>>>({});
  const [done,mark]=useState<string[]>([]);
  const [editing,edit]=useState<{source:string;id:string;task:Task;sentence:string;before:string}>();
  const [text,change]=useState('');
  const [note,notify]=useState('');
  const cards=useRef(new Map<Mode,HTMLElement>());
  const body=paragraphs.filter(p=>p.text.trim());
  const semantic=useVectorQuery(library,paragraphs.map(p=>[plan.title,p.text].filter(Boolean).join('。')));
  const candidates=useMemo(()=>{
    const readers=library.items.filter(item=>item.kind==='reader');
    const occupied=new Set<string>();
    return roles.map(([mode,title,question])=>{
      const used=new Set<string>();
      const ranked=paragraphs.flatMap((p,i)=>{
        if(!p.text.trim())return [];
        return rankEvidence(readers,mode,p.text,'',semantic.rows?.[i]).slice(0,5).map((item,j)=>({p,i,item,j}));
      }).sort((a,b)=>a.j-b.j).filter(({item})=>{
        const key=item.text.trim();
        if(used.has(key) || occupied.has(key))return false;
        used.add(key);return true;
      });
      const row=ranked[((choice[mode]??0)+round)%ranked.length];
      if(row) occupied.add(row.item.text.trim());
      return {mode,title,question,row,many:ranked.length>1};
    });
  },[paragraphs,library.items,choice,round,semantic.rows]);
  const related=editing && (() => {
    const i=paragraphs.findIndex(p=>p.id===editing.id);
    const item=library.items.find(row=>row.id===editing.source);
    return item && i>=0 ? {item,p:paragraphs[i]!,i} : undefined;
  })();
  const deck=readDeck(plan);
  const draft=plan.document.paragraphs;
  const initialQuestion=/周一|漏项/.test(plan.title+body.map(p=>p.text).join('')) && /作业/.test(plan.title)
    ? '你家周一早上更常遇到哪种情况，没开始写，还是写过了才发现漏项？':'你家遇到过类似的情况吗？当时最难的是哪一步？';
  function cycle(){onRequestLibrary?.();next(round+1);notify('');}
  function start(p:Paragraph,source:string,task:Task){
    const parts=p.text.split(/(?<=[。！？])/u).filter(Boolean);
    const sentence=parts.find(v=>/周[日一]|[一二三四五六七八九十0-9]+[点分时遍]|后|昨天|突然|[“”]/u.test(v))??parts[0]??'';
    const headline=sentence.split(/[，。？！]/u).filter(t=>t.length>=4).sort((a,b)=>Math.abs(a.length-11)-Math.abs(b.length-11))[0]||sentence;
    change(task==='试放封面'?headline.slice(0,18):task==='试放前三行'?sentence:task==='结尾互动'?initialQuestion:p.text);
    edit({source,id:p.id,task,sentence,before:p.text});notify('');
  }
  function apply(){
    if(!editing || !related || !text.trim())return;
    const {id,task,sentence,before}=editing;
    const value=text.trim();
    if(related.p.id!==id || related.p.text!==before){edit(undefined);notify('原段有改动，请重新核对。');return;}
    if(task==='试放封面'){
      if(!storeDeck(plan,{...deck,heading:value})){edit(undefined);notify('封面未保存，请检查浏览器存储。');return;}
      cover();
    }else if(task==='结尾互动'){
      write([...draft,{id:crypto.randomUUID(),text:value,material_id:null}]);
    }else if(task==='试放前三行'){
      const rest=draft.map(p=>p.id===id?{...p,text:p.text.replace(sentence,'').trim()}:p).filter(p=>p.id!==id||p.text);
      write([{id:crypto.randomUUID(),text:value,material_id:null},...rest]);
    }else write(draft.map(p=>p.id===id?{...p,text:value}:p));
    edit(undefined);notify('已应用，返回审稿可重新核对。');
  }
  const trial=editing?.task.startsWith('试放');
  return <>
    <div className={s.bar}><small>{body.length} 段正文 · {count} 处标题与图文</small>
      <button onClick={cycle}><StudioIcon name="fresh"/>换一轮</button></div>
    <p className={s.note}>来自其他作品的素材参考，不影响审稿结论。</p>
    {note && <p role="status" className={s.delta13}>{note}</p>}
    <div className={s.quick}>{candidates.map(({mode,row})=>row && <button key={mode} data-tone={mode}
      onClick={()=>cards.current.get(mode)?.scrollIntoView({block:'start',behavior:'smooth'})}>{mode==='现场'?'共鸣':mode}</button>)}</div>
    {candidates.map(({mode,title,question,row,many})=>{
      if(!row)return <p className={s.none} key={mode}>{title}{'\u3000·\u3000'}{library.readerLoading || semantic.state==='pending'?'正在核对读者原话…':library.readerError || '暂无贴合原声'}</p>;
      const {p,i,item}=row;
      const k=JSON.stringify([mode,item.id,p.id,p.text]),checked=done.includes(k);
      const action=(task:Task)=><button disabled={!!p.material_id && task.startsWith('试放')} onClick={()=>start(p,item.id,task)}>{task}</button>;
      return <article key={mode} ref={el=>{if(el) cards.current.set(mode,el);else cards.current.delete(mode);}}
        data-tone={mode} className={s.entry} aria-label={title}>
        <div className={s.bar}><div><button className={s.tag} onClick={()=>locate(p.id)}>第 {i+1} 段</button><b>{title}</b></div>
          {checked?<button onClick={()=>mark(done.filter(x=>x!==k))}>已处理 · 恢复</button>:many && <button onClick={()=>choose({...choice,[mode]:(choice[mode]??0)+1})}>换一条 <StudioIcon name="fresh"/></button>}
        </div>
        {!checked && <><h4>{question}</h4>
          <div className={s.sub}>{p.text.slice(0,75)}</div>
          <div className={s.quote}><small>读者原话 · {title}</small><p>{item.text}</p>
            <button onClick={()=>inspect(p.id,item.id)}><StudioIcon name="link"/>{item.title}</button></div>
          {notes.some(n=>n.sourceId===item.id && n.paragraphId===p.id) && <p className={s.note}>这段已挂这条证据，核对前后表达即可。</p>}
          <div className={s.ops}>
            {mode==='现场'?<>{action('试放封面')}{action('试放前三行')}</>:mode==='追问'?<>{action('补正文')}{action('结尾互动')}<MemoAction plan={plan} label="置顶备忘"/></>:<>{action('补条件')}<button onClick={cycle}>重新检索</button></>}
            {item.referenceOnly ? <small>仅供对照</small> : <button onClick={()=>shared(item.id)}>留给另一版</button>}
            <button onClick={()=>mark([...done,k])}>已处理</button>
          </div></>}
      </article>;
    })}
    <div className={s.bar}><MemoAction plan={plan} label="置顶评论备忘"/><button onClick={lab}>查看真实回测</button></div>
    {editing && related && <WritingDialog variant={trial?'trial':'revise'} onClose={()=>edit(undefined)} title={editing.task==='补正文'||editing.task==='补条件'?'在原段修改':editing.task}>
      <div className={s.form} data-trial={trial}>
        <div>
        {trial?<small>取自你的第 {related.i+1} 段 · 可编辑</small>:<><div className={s.quote}><small>读者原话</small><p>{related.item.text}</p><small>{related.item.title}</small></div><small>{editing.task==='结尾互动'?'编辑拟问 · 确认后追加到文末':'只更新此段 · 用自己的话补充'}</small></>}
        <textarea aria-label={editing.task} rows={trial?4:5} value={text} maxLength={20000} onChange={e=>change(e.target.value)}/>
        {trial && <small>{editing.task==='试放封面'?'应用后只更新封面大字，保留笔记标题。':'原句会移到开头，修改前可取消。'}</small>}
        <div className={s.bar}><button onClick={()=>edit(undefined)}>取消</button>
          <button className={s.green} onClick={apply} disabled={!text.trim()||draft.length>=256 && (editing.task==='结尾互动'||editing.task==='试放前三行')}>{trial?'确认采用':'应用修改'}</button></div>
        </div>
        {editing.task==='试放封面' && <div className={s.trial}><Preview art={{title:text,body:deck.subtitle,theme:deck.theme,index:0,total:deck.pages.length+1}}/></div>}
        {editing.task==='试放前三行' && <p>{text}<br/>{body.map(p=>p.text).join(' ').replace(editing.sentence,'').slice(0,120)}</p>}
      </div>
    </WritingDialog>}
  </>;
}
