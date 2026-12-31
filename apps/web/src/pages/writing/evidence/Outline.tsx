import { useVectorQuery, type Scores } from './useVectorQuery';
import { useState } from 'react';
import { useLocation, useNavigate } from 'react-router';
import { StudioIcon } from '../StudioIcon';
import { createEdition, remember, type EditorProps } from '../editions/editions';
import { readableParagraphs, writingError } from '../presentation';
import { writingUrl, type Paragraph } from '../api';
import { recordUse } from '../library/lastUse';
import { WritingDialog } from '../WritingDialogs';
import { useEvidence } from './context';
import { appendNotes, intent, rankEvidence, type Binding, type EvidenceItem } from './model';
import { noteKey } from './notes';
import { SourceCard } from './SourceCard';
import s from './Evidence.module.css';

type Row = {
  paragraphId: string;
  text: string;
  pool: string[];
  count: number;
  skip: boolean;
  fixed: boolean;
};

export type OutlineRequest = { original: Paragraph[]; paragraphs: Paragraph[]; fork: boolean };
const split = (text: string) => text.replace(/[，,；;]\s*(?=(?:举|写两个|给出|中间|然后|再|最后|结尾|开头|补一个|反问))/gu,'\n');
const example = '开头写周一赶作业，举两个不同家庭的真实例子，中间反问为什么漏项，结尾留个互动';

export function OutlineInput({previous,onRun,onClose}: {
  previous?: OutlineRequest; onRun:(plan:OutlineRequest)=>void; onClose:()=>void;
}) {
  const {paragraphs,docked} = useEvidence();
  const [text, change] = useState(() => {
    const lines = (previous?.paragraphs || paragraphs).map(p=>p.text).filter(Boolean);
    return lines.length === 1 ? split(lines[0]!) : lines.join('\n');
  });
  function submit() {
    const lines = split(text).split('\n').map(line=>line.trim()).filter(Boolean);
    const original = paragraphs.filter(p=>p.text.trim());
    const fork = original.length !== lines.length || lines.some((line,i) => original[i]?.text !== line);
    onRun({original:paragraphs, fork, paragraphs:fork ? lines.map(line => ({id:crypto.randomUUID(),text:line})) : original});
  }
  return <WritingDialog title="给粗纲配证据" variant={docked ? 'v13' : undefined} onClose={onClose}>
    <div className={s.content}>
      <p>一行一个意图。先拆好，再把来自读者的细节挂到段旁。</p>
      <textarea className={s.outline} rows={8} aria-label="粗纲" value={text} onChange={e => change(e.target.value)}
        placeholder="开头写周一赶作业，举两个家庭的例子，中间反问为什么漏项，结尾留互动" />
      <div className={s.head}>
        <button type="button" onClick={() => change(example)}>试试口语粗纲</button>
        <small>预览不会改动原稿</small>
      </div>
      <div className={s.actions}>
        <button type="button" className={s.primary} disabled={!text.trim()} onClick={submit}>匹配原话 <StudioIcon name="arrow" size={14}/></button>
      </div>
    </div>
  </WritingDialog>;
}

function match(items: EvidenceItem[], paragraphs: Paragraph[], topics: string[], scores?: Scores[]) {
  const used = new Set<string>();
  return paragraphs.map(({id:paragraphId,text},i) => {
    const count = /两[户位种个条家]|2个/.test(text) ? 2 : 1;
    const pool = rankEvidence(items, intent(text), topics[i]!, '', scores?.[i]).filter(item => {
      if (/为什么|原因|导致|证明/.test(text)) return /因为|由于|原来是|原因是/.test(item.text);
      return true;
    }).map(item => item.id);
    const fresh = pool.filter(id => !used.has(id));
    const ordered = [...fresh, ...pool.filter(id => used.has(id))];
    if (fresh.length) ordered.slice(0,count).forEach(id => used.add(id));
    return { paragraphId, text, count, pool:ordered, skip:!!pool.length && !fresh.length, fixed:false };
  });
}

type ForkProps = Pick<EditorProps,'save'|'recheck'> & {
  owner:string; request:OutlineRequest; bindings: Binding[];
};

function Fork({save,recheck,owner,request,bindings}: ForkProps) {
  const navigate = useNavigate();
  const {state} = useLocation();
  const [busy, wait] = useState(false);
  const [message, notice] = useState('');
  const [created, setCreated] = useState('');
  async function start() {
    wait(true);
    notice('');
    try {
      if (!await save()) { notice('请先保存当前写案。'); return; }
      const plan = await recheck();
      if (!plan) { notice('无法核对最新来源，请重试。'); return; }
      if (changed(request.original,readableParagraphs(plan))) { notice('原稿已变，请重新匹配。'); return; }
      const next = await createEdition({...plan,document:{...plan.document,paragraphs:request.paragraphs}},'copy',crypto.randomUUID());
      const href = writingUrl(next.domain_ref,next.plan_ref);
      try {
        localStorage.setItem(noteKey(owner,next.plan_ref),JSON.stringify(appendNotes([],bindings)));
        remember(plan,{id:next.plan_ref,kind:'copy'});
        recordUse(owner,next,bindings.map(row=>row.sourceId));
      } catch {
        notice('新稿已建立，本机未能完整保存版本分组和旁注。');
        setCreated(href);
        return;
      }
      void navigate(href,{state});
    } catch (error) { notice(writingError(error)); }
    finally { wait(false); }
  }
  return <div>
    <button type="button" className={s.primary} disabled={busy} onClick={()=>created ? void navigate(created,{state}) : void start()}>
      {created ? '查看新稿' : busy ? '正在建立…' : '另存为新稿并挂证据'}</button>
    {message && <p role="status">{message}</p>}
  </div>;
}

