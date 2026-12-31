import { editions, readLocal, type EditorProps } from '../editions/editions';
import { MemoAction } from '../editions/MemoAction';
import type { LibraryItem } from '../library/model';
import { SourceCard } from './SourceCard';
import { StudioIcon } from '../StudioIcon';
import { recordUse } from '../library/lastUse';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { ActionButton } from '../../../shared/ActionButton';
import type { Paragraph, Plan } from '../api';
import { displayLimits, readableParagraphs } from '../presentation';
import { WritingDialog } from '../WritingDialogs';
import { EvidenceContext, useEvidence } from './context';
import { appendNotes, type Binding, type EvidenceItem, type EvidenceLibrary, type Note } from './model';
import { readNotes, noteKey } from './notes';
import { Outline, OutlineInput, type OutlineRequest } from './Outline';
import styles from './Evidence.module.css';

type Panel = { kind: 'outline'|'shared' } | { kind: 'list'; paragraphId?: string } |
  { kind: 'detail'; paragraphId: string; sourceId: string };
type Props = Partial<Pick<EditorProps,'save'|'recheck'>> & { docked?: boolean; draft: Plan; library: EvidenceLibrary & { replacements?: EvidenceItem[]; save?:(item:LibraryItem)=>void }; owner: string; children: ReactNode; onRequestLibrary?: () => void };

function Details({ item }: { item: EvidenceItem }) {
  return <div className={styles.detail}>
    <small>{item.label}</small>
    <strong>{item.title}</strong>
    <blockquote>{item.text}</blockquote>
    {item.href && <a href={item.href} target="_blank" rel="noreferrer">查看原始记录 ↗</a>}
    {item.context && item.context !== item.text && <p>{item.context}</p>}
    {item.candidate?.material.source.kind === 'reader_quote' && <small>证据编号 · {item.candidate.material.source.evidence_ref}</small>}
    {item.candidate?.source?.limits && <p>{displayLimits(item.candidate.source.limits)}</p>}
    {item.kind === 'reader' && <small>读者的个人经历仅供参考。</small>}
  </div>;
}

export function EvidenceProvider(props: Props) {
  const storageKey = noteKey(props.owner, props.draft.plan_ref);
  return <Session key={storageKey} storageKey={storageKey} {...props} />;
}

