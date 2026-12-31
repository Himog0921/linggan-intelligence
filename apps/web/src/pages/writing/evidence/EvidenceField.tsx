import { useId, useLayoutEffect, useRef, useState, type ComponentPropsWithRef } from 'react';
import { StudioIcon } from '../StudioIcon';
import { Quote } from './SourceCard';
import { createPortal } from 'react-dom';
import type { Paragraph } from '../api';
import { useEvidence } from './context';
import { parseCommand, rankEvidence } from './model';
import styles from './Evidence.module.css';

const commands = ['下一段','现场','反例','边界','追问','做法','数字','相似','积累'] as const;

type Props = Omit<ComponentPropsWithRef<'textarea'>, 'value' | 'onChange' | 'onCompositionStart' | 'onCompositionEnd'> & {
  paragraph: Paragraph;
  onText: (text: string) => void;
  onCompose: (composing: boolean) => void;
};

type Search = NonNullable<ReturnType<typeof parseCommand>> & {
  value: string;
  base: string;
  index: number;
};

// Mirror only the text before the trigger to anchor the choices to a wrapped line.
function place(field: HTMLTextAreaElement, menu: HTMLElement, start: number, preceding: HTMLTextAreaElement[]) {
  const rect = field.getBoundingClientRect();
  const style = getComputedStyle(field);
  const mirror = document.createElement('div');
  Object.assign(mirror.style, {
    position: 'fixed', visibility: 'hidden', top: '0', left: '0', whiteSpace: 'pre-wrap', boxSizing: 'border-box',
    overflowWrap: 'break-word', width: field.clientWidth + 'px', padding: style.padding,
    // V13 mirrors the computed font shorthand. With variable numerals the
    // shorthand can be empty, in which case its mirror inherits the studio font.
    fontFamily:style.fontFamily, fontVariantNumeric:style.fontVariantNumeric,
    fontWeight:style.fontWeight,
    fontSize:style.font ? style.fontSize : getComputedStyle(menu).fontSize,
    lineHeight:style.lineHeight,letterSpacing:style.letterSpacing,
  });
  // V13 measures one continuous textbox, including the blank lines between paragraphs.
  mirror.textContent = [...preceding.map(p => p.value), field.value.slice(0, start)].join('\n\n');
  const cursor = document.createElement('span');
  cursor.textContent = '\u200b';
  mirror.append(cursor);
  document.body.append(mirror);
  const x = rect.left + cursor.offsetLeft;
  const y = (preceding[0]?.getBoundingClientRect().top ?? rect.top) + cursor.offsetTop - field.scrollTop;
  mirror.remove();
  const height = menu.offsetHeight;
  const top = y + height + 44 > window.innerHeight && y > height ? y - height - 8 : y + 34;
  menu.style.top = Math.max(8,Math.min(top,window.innerHeight-height-12))+'px';
  menu.style.left = Math.max(12,Math.min(x-5,window.innerWidth-menu.offsetWidth-12))+'px';
}

