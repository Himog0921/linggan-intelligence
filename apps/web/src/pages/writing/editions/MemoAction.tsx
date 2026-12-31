import { useRef, useState } from 'react';
import { ActionButton } from '../../../shared/ActionButton';
import type { Plan } from '../api';
import { WritingDialog } from '../WritingDialogs';
import { key, readLocal } from './editions';
import s from './Editions.module.css';

export function MemoAction({ plan, onSaved, label }: { label?: string; plan: Plan; onSaved?: (value: string) => void }) {
  const [value, setValue] = useState<string | null>(null);
  const [message, setMessage] = useState('');
  const field = useRef<HTMLTextAreaElement>(null);
  const name = key(plan, 'memo');

  async function copy() {
    if (!value?.trim()) return;
    try {
      await navigator.clipboard.writeText(value);
      setMessage('已复制置顶评论备忘。');
    } catch {
      field.current?.focus();
      field.current?.select();
      setMessage('未能自动复制，请手动复制选中的备忘。');
    }
  }

  function save() {
    const memo = value?.trim() ? value : '';
    try {
      if (memo) localStorage.setItem(name, JSON.stringify(memo));
      else localStorage.removeItem(name);
      onSaved?.(memo);
      setValue(null);
    } catch { setMessage('未能保存到本机，请先复制备忘。'); }
  }

  function open() {
      setValue(readLocal(name, '')); setMessage('');
  }

  return <>
    {label ? <button className={s.memo} onClick={open}>{label}</button>
      : <ActionButton size="compact" variant="quiet" onClick={open}>置顶评论备忘</ActionButton>}
    {value !== null && <WritingDialog variant="v13" title="置顶评论备忘" onClose={() => setValue(null)}>
      <div className={s.memoForm}>
        <small className={s.meta}>编辑草案 · 仅存本机，与正文分开交付，不会自动发布</small>
        <textarea className={s.control} ref={field} rows={5} value={value} aria-label="备忘内容"
          onChange={event => { setValue(event.target.value); setMessage(''); }} />
        <div className={s.between}>
          <div className={s.between}>
            <button className={s.minor} disabled={!value.trim()} onClick={() => void copy()}>复制备忘</button>
            <button className={s.minor} disabled={!value} onClick={() => { setValue(''); setMessage('保存后清空本篇备忘。'); }}>清空</button>
          </div>
          <div className={s.between}>
            <button className={s.minor} onClick={() => setValue(null)}>取消</button>
            <button className={s.primary} onClick={save}>保存备忘</button>
          </div>
        </div>
      </div>
      {message && <p role="status">{message}</p>}
    </WritingDialog>}
  </>;
}