function Session({ docked, save, recheck, storageKey, owner, draft, library, children, onRequestLibrary }: Props & { storageKey: string }) {
  const insertRef = useRef<((item:LibraryItem)=>void)|null>(null);
  const [request, match] = useState<OutlineRequest>();
  const groupId = editions(draft)[0]!.id;
  const sharingKey = noteKey(owner,groupId)+':shared';
  const [shared, setShared] = useState(()=>readLocal<string[]>(sharingKey,[]));
  const [notes, setNotes] = useState(() => readNotes(storageKey));
  const [panel, setPanel] = useState<Panel | null>(null);
  const [active, focus] = useState<string>();
  const [notice, setNotice] = useState<{ message: string; undo?: Note[] }>();
  const [temporary, setTemporary] = useState(false);
  const paragraphs = readableParagraphs(draft).filter(p => !p.material_id || draft.document.materials.some(m => m.id === p.material_id));
  const available = new Map(library.items.map(item => [item.id, item]));
  for (const item of library.replacements ?? []) {
    if (notes.some(n => n.sourceId === item.id)) available.set(item.id, item);
  }
  const ids = new Set(paragraphs.map(p => p.id));
  const paragraphNumber = (id: string | null) => draft.document.paragraphs.findIndex(p => p.id === id) + 1;
  const current = active && ids.has(active) ? active : undefined;
  const fields = useRef(new Map<string, HTMLTextAreaElement>());

  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(undefined), 8000);
    return () => window.clearTimeout(timer);
  }, [notice]);

  function update(next: Note[], message: string, undo?: Note[]) {
    setNotes(next);
    setNotice({ message, undo });
    try {
      localStorage.setItem(storageKey, JSON.stringify(next));
      setTemporary(false);
    } catch {
      setTemporary(true);
    }
  }

  function share(next:string[]) {
    setShared(next);
    try { localStorage.setItem(sharingKey,JSON.stringify(next)); }
    catch { setTemporary(true); }
  }

  function apply(bindings: Binding[]) {
    const next = appendNotes(notes, bindings.filter(row => ids.has(row.paragraphId) && available.has(row.sourceId)));
    const added = next.length - notes.length;
    if (added) {
      const used = next.slice(notes.length).map(n=>n.sourceId);
      recordUse(owner,draft,used);
      share([...new Set([...shared,...used])]);
    }
    if (added) update(next, `已挂好 ${added} 条证据，正文保持原样。`, notes);
    else setNotice({ message: '未新增证据，请核对出处或查看已有旁注。' });
    setPanel(null);
  }

  function unlink(paragraphId: string) {
    if (notes.some(n => n.paragraphId === paragraphId)) {
      update(notes.map(n => n.paragraphId === paragraphId ? { ...n, paragraphId: null } : n), '原段已拆分，请在本篇证据中重新关联。');
    }
  }

  const detail = panel?.kind === 'detail' && available.get(panel.sourceId);
  const close = () => setPanel(null);

  const modal = docked ? 'v13' : undefined;
  const sharedItems = library.items.filter((item:LibraryItem)=>item.held || shared.includes(item.id) || notes.some(n=>n.sourceId===item.id));
  const total = sharedItems.filter(item=>shared.includes(item.id)).length;
  const dock = request ? <Outline key={JSON.stringify(request.paragraphs.map(row=>row.id))} request={request} owner={owner}
    save={save} recheck={recheck} onApply={bindings=>{apply(bindings);match(undefined);}} onClose={()=>match(undefined)}
    onEdit={()=>setPanel({kind:'outline'})}/> : null;
  const content = panel && <>
    {panel.kind === 'detail' && <WritingDialog variant={modal} title="来源与上下文" onClose={close}>
      <div className={styles.content}>{detail ? <>
        <Details item={detail} />
        <div className={styles.actions}>
          {library.save && !detail.saved && (detail.kind === 'reader' || detail.id.startsWith('work:') || detail.historyKind) &&
            <button type="button" onClick={()=>library.save?.(detail)}>存入积累</button>}
          <button type="button" disabled={shared.includes(detail.id)}
            onClick={()=>share([...shared,detail.id])}>{shared.includes(detail.id) ? '已留在本题' : '留在本题'}</button>
          {docked && !detail.referenceOnly && <button type="button" onClick={()=>{close();insertRef.current?.(detail);}}>摘入原句</button>}
          <button type="button" className={styles.primary} disabled={!current && !ids.has(panel.paragraphId)}
            onClick={()=>apply([{ paragraphId: current || panel.paragraphId, sourceId:detail.id }])}>挂到光标段</button>
        </div>
      </> : <p role="status">来源或段落当前不可用，请关闭后重新核对。</p>}</div>
    </WritingDialog>}
    {panel.kind === 'outline' && <OutlineInput previous={request} onRun={value=>{match(value);close();}} onClose={close}/>}
    {panel.kind === 'shared' && <WritingDialog variant={modal} title={'本题材料 · ' + (draft.title || '未命名写案')} onClose={close}>
      <div className={styles.content}>
        <small>本机题内共享 {total} 条，其他为本篇候选。</small>
        {sharedItems.map(item=><SourceCard key={item.id} item={item} paragraphId={current}>
          <button type="button" onClick={()=>share(shared.includes(item.id) ? shared.filter(id=>id!==item.id) : [...shared,item.id])}>
            {shared.includes(item.id) ? '从本题移除' : '共享到本题'}
          </button>
        </SourceCard>)}
        {!sharedItems.length && <p>用 / 找到原话，按 Tab 挂到段旁，即可在本机同题版本中查看可用材料。</p>}
      </div>
    </WritingDialog>}
    {panel.kind === 'list' && <WritingDialog variant={modal} title={panel.paragraphId ? '第 '+paragraphNumber(panel.paragraphId)+' 段 · 出处' : '本篇证据'} onClose={close}>
      <div className={styles.content}>
      <div className={styles.head}>
        <small title="旁注仅在本机保存，取下旁注会保留原素材。">编号和原话留在工作台，不进入成图。</small>
        <button type="button" onClick={()=>setPanel({kind:'shared'})}>题内材料 {total}</button>
      </div>
      {!notes.length && <p>输入 / 检索，按 Tab 把证据挂到这段旁边。</p>}
      {notes.filter(n => !panel.paragraphId || panel.paragraphId === n.paragraphId).map(n => {
        const item = available.get(n.sourceId);
        const [kind, ref, , line] = n.sourceId.split(':');
        const newer = !item && line && library.replacements?.find(row => {
          const [source, work, , paragraph] = row.id.split(':');
          return kind === source && work === ref && line === paragraph && row.id !== n.sourceId;
        });
        const linked = n.paragraphId && ids.has(n.paragraphId);
        const number = '[' + n.no + '] ' + (linked ? '第 '+paragraphNumber(n.paragraphId)+' 段' : '原段已变化或不可见，请重新关联');
        const actions = <div>
          {linked && <button type="button" onClick={()=>{
            close();
            requestAnimationFrame(()=>{
              const field = fields.current.get(n.paragraphId!);
              field?.focus();field?.select();field?.scrollIntoView?.({block:'center'});
            });
          }}>定位</button>}
          {item && <button type="button" disabled={!current || notes.some(row => row.paragraphId === current && row.sourceId === n.sourceId)}
            title={current ? '移到第 '+paragraphNumber(current)+' 段' : '请先点击正文中的目标段落'}
            onClick={()=>{
              update(notes.map(row=>row===n ? {...n,paragraphId:current!} : row),'已移到光标段。',notes);
              close();
            }}>移到光标段</button>}
          <button type="button" onClick={()=>{
            update(notes.filter(row=>row!==n),'已从本篇取下。',notes);
            close();
          }}>取下</button>
        </div>;
        if (item) return <SourceCard key={n.no} number={number} item={item} paragraphId={n.paragraphId}>{actions}</SourceCard>;
        return <article key={n.no} className={styles.entry}>
          <div className={styles.head}><strong>{number}</strong>{actions}</div>
          {newer ? <>
            <p className={styles.hint}>旧版已无法核对。请确认同一段落的新版内容。</p>
            <Details item={newer} />
            <ActionButton size="compact" disabled={notes.some(row => row.paragraphId === n.paragraphId && row.sourceId === newer.id)}
              onClick={() => {
                update(notes.map(row => row === n ? { ...n, sourceId: newer.id } : row), '已换到新版出处，正文保持原样。', notes);
                recordUse(owner, draft, [newer.id]);
                close();
              }}>换到新版</ActionButton>
          </> : <p className={styles.hint}>{library.loading ? '正在核对出处…' : '当前无法核对出处，请检查素材和账号。'}</p>}
        </article>;
      })}
      <div className={styles.actions}>
        <MemoAction plan={draft} label="置顶评论备忘"/>
        <button type="button" className={styles.primary} onClick={()=>setPanel({kind:'outline'})}>给粗纲配证据</button>
      </div>
      </div>
    </WritingDialog>}
  </>;
  return <EvidenceContext.Provider value={{
    docked, insertRef, dock: docked ? dock : null, closeDock: ()=>{match(undefined);close();},
    draft, library, paragraphs, notes, focus, unlink, fields, onRequestLibrary,
    attach: (paragraphId, item) => apply([{ paragraphId, sourceId: item.id }]),
    inspect: (paragraphId, sourceId) => setPanel({ kind: 'detail', paragraphId, sourceId }),
    outline: () => { onRequestLibrary?.(); setPanel({ kind: 'outline' }); },
    openNotes: paragraphId => { onRequestLibrary?.(); setPanel({ kind: 'list', paragraphId }); },
  }}>
    {children}
    {notice && !panel && <div role="status" className={styles.toast}>
      {notice.message}{temporary && '本机存储不可用，本次修改仅留在当前页面。'}
      {notice.undo && <ActionButton aria-label="撤销证据修改" size="compact" variant="quiet" onClick={() => update(notice.undo!, '已撤销证据修改。')}>撤销</ActionButton>}
    </div>}
    {!docked && dock}
    {content}
  </EvidenceContext.Provider>;
}

