import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { Link } from 'react-router';
import { FocusDesk } from '../../shared/FocusDesk';
import { writingUrl } from '../writing/api';
import { usePocket } from '../writing/library/pocket';
import { HistoryPicker } from '../writing/library';
import css from '../writing/Studio.module.css';
import { OriginalWritingLink } from './OriginalWritingLink';
import { ReviewPanel } from './review/ReviewPanel';
import { draftLines } from './review/draftLines';
import { canJoin, splitParagraph } from './manuscriptFlow';
import type { WorkDocument } from './workbenchModel';
import styles from './ManuscriptFocus.module.css';

interface Props {
  domain: string;
  work: string;
  revisionId: string;
  ownText?: boolean;
  memberRef?: string;
  role: 'admin' | 'operator';
  draft: WorkDocument;
  edit: (next: WorkDocument) => void;
  composing: boolean;
  compose: (value: boolean) => void;
  accountName?: string;
  onExit: () => void;
  onDelivery: () => void;
  onSave: () => void;
  saveDisabled: boolean;
  saveText: string;
  saved: boolean;
  readOnly?: boolean;
  notices?: ReactNode;
  historyControls?: ReactNode;
}

type Cursor = { id: string; start: number; end: number };

/** Both legacy work types stay in their own editor and revision lifecycle. */
export function ManuscriptFocus({ domain, work, role, memberRef, revisionId, ownText, draft, edit, compose, composing,
  accountName, onExit, onDelivery, onSave, saveDisabled, saveText, saved, readOnly, notices, historyControls }: Props) {
  const [pane, setPane] = useState<'history' | 'review' | null>(null);
  const [active, setActive] = useState('');
  const [selection, setSelection] = useState<{ id: string; text: string }>();
  const [notice, setNotice] = useState('');
  const pocket = usePocket(memberRef, domain);
  const cursor = useRef<Cursor | null>(null);
  const pending = useRef<Cursor | null>(null);
  const paper = useRef<HTMLElement>(null);
  const { paragraphs, experienceGaps } = draft;
  const visible = paragraphs.filter(p => !experienceGaps.includes(p.id));
  const context = visible.find(p => p.id === active)?.text || visible.at(-1)?.text || '';
  const focus = useCallback((id: string, start = 0, end = start) => {
    const input = Array.from(paper.current?.querySelectorAll('textarea') ?? [])
      .find(field => field.dataset.paragraph === id);
    if (!input) return;
    input.focus();
    input.setSelectionRange(start, end);
    input.scrollIntoView?.({ block: 'nearest' });
  }, []);
  useLayoutEffect(() => {
    if (!window.CSS?.supports?.('field-sizing', 'content')) {
      paper.current?.querySelectorAll('textarea').forEach(input => {
        input.style.height = 'auto';
        if (input.scrollHeight) input.style.height = input.scrollHeight + 'px';
      });
    }
    if (pending.current) {
      const { id, start, end } = pending.current;
      pending.current = null;
      focus(id, start, end);
    }
  }, [draft, pane, focus]);
  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      if (event.isComposing || composing || event.defaultPrevented || window.document.querySelector('[role="dialog"]')) return;
      if (event.key === 'Escape' && pane) {
        setPane(null);
        if (cursor.current) focus(cursor.current.id, cursor.current.start, cursor.current.end);
      }
      if (!(event.metaKey || event.ctrlKey)) return;
      if (event.key.toLowerCase() === 'k' && memberRef) {
        event.preventDefault();
        setPane('history');
      }
      if (event.key.toLowerCase() === 's') {
        event.preventDefault();
        if (!saveDisabled) onSave();
      }
    }
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  function remember(id: string, input: HTMLTextAreaElement) {
    const text = input.value.slice(input.selectionStart, input.selectionEnd).trim();
    setSelection(text ? { id, text } : undefined);
    cursor.current = { id, start: input.selectionStart, end: input.selectionEnd };
    setActive(id);
  }
  async function collect(text: string, ref: string) {
    setNotice('');
    if (ownText) {
      if (!await pocket.remember(text)) return;
      setNotice('已存到我的手记');
    } else {
      if (!await pocket.toggle(ref)) return;
      setNotice(pocket.refs.includes(ref) ? '已移除段落引用' : '已收藏本版整段引用，更新稿件后请重新核对');
    }
    setSelection(undefined);
  }
  function append(text = '') {
    const id = crypto.randomUUID();
    pending.current = { id, start: text.length, end: text.length };
    edit({ ...draft, paragraphs: [...paragraphs, { id, text }] });
  }
  function update(id: string, text: string) {
    edit({ ...draft, paragraphs: paragraphs.map(p => p.id === id ? { ...p, text } : p) });
  }
  function insert(text: string) {
    if (readOnly || composing) return;
    const at = cursor.current;
    const p = visible.find(row => row.id === at?.id);
    if (!at || !p || draft.experienceSlots.some(slot => slot.paragraphId === p.id)) return append(text);
    const offset = at.start + text.length;
    pending.current = { id: p.id, start: offset, end: offset };
    update(p.id, p.text.slice(0, at.start) + text + p.text.slice(at.end));
  }
  const history = pane === 'history';
  const reviewing = pane === 'review';
  const brand = <><b aria-hidden>LI</b><span>我的创作</span></>;
  return <div className={styles.frame}>
    <FocusDesk label="稿件专注写作" notices={notices}
      heading={<>
        {saved ? <Link className={css.brand} to={writingUrl(domain)} aria-label="我的创作">{brand}</Link>
          : <span className={css.brand} title="保存后可返回我的创作">{brand}</span>}
        <button type="button" className={css.small} disabled={composing} onClick={onExit}>完整工作台</button>
      </>}
      tabs={<>
        <button type="button" aria-pressed={!pane} onClick={() => setPane(null)}>写作</button>
        {memberRef && <button type="button" aria-pressed={history} onClick={() => setPane(history ? null : 'history')}>查积累</button>}
      </>}
      actions={<>
        <button type="button" className={css.audit} aria-expanded={reviewing} disabled={composing}
          onClick={() => setPane(reviewing ? null : 'review')}>发布前审稿</button>
        <button type="button" className={css.small} disabled={saveDisabled || composing} aria-label="保存稿件"
          onClick={onSave}><span role="status">{saveText}</span></button>
        <button type="button" className={css.deliver} disabled={composing} onClick={onDelivery}>交付 →</button>
      </>}
      asideLabel={reviewing ? '发布前审稿' : '查积累'}
      aside={reviewing ? <div className={css.review}>
        <ReviewPanel textOnly lines={draftLines(draft).filter(line => line.kind === 'title' || line.kind === 'body')}
          onLocate={anchor => { if (!composing) focus(anchor.replace(/^body:/, '')); }} onClose={() => setPane(null)} />
      </div> : history && memberRef ? <HistoryPicker domain={domain} role={role} memberRef={memberRef} workId={work}
        title={draft.title} context={context} onInsert={insert} /> : null}
      footer={<>
        <div className={css.group}>
          <span>{Array.from(visible.map(p => p.text).join('')).length} 字 · {paragraphs.length} 段</span>
          {historyControls}
          {pocket.importFailed && !pocket.error && !history && <span role="alert">
            旧积累导入未完成。<button type="button" className={css.small} onClick={pocket.retry}>重试导入</button>
          </span>}
          {pocket.error && !history ? <span role="alert">
            积累读取失败。<button type="button" className={css.small} onClick={pocket.retry}>重新读取积累</button>
          </span> : pocket.failed ? <span role="alert">积累变更未确认，请重试刚才的操作。</span> :
            notice && <span role="status">{notice}</span>}
        </div>
        <div className={css.group}>
          {saved && <OriginalWritingLink memberRef={memberRef} work={work} domain={domain} />}
          {memberRef && <span className={styles.detail}>⌘ / Ctrl K 查积累</span>}
          <span className={styles.detail}>⌘ / Ctrl S 保存</span>
        </div>
      </>}>
      <article ref={paper} className={css.paper} onCompositionStart={() => compose(true)} onCompositionEnd={() => compose(false)}>
        <div className={css.meta}><span>{draft.ideaName || '运营稿件'}</span><span>{accountName}</span></div>
        <div className={css.titleRow}>
          <h1 aria-label={draft.title || '未命名稿件'}><textarea rows={1} aria-label="正文标题" data-paragraph="title"
            value={draft.title} placeholder="写个标题" readOnly={readOnly}
            onKeyDown={event => {
              if (event.key === 'Enter' && !event.nativeEvent.isComposing && !composing && !readOnly) {
                event.preventDefault();
                if (visible[0]) focus(visible[0].id);
                else append();
              }
            }}
            onChange={event => edit({ ...draft, title: event.target.value.replace(/[\r\n]+/g, ' ') })} /></h1>
          <span title="标题建议控制在 20 字内">{Array.from(draft.title).length} / 20</span>
        </div>
        {paragraphs.map((p, index) => {
          if (experienceGaps.includes(p.id)) return <p key={p.id} className={styles.source}>请在完整工作台补全经历位。</p>;
          const linked = draft.experienceSlots.some(slot => slot.paragraphId === p.id);
          const ref = `draft:${work}:${revisionId}:${p.id}`;
          return <div key={p.id} className={css.paragraph}>
            {memberRef && selection?.id === p.id && !linked && (ownText || saved) && <button type="button"
              className={css.collect} disabled={pocket.disabled} onMouseDown={e => e.preventDefault()} onClick={() => void collect(selection.text, ref)}>
              {ownText ? '存到积累' : pocket.refs.includes(ref) ? '移除段落引用' : '收藏整段引用'}
            </button>}
            <textarea rows={1} aria-label={`正文第 ${index + 1} 段`} className={css.prose} data-paragraph={p.id}
              value={p.text} placeholder="写下这一段…" readOnly={readOnly}
              onBlur={() => setSelection(undefined)}
              onFocus={event => remember(p.id, event.currentTarget)} onSelect={event => remember(p.id, event.currentTarget)}
              onChange={event => { remember(p.id, event.currentTarget); update(p.id, event.currentTarget.value); }}
              onKeyDown={event => {
                if (event.nativeEvent.isComposing || event.keyCode === 229 || composing || readOnly) return;
                const { selectionStart, selectionEnd } = event.currentTarget;
                if (event.key === 'Enter' && !event.shiftKey && !linked) {
                  event.preventDefault();
                  const id = crypto.randomUUID();
                  pending.current = { id, start: 0, end: 0 };
                  edit(splitParagraph(draft, p.id, selectionStart, selectionEnd, id));
                  return;
                }
                if (event.shiftKey || selectionStart !== selectionEnd) return;
                const prev = paragraphs[index - 1];
                const next = paragraphs[index + 1];
                if (prev && !experienceGaps.includes(prev.id) && !selectionStart &&
                    ['ArrowLeft', 'ArrowUp', 'Backspace'].includes(event.key)) {
                  event.preventDefault();
                  const offset = prev.text.length;
                  if (event.key === 'Backspace' && canJoin(draft, prev.id, p.id)) {
                    pending.current = { id: prev.id, start: offset, end: offset };
                    const rows = paragraphs.slice();
                    rows.splice(index - 1, 2, { ...prev, text: prev.text + p.text });
                    edit({ ...draft, paragraphs: rows });
                  } else focus(prev.id, offset);
                } else if (next && !experienceGaps.includes(next.id) && selectionEnd === p.text.length &&
                    ['ArrowRight', 'ArrowDown'].includes(event.key)) {
                  event.preventDefault();
                  focus(next.id);
                }
              }} />
            {linked && <div className={styles.source}>经历库 · 请在完整工作台核验来源</div>}
          </div>;
        })}
        <button type="button" className={paragraphs.length ? css.add : css.begin} disabled={readOnly || composing}
          onClick={() => append()}>{paragraphs.length ? '＋ 我来补写' : '写下第一句话…'}</button>
      </article>
    </FocusDesk>
  </div>;
}