export function EvidenceField({ paragraph, onText, onCompose, onFocus, onBlur, onKeyDown, ref, ...props }: Props) {
  const { docked, library, draft, paragraphs, attach, inspect, focus, fields, onRequestLibrary } = useEvidence();
  const [pending, setPending] = useState<Search | null>(null);
  const [composing, setComposing] = useState(false);
  const menu = useRef<HTMLElement>(null);
  const caret = useRef<number | null>(null);
  const list = useId();
  const search = pending?.base === paragraph.text ? pending : null;
  const open = !composing && search;
  const previous = paragraphs[paragraphs.findIndex(p => p.id === paragraph.id) - 1];
  const topic = search && (paragraph.text.slice(0, search.start).trim() || previous?.text.trim());
  const context = open && open.command === '下一段' ? [draft.title, previous?.text, topic].filter(Boolean).join(' ') : topic;
  const rows = open && !open.menu ? rankEvidence(library.items, open.command, context || draft.title, open.query) : [];
  if (open && !open.menu && !rows.length && !topic && draft.title) {
    rows.push(...rankEvidence(library.items, open.command, '', open.query));
  }
  const count = search?.menu ? commands.length : rows.length;
  const selected = Math.min(search?.index ?? 0, Math.max(count - 1, 0));
  const first = Math.floor(selected / 3) * 3;
  const personal = search?.command === '积累' || search?.command === '旧稿' || search?.command === '已发布';
  const similar = search?.command === '相似';
  const loading = personal ? library.personalLoading : similar ? library.loading : library.readerLoading;
  const error = personal ? library.personalError : similar ? library.error : library.readerError;

  useLayoutEffect(() => {
    const field = fields.current.get(paragraph.id);
    if (!field) return;
    if (caret.current !== null) {
      field.setSelectionRange(caret.current, caret.current);
      caret.current = null;
    }
    const target = menu.current;
    if (!open || !target) return;
    const preceding = docked ? paragraphs.slice(0, Math.max(0, paragraphs.findIndex(p => p.id === paragraph.id)))
      .map(p => fields.current.get(p.id)).filter((p): p is HTMLTextAreaElement => !!p) : [];
    const position = () => place(field, target, open.start, preceding);
    position();
    window.addEventListener('resize', position);
    document.addEventListener('scroll', position, true);
    return () => {
      window.removeEventListener('resize', position);
      document.removeEventListener('scroll', position, true);
    };
  }, [open, fields, paragraph.id, count, loading, error, first, docked, paragraphs, selected]);

  function change(value: string, end: number, plain = false) {
    const command = !plain && parseCommand(value, end);
    if (command && (search || value[command.start] !== paragraph.text[command.start])) {
      if (!search) onRequestLibrary?.();
      const before = value.slice(0, command.start);
      const after = value.slice(command.end);
      // A trigger can replace a text selection. Keep the selected sentence in the draft.
      const retained = paragraph.text.startsWith(before) && paragraph.text.endsWith(after)
        && paragraph.text.length >= before.length + after.length;
      const base = retained ? paragraph.text : before + after;
      setPending({ ...command, base, value, index: 0 });
      if (base !== paragraph.text) onText(base);
    } else {
      setPending(null);
      if (value !== paragraph.text) onText(value);
    }
  }

  function cancel() {
    if (search) caret.current = search.start;
    setPending(null);
  }

  function pick(index: number, show = false) {
    if (!search) return;
    if (search.menu) {
      const label = commands[index];
      const word = label === '积累' ? '@' : '/' + label;
      caret.current = search.start + word.length;
      change(search.value.slice(0, search.start) + word + search.value.slice(search.end), caret.current);
      return;
    }
    const row = rows[index];
    if (!row) return;
    cancel();
    if (show) inspect(paragraph.id, row.id);
    else attach(paragraph.id, row);
  }

  return <>
    <textarea {...props} ref={field => {
      if (field) fields.current.set(paragraph.id, field);
      else fields.current.delete(paragraph.id);
      if (typeof ref === 'function') return ref(field);
      if (ref) ref.current = field;
    }} value={search?.value ?? paragraph.text}
      aria-controls={open ? list : undefined}
      aria-activedescendant={open && count ? list + '-' + selected : undefined}
      onFocus={event => { focus(paragraph.id); onFocus?.(event); }}
      onBlur={event => { cancel(); onBlur?.(event); }}
      onCompositionStart={() => { setComposing(true); onCompose(true); }}
      onCompositionEnd={event => {
        setComposing(false);
        onCompose(false);
        change(event.currentTarget.value, event.currentTarget.selectionStart);
      }}
      onChange={event => {
        const field = event.currentTarget;
        const type = (event.nativeEvent as InputEvent).inputType;
        change(field.value, field.selectionStart, type === 'insertFromPaste' || type === 'insertFromDrop');
      }}
      onKeyDown={event => {
        if (composing || event.nativeEvent.isComposing || event.keyCode === 229) return;
        if (open && ['ArrowUp', 'ArrowDown', 'Tab', 'Enter', 'Escape'].includes(event.key)) {
          event.preventDefault();
          event.stopPropagation();
          if (event.key === 'Escape') cancel();
          else if (event.key === 'Tab' || event.key === 'Enter') pick(selected, event.key === 'Enter');
          else if (count) setPending({ ...open, index: (selected + count + (event.key === 'ArrowDown' ? 1 : -1)) % count });
          return;
        }
        if (open && ['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) {
          cancel();
          return;
        }
        onKeyDown?.(event);
      }} />
    {open && createPortal(<section ref={menu} className={styles.popover} aria-label="行内找素材"
      onMouseDown={event => event.preventDefault()}>
      <div className={styles.head}>
        <strong>{open.menu ? '想找什么？' : open.command+' · '+(loading ? '本机检索中…' : Math.min(3,rows.length-first)+' 条')}</strong>
        <button type="button" className={styles.control} tabIndex={-1} aria-label="关闭" onClick={cancel}><StudioIcon name="x"/></button>
      </div>
      <div id={list} role="listbox" aria-label={open.menu ? '检索方式' : '候选素材'} className={open.menu ? styles.commands : styles.results}>
        {open.menu ? commands.map((label, i) => <button type="button" key={label} role="option" tabIndex={-1}
          id={list + '-' + i} aria-selected={selected === i} onClick={() => pick(i)}>
          {label === '积累' ? '@ ' : '/ '}{label}
        </button>) : rows.slice(first, first + 3).map((row, i) => <button type="button" key={row.id} role="option" tabIndex={-1}
          id={list + '-' + (first + i)} aria-selected={selected === first + i} aria-posinset={first + i + 1} aria-setsize={rows.length}
          onClick={() => pick(first + i)}>
          <small>{row.label} · {row.title.length>29 ? row.title.slice(0,29)+'…' : row.title}</small>
          <span>{docked ? <Quote text={row.text.length>66 ? row.text.slice(0,66)+'…' : row.text}/> : row.text}</span>
        </button>)}
      </div>
      {!open.menu && !rows.length && <p role="status">{loading ? '正在读取素材…' : error ||
        (personal ? '没有匹配的材料，试试其他关键词。' : '没有贴合的原话，试试 /相似 加关键词。')}</p>}
      <small>{rows.length > 3 && `${selected + 1}/${rows.length} · `}↑ ↓ 选择&emsp;Tab {open.menu ? '进入' : '挂到段旁'}&emsp;↵ {open.menu ? '进入' : '看出处'}&emsp;Esc 关闭</small>
    </section>, document.body)}
  </>;
}
