import { useState, useLayoutEffect, type RefObject } from 'react';
import { ActionButton } from '../../shared/ActionButton';
import { EvidenceField, EvidenceNotes, useEvidence } from './evidence';
import { LIBRARY_MIME, type LibraryItem } from './library';
import type { Material, Paragraph, Plan } from './api';
import { dropOffset, splitLines, type Cursor } from './draftFlow';
import { readableParagraphs, slotLabel } from './presentation';
import css from './Studio.module.css';

export function FlowPaper({ active, draft, cursor, onActive, onEdit, onCompose, onInsert, onSource, onRemove, onMove, onNotice, onCollect, checking }: {
  active?: string;
  draft: Plan;
  cursor: RefObject<Cursor | undefined>;
  onActive: (id: string) => void;
  onEdit: (paragraphs: Paragraph[]) => void;
  onCompose: (value: boolean) => void;
  onInsert: (item: LibraryItem, cursor: Cursor) => void;
  onSource: (material: Material) => void;
  onRemove: (paragraph: Paragraph) => void;
  onMove: (id: string, direction: 1 | -1) => void;
  onNotice: (text: string) => void;
  onCollect?: (text: string) => void;
  checking: boolean;
}) {
  const [selection, setSelection] = useState<{ id: string; text: string }>();
  const { fields, library, unlink } = useEvidence();
  // The first field is editable before the first keystroke without saving a placeholder.
  const [empty] = useState<Paragraph>(()=>({id:crypto.randomUUID(),text:'',material_id:null}));
  const { materials } = draft.document;
  const paragraphs = draft.document.paragraphs.length ? draft.document.paragraphs : [empty];
  const readable = new Set(readableParagraphs(draft));
  useLayoutEffect(() => {
    if (window.CSS?.supports?.('field-sizing', 'content')) return;
    const resize = () => {
      for (const field of fields.current.values()) {
        field.style.height = 'auto';
        if (field.scrollHeight) field.style.height = field.scrollHeight + 'px';
      }
    };
    resize();
    window.addEventListener('resize', resize);
    return () => window.removeEventListener('resize', resize);
  }, [fields, draft.document.paragraphs]);

  function focus(id: string, offset: number) {
    requestAnimationFrame(() => {
      const field = fields.current.get(id);
      field?.focus();
      field?.setSelectionRange(offset, offset);
    });
  }

  function split(index: number, field: HTMLTextAreaElement, value: string) {
    const p = paragraphs[index]!;
    const { parts, id, offset } = splitLines(p, field.selectionStart, field.selectionEnd, value);
    if (paragraphs.length - 1 + parts.length > 256 || parts.some(part => part.text.length > 20000)) {
      onNotice('每篇最多 256 段，每段最多两万字。请缩短后重试。');
      return;
    }
    if (field.selectionStart > 0 && field.selectionEnd < p.text.length) unlink(p.id);
    if (!field.selectionStart && p.text && parts.length > 1) {
      parts[0]!.id = id;
      parts[parts.length - 1]!.id = p.id;
    }
    const next = paragraphs.slice();
    next.splice(index, 1, ...parts);
    onEdit(next);
    focus(parts[parts.length - 1]!.id, offset);
  }

  return paragraphs.map((p, index) => {
    const material = materials.find(m => m.id === p.material_id);
    const label = material?.slot ? slotLabel[material.slot] : `第 ${index + 1} 段`;
    const remember = (field: HTMLTextAreaElement) => {
      const text = field.value.slice(field.selectionStart,field.selectionEnd).trim();
      setSelection(!p.material_id && text && onCollect ? { id:p.id, text } : undefined);
      onActive(p.id);
      cursor.current = { id: p.id, start: field.selectionStart, end: field.selectionEnd };
    };
    return <article key={p.id} data-current={active===p.id && !!p.text} className={css.paragraph}>
      {p!==empty && <div className={css.tools}>
        <button type="button" aria-label={`第 ${index + 1} 段操作`}>⋮</button>
        <div>
          <ActionButton size="compact" variant="quiet" disabled={!index} aria-label={`上移第 ${index + 1} 段`} onClick={() => onMove(p.id, -1)}>上移</ActionButton>
          <ActionButton size="compact" variant="quiet" disabled={index === paragraphs.length - 1} aria-label={`下移第 ${index + 1} 段`} onClick={() => onMove(p.id, 1)}>下移</ActionButton>
          {!p.material_id && onCollect && !!p.text.trim() && <ActionButton size="compact" variant="quiet" onClick={() => onCollect(p.text)}>存整段</ActionButton>}
          <ActionButton size="compact" variant="quiet" onClick={() => onRemove(p)}>{material ? '放回备选' : '移除此段'}</ActionButton>
        </div>
      </div>}
      {selection?.id === p.id && onCollect && <button className={css.collect} type="button"
        onMouseDown={e => e.preventDefault()} onClick={() => { onCollect(selection.text); setSelection(undefined); }}>存到积累</button>}
      {material && <button className={css.from} onClick={() => onSource(material)}>看出处</button>}
      {p!==empty && !readable.has(p) ? <p>{checking ? '正在核对关联来源…' : '关联内容已隐藏。'}</p> :
        <EvidenceField id={'writing-paragraph-' + p.id} paragraph={p} aria-label={label} rows={1}
          placeholder={index === 0 ? '从这里开始写。输入 / 找原话，@ 找积累。' : '继续写…'}
          maxLength={20000} onCompose={onCompose} className={css.prose}
          onBlur={() => setSelection(undefined)}
          onSelect={event => remember(event.currentTarget)} onFocus={event => remember(event.currentTarget)}
          onText={text => onEdit(paragraphs.map(item => item.id === p.id ? { ...item, text } : item))}
          onPaste={event => {
            const text = event.clipboardData.getData('text/plain');
            if (!text.includes('\n')) return;
            event.preventDefault();
            split(index, event.currentTarget, text);
          }}
          onDragOver={event => {
            if (event.dataTransfer.types.includes(LIBRARY_MIME)) event.preventDefault();
          }}
          onDrop={event => {
            if (!event.dataTransfer.types.includes(LIBRARY_MIME)) return;
            event.preventDefault();
            const item = library.items.find(row => row.id === event.dataTransfer.getData(LIBRARY_MIME));
            if (!item) { onNotice('这项素材已不可用，请重新选择。'); return; }
            const start = dropOffset(event.currentTarget, event.clientX, event.clientY);
            onInsert(item, { id: p.id, start, end: start });
          }}
          onKeyDown={event => {
            if (event.defaultPrevented || event.nativeEvent.isComposing || event.keyCode === 229) return;
            const field = event.currentTarget;
            const { selectionStart: start, selectionEnd: end } = field;
            if (event.key === 'Enter' && !event.shiftKey && !event.metaKey && !event.ctrlKey) {
              event.preventDefault();
              if (material && start === end && end === p.text.length && paragraphs.length < 256) {
                const fresh = { id: crypto.randomUUID(), text: '' };
                const next = paragraphs.slice();
                next.splice(index + 1, 0, fresh);
                onEdit(next);
                focus(fresh.id, 0);
              } else split(index, field, '\n');
              return;
            }
            if (event.shiftKey || start !== end) return;
            const prev = paragraphs[index - 1];
            const next = paragraphs[index + 1];
            if (prev && readable.has(prev) && !start && event.key === 'Backspace') {
              event.preventDefault();
              if (prev.material_id === p.material_id || (!prev.material_id && !p.material_id)) {
                if (prev.text.length + p.text.length > 20000) return;
                if (p.text) unlink(p.id);
                const rows = paragraphs.slice();
                rows.splice(index - 1, 2, { ...prev, text: prev.text + p.text });
                onEdit(rows);
              } else if (!p.text) onRemove(p);
              focus(prev.id, prev.text.length);
            } else if (prev && !start && (event.key === 'ArrowLeft' || event.key === 'ArrowUp')) {
              event.preventDefault(); focus(prev.id, prev.text.length);
            } else if (next && end === p.text.length && (event.key === 'ArrowRight' || event.key === 'ArrowDown')) {
              event.preventDefault(); focus(next.id, 0);
            }
          }} />}
      <EvidenceNotes paragraph={p} />
    </article>;
  });
}
