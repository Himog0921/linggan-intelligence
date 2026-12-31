import { useEffect, useRef, useState } from 'react';
import { SelectField } from '../../../shared/SelectField';
import type { LibraryItem } from './model';
import { kinds } from './memory';
import type { Library } from './useLibrary';
import s from './Rail.module.css';

export function MemoryForm({ library, item, seed, close }: { library: Library; item?: LibraryItem; seed?: Pick<LibraryItem,'text'|'title'|'label'>; close: (changed?: boolean) => void }) {
  const modal = useRef<HTMLDialogElement>(null);
  const [kind, setKind] = useState(item?.label || seed?.label || '原话');
  const [text, setText] = useState(item?.text || seed?.text || '');
  const [reason, setReason] = useState(item?.context || '');
  const [source, setSource] = useState(item?.title === '我的手记' ? '' : item?.title || seed?.title || '');
  const [split, setSplit] = useState(false);
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    if (!saving) return;
    const protect = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = '';
    };
    window.addEventListener('beforeunload', protect);
    return () => window.removeEventListener('beforeunload', protect);
  }, [saving]);
  const input = useRef<HTMLTextAreaElement>(null);
  const pocket = library.pocket;
  useEffect(() => {
    const dialog = modal.current!;
    dialog.showModal();
    input.current?.focus();
    return () => dialog.close();
  }, []);
  async function save() {
    const lines = (split ? text.split(/\r?\n/u) : [text]).map(t => t.trim()).filter(Boolean);
    setSaving(true);
    const ok = await pocket.writeMemory(lines.map(t => ({kind, text:t, reason: reason.trim(), source: source.trim()})), item?.id);
    setSaving(false);
    if (ok) close(true);
  }
  return <dialog aria-busy={saving} ref={modal} className={s.memory} aria-label={item ? '编辑积累' : '记到我的积累'}
    onCancel={e => { e.preventDefault(); if (!saving) close(); }}>
    <header><strong>{item ? '编辑积累' : '记到我的积累'}</strong><button type="button" disabled={saving} aria-label="关闭" onClick={() => close()}>×</button></header>
    <SelectField disabled={saving} label="积累类型" value={kind} options={kinds.map(value => ({value, label:value}))} onChange={setKind} />
    <textarea readOnly={saving} ref={input} rows={5} maxLength={20000} aria-label="积累内容" placeholder="粘贴一句原话，或用【】标出句式中要替换的部分"
      value={text} onChange={e => setText(e.target.value)} />
    {!item && !seed && <label><input disabled={saving} type="checkbox" checked={split} onChange={e => setSplit(e.target.checked)} /> 每行单独保存，适合批量导入评论</label>}
    <input readOnly={saving} aria-label="使用时机" placeholder="什么时候用？可留空，例如下班晚、写开头" value={reason} onChange={e => setReason(e.target.value)} />
    <input readOnly={saving} aria-label="素材出处" placeholder="来自哪里？可留空" value={source} onChange={e => setSource(e.target.value)} />
    {pocket.failed && <p role="alert">未能保存，内容已保留，请检查长度或重试。</p>}
    <footer>{item ? <button type="button" disabled={pocket.disabled} onClick={async () => {
      if (await pocket.toggle(item.id)) close(true);
    }}>移除</button> : <small>保存到当前账号的个人积累</small>}
      <button type="button" className={s.primary} disabled={saving || !text.trim() || pocket.disabled} onClick={() => void save()}>{saving ? '正在保存…' : '保存积累'}</button></footer>
  </dialog>;
}