function changed(a: Paragraph[], b: Paragraph[]) {
  return a.length !== b.length || a.some((p,i)=>p.id !== b[i]?.id || p.text !== b[i]?.text);
}

export function Outline({request,owner,save,recheck,onApply,onEdit,onClose}: Partial<Pick<EditorProps,'save'|'recheck'>> & {
  request:OutlineRequest; owner:string; onApply:(bindings:Binding[])=>void; onEdit:()=>void; onClose:()=>void;
}) {
  const {draft,paragraphs,library,notes,openNotes,docked} = useEvidence();
  const [rows, setRows] = useState<Row[] | null>(null);
  const stale = changed(request.original,paragraphs);
  const sources = new Map(library.items.map(item => [item.id, item]));
  const bindings = rows?.flatMap(row => row.skip ? [] : row.pool.slice(0,row.count).flatMap(sourceId =>
    sources.has(sourceId) && !notes.some(n => n.paragraphId === row.paragraphId && n.sourceId === sourceId)
      ? [{paragraphId:row.paragraphId,sourceId}] : [])) ?? [];
  const topics = request.paragraphs.map(({text},i) =>
    [draft.title, request.paragraphs[i-1]?.text.slice(-34), text].filter(Boolean).join(' '));
  const semantic = useVectorQuery(library, rows ? '' : topics);
  if (!rows && !library.readerLoading && semantic.state !== 'pending') {
    setRows(match(library.items,request.paragraphs,topics,semantic.rows));
  }
  function change(index:number, patch:Partial<Row>) {
    setRows(list => list && list.map((row,i) => i === index ? {...row,...patch} : row));
  }
  return <section className={s.panel} aria-label="粗纲配证据">
    <header><strong>粗纲配证据</strong><div>
      <button type="button" onClick={()=>openNotes()}><StudioIcon name="link" size={13}/> 证据 {notes.length}</button>
      <button type="button" aria-label="收起面板" onClick={onClose}><StudioIcon name="x"/></button>
    </div></header>
    <div className={s.list}>
      <div className={s.head}>
        <button type="button" onClick={onEdit}>调整分段</button>
        {!stale && rows && (request.fork && save && recheck ?
          <Fork request={request} save={save} recheck={recheck} owner={owner} bindings={bindings}/> :
          <button type="button" className={s.primary} disabled={!bindings.length || request.fork} onClick={()=>onApply(bindings)}>采用所选证据</button>)}
      </div>
      <p className={s.hint}>只添加旁注，原话不会混入文案。</p>
      {library.readerError && <p role="status" className={s.hint}>{library.readerError}仍可匹配已读到的原话。</p>}
      {stale ? <p role="status">原稿已变，请重新匹配。</p> :
        !rows ? <p role="status">正在逐段查找原话…</p> :
        rows.map((row,index) => <article key={index} className={s.entry} data-skip={row.skip}>
          <div className={s.head}>
            <small>第 {index+1} 段 · {intent(row.text)}</small>
            <div>
              {row.pool.length > row.count && (!docked || !row.fixed) && <button type="button" disabled={row.fixed || row.skip}
                onClick={()=>change(index,{pool:[...row.pool.slice(1),row.pool[0]!]})}>换一条</button>}
              {row.pool.length > 0 && <>
                <button type="button" aria-pressed={row.fixed} disabled={row.skip} onClick={()=>change(index,{fixed:!row.fixed})}>{row.fixed ? '已固定' : '固定'}</button>
                <button type="button" onClick={()=>change(index,{skip:!row.skip})}>{row.skip ? '恢复' : '跳过'}</button>
              </>}
            </div>
          </div>
          <h4 title={row.text}>{row.text.length>68 ? row.text.slice(0,68)+'…' : row.text}</h4>
          {row.pool.slice(0,row.count).map(id => {
            const source = sources.get(id);
            return source ? <SourceCard key={id} item={source} paragraphId={request.fork ? undefined : row.paragraphId}/> :
              <p key={id} className={s.hint}>出处当前不可用，本条不会采用。</p>;
          })}
          {row.pool.length < row.count && <p className={s.warn}>{/为什么|原因|导致|证明/.test(row.text) ?
            '原因没有查实，保留为待问的问题。' : '缺少可核对的原话，先留空。'}</p>}
          {row.count === 2 && row.pool.length >= 2 && <small>两条留言，不能据此确认是两户。</small>}
        </article>)}
    </div>
  </section>;
}
