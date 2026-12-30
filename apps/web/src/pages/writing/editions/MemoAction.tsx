import { useRef, useState } from 'react';
import { ActionButton } from '../../../shared/ActionButton';
import type { Plan } from '../api';
import { WritingDialog } from '../WritingDialogs';
import styles from '../Writing.module.css';
import { key, readLocal } from './editions';

export function MemoAction({ plan, onSaved }: { plan: Plan; onSaved?: (value: string) => void }) {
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

  return <>
    <ActionButton size="compact" variant="quiet" onClick={() => {
      setValue(readLocal(name, '')); setMessage('');
    }}>置顶评论备忘</ActionButton>
    {value !== null && <WritingDialog title="置顶评论备忘" onClose={() => setValue(null)}>
      <p>仅保存在本机浏览器，随本篇的图文包单独交付。不会写入正文或自动发布。</p>
      <label className={styles.formField}>备忘内容
        <textarea ref={field} rows={5} value={value} placeholder="想邀请读者聊些什么？"
          onChange={event => { setValue(event.target.value); setMessage(''); }} />
      </label>
      <div className={styles.actions}>
        <ActionButton size="compact" disabled={!value.trim()} onClick={() => void copy()}>复制备忘</ActionButton>
        <ActionButton size="compact" variant="quiet" disabled={!value} onClick={() => { setValue(''); setMessage('保存后清空本篇备忘。'); }}>清空</ActionButton>
        <ActionButton variant="primary" onClick={save}>保存备忘</ActionButton>
      </div>
      {message && <p role="status">{message}</p>}
    </WritingDialog>}
  </>;
}