export function EvidenceToolbar() {
  const { outline } = useEvidence();
  return <button className={styles.control} type="button" onClick={outline} aria-label="给粗纲配证据"><StudioIcon name="spark" size={13} />配证据</button>;
}

export function EvidenceCount() {
  const { notes, paragraphs, openNotes } = useEvidence();
  const orphan = notes.some(n => !paragraphs.some(p => p.id === n.paragraphId));
  return <button className={styles.control} type="button" aria-label={notes.length ? undefined : '证据 0'} onClick={() => openNotes()}><StudioIcon name="link" size={13} />证据{notes.length ? ' ' + notes.length : ''}{orphan && ' · 待重挂'}</button>;
}

export function EvidenceNotes({ paragraph }: { paragraph: Paragraph }) {
  const { notes, openNotes, draft } = useEvidence();
  const linked = notes.filter(n => n.paragraphId === paragraph.id);
  if (!linked.length) return null;
  const index = draft.document.paragraphs.findIndex(p => p.id === paragraph.id);
  const numbers = linked.map(n => n.no).join('·');
  return <button title={'段旁证据 ' + numbers} data-writing-evidence="" className={styles.marker} type="button" aria-label={`第 ${index + 1} 段的出处`}
    onClick={() => openNotes(paragraph.id)}>{numbers}</button>;
}
