import { useState } from 'react';
import type { Plan } from '../api';
import type { Library } from '../library/useLibrary';
import { StudioIcon as Icon } from '../StudioIcon';
import { useDeliveryChecks, type WriteTarget, type Check } from './useDeliveryChecks';
import { studioArtwork, readDeck, storeDeck } from './graphics';
import s from './Editions.module.css';

type Props = { plan: Plan; library?: Library; onAdjust: () => void; onWrite: WriteTarget };
export function CheckList({ checks, library, close }: { checks: Check[]; library?: Library; close?: () => void }) {
  return <div>{checks.map((check, i) =>
    <div key={i} className={s.check} data-ok={check.ok}>
      <Icon name={check.ok === null ? 'clock' : check.ok ? 'check' : 'x'} />
      <span>{check.text}</span>
      {check.ok === false && (check.adjust
        ? <button className={s.text} onClick={() => { close?.(); check.adjust?.(); }}>去修改</button>
        : library?.accounts.length
          ? <AccountPicker library={library} />
          : <small>{library?.workspace.isFetching ? '正在读取账号…' : '请核对账号权限'}</small>)}
    </div>)}
  </div>;
}

export function AccountPicker({ library }: { library: Library }) {
  return <select aria-label="发布账号" value={library.account?.ref ?? ''} className={s.account}
    onChange={event => library.setAccount(event.target.value)}>
    <option value="">选择账号</option>
    {library.accounts.map(account => <option key={account.ref} value={account.ref}>{account.name}</option>)}
  </select>;
}

export function Topics({ tags, onChange }: { tags: string; onChange: (tags: string) => void }) {
  return <label className={s.field + ' ' + s.topics}>发布话题
    <input className={s.control} placeholder="多个话题用空格分开" value={tags} onChange={event => onChange(event.target.value)} />
  </label>;
}

export function GraphicChecks(props: Props & { onPreview: () => void }) {
  const [deck, setDeck] = useState(() => readDeck(props.plan));
  const [failed, setFailed] = useState(false);
  const pages = studioArtwork(props.plan, deck, props.library?.account?.name);
  const checks = useDeliveryChecks({ ...props, deck, pages });
  return <section data-graphic="" className={s.studio} aria-label="交付前体检">
    <h3>交付前体检</h3>
    <CheckList checks={checks} library={props.library} />
    <Topics tags={deck.tags} onChange={tags => {
      const next = { ...deck, tags };
      setDeck(next);
      setFailed(!storeDeck(props.plan, next));
    }} />
    {failed && <p role="status">话题未能保存到本机，请先复制。</p>}
    <p className={s.hint}>核对本篇可见原话和未填的模板提示。事实与平台规范仍需人工核对。</p>
    <button className={s.primary + ' ' + s.full} onClick={props.onPreview}>进入双视角预览与交付 <Icon name="arrow" /></button>
  </section>;
}
