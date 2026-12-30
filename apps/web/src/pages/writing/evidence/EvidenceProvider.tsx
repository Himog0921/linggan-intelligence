import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import { recordUse } from '../library/lastUse';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { ActionButton } from '../../../shared/ActionButton';
import type { Paragraph, Plan } from '../api';
import { displayLimits, readableParagraphs } from '../presentation';
import { WritingDialog } from '../WritingDialogs';
import { EvidenceContext, useEvidence } from './context';
import { appendNotes, type Binding, type EvidenceItem, type EvidenceLibrary, type Note } from './model';
import { readNotes, noteKey } from './notes';
import { Outline } from './Outline';
import styles from './Evidence.module.css';

type Panel = { kind: 'outline' } | { kind: 'list'; paragraphId?: string } |
  { kind: 'detail'; paragraphId: string; sourceId: string };
type Props = { draft: Plan; library: EvidenceLibrary & { replacements?: EvidenceItem[] }; owner: string; children: ReactNode; onRequestLibrary?: () => void };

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

function Session({ storageKey, owner, draft, library, children, onRequestLibrary }: Props & { storageKey: string }) {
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

  function apply(bindings: Binding[]) {
    const next = appendNotes(notes, bindings.filter(row => ids.has(row.paragraphId) && available.has(row.sourceId)));
    const added = next.length - notes.length;
    if (added) recordUse(owner, draft, next.slice(notes.length).map(n => n.sourceId));
    if (added) update(next, `已挂好 ${added} 条证据，正文保持原样。`, notes);
    else setNotice({ message: '未新增证据，请核对出处或查看已有旁注。' });
    setPanel(null);
  }

  function unlink(paragraphId: string) {
    if (notes.some(n => n.paragraphId === paragraphId)) {
      update(notes.map(n => n.paragraphId === paragraphId ? { ...n, paragraphId: null } : n), '原段已拆分，请在本篇证据中重新关联。');
    }
  }

  const detail = panel?.kind === 'detail' && ids.has(panel.paragraphId) && available.get(panel.sourceId);
  const close = () => setPanel(null);

  return <EvidenceContext.Provider value={{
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
    {panel?.kind === 'detail' && <WritingDialog title="来源与上下文" onClose={close}>
      {detail ? <>
        <Details item={detail} />
        <ActionButton variant="primary" onClick={() => apply([{ paragraphId: panel.paragraphId, sourceId: detail.id }])}>挂到本段</ActionButton>
      </> : <p role="status">来源或段落当前不可用，请关闭后重新核对。</p>}
    </WritingDialog>}
    {panel?.kind === 'outline' && <Outline onApply={apply} onClose={close} />}
    {panel?.kind === 'list' && <WritingDialog title={panel.paragraphId ? '段旁出处' : '本篇证据'} onClose={close}>
      <p className={styles.hint}>旁注仅在本机保存，不进入正文和成图。取下旁注会保留原素材。</p>
      {!notes.length && <p>在正文输入 / 找读者原话，或输入 @ 找个人积累。</p>}
      {notes.filter(n => !panel.paragraphId || panel.paragraphId === n.paragraphId).map(n => {
        const item = available.get(n.sourceId);
        const [kind, ref, , line] = n.sourceId.split(':');
        const newer = !item && line && library.replacements?.find(row => {
          const [source, work, , paragraph] = row.id.split(':');
          return kind === source && work === ref && line === paragraph && row.id !== n.sourceId;
        });
        const linked = n.paragraphId && ids.has(n.paragraphId);
        return <article key={n.no} className={styles.entry}>
          <strong>〔{n.no}〕{linked ? `第 ${paragraphNumber(n.paragraphId)} 段` : '原段已变化或不可见，请重新关联'}</strong>
          {!linked && !current && <p className={styles.hint}>先关闭此处，点击正文中的目标段落，再从本篇证据移到光标段。</p>}
          {item ? <Details item={item} /> : newer ? <>
            <p className={styles.hint}>旧版已无法核对。请确认同一段落的新版内容。</p>
            <Details item={newer} />
            <ActionButton size="compact" disabled={notes.some(row => row.paragraphId === n.paragraphId && row.sourceId === newer.id)}
              onClick={() => {
                update(notes.map(row => row === n ? { ...n, sourceId: newer.id } : row), '已换到新版出处，正文保持原样。', notes);
                recordUse(owner, draft, [newer.id]);
                close();
              }}>换到新版</ActionButton>
          </> : <p className={styles.hint}>{library.loading ? '正在核对出处…' : '当前无法核对出处，请检查素材和账号。'}</p>}
          <div className={styles.actions}>
            {linked && <ActionButton size="compact" variant="quiet" onClick={() => {
              close();
              requestAnimationFrame(() => fields.current.get(n.paragraphId!)?.focus());
            }}>定位</ActionButton>}
            {current && current !== n.paragraphId && item && <ActionButton size="compact" variant="quiet"
              disabled={notes.some(row => row.paragraphId === current && row.sourceId === n.sourceId)}
              onClick={() => {
                update(notes.map(row => row === n ? { ...n, paragraphId: current } : row), '已移到光标段。', notes);
                close();
              }}>移到光标段 · 第 {paragraphNumber(current)} 段</ActionButton>}
            <ActionButton size="compact" variant="quiet" onClick={() => {
              update(notes.filter(row => row !== n), '已从本篇取下。', notes);
              close();
            }}>取下</ActionButton>
          </div>
        </article>;
      })}
      <ActionButton onClick={() => setPanel({ kind: 'outline' })}>给粗纲配证据</ActionButton>
    </WritingDialog>}
  </EvidenceContext.Provider>;
}

export function EvidenceToolbar() {
  const { outline } = useEvidence();
  return <button className={styles.control} type="button" onClick={outline} aria-label="给粗纲配证据"><IntelligenceIcon name="evidence" size={14} />配证据</button>;
}

export function EvidenceCount() {
  const { notes, paragraphs, openNotes } = useEvidence();
  const orphan = notes.some(n => !paragraphs.some(p => p.id === n.paragraphId));
  return <button className={styles.control} type="button" onClick={() => openNotes()}>证据 {notes.length}{orphan && ' · 待重挂'}</button>;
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
