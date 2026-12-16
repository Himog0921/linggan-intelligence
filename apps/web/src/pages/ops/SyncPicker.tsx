import { platformLabel } from "./format";
import type { Account } from "./api";
import { ActionButton } from "../../shared/ActionButton";
import { formatCountBoundary } from "../../shared/formatting";
import { choiceStatus, choiceTitle, unsubmitted, type Choice, type useSyncPicker } from "./syncSelection";
import styles from "./PublicationBatchDialog.module.css";

type Picker = ReturnType<typeof useSyncPicker>;

export function PickerControls({ picker: p, locked }: { picker: Picker; locked: boolean }) {
  const count = p.chosen.length;
  const all = count > 0 && count === p.eligible.length;
  return <>
    {p.options.length > 0 ? <div className={styles.controls} role="group" aria-label="按发布日期筛选">
      {p.options.map(value => <ActionButton key={value} size="compact" aria-pressed={p.range === value}
        variant={p.range === value ? "primary" : "quiet"} disabled={locked}
        onClick={() => p.switchTo(value)}>{value}</ActionButton>)}
      {p.range === "自定义" ? <>
        <label>开始日期<input type="date" value={p.start} disabled={locked} onChange={e => p.changeStart(e.target.value)} /></label>
        <label>结束日期<input type="date" value={p.end} disabled={locked} onChange={e => p.changeEnd(e.target.value)} /></label>
      </> : p.start || p.end ? <span className={styles.meta}>{p.start === p.end ? p.start : `${p.start || "不限"} 至 ${p.end || "不限"}`}</span> : null}
    </div> : null}
    <div className={styles.controls}>
      <label><input className={styles.checkbox} type="checkbox" checked={all}
        ref={el => { if (el) el.indeterminate = count > 0 && !all; }}
        disabled={locked || !p.eligible.length}
        onChange={e => p.select(e.target.checked ? p.items : [])} />
        {p.online ? "全选筛选结果" : p.range === "已勾选" ? "全选已勾选笔记" : "全选本页"}</label>
      <ActionButton size="compact" variant="quiet" disabled={locked || !p.eligible.some(unsubmitted)}
        onClick={() => p.select(p.eligible.filter(unsubmitted))}>仅选未提交</ActionButton>
      <ActionButton size="compact" variant="quiet" onClick={p.clear} disabled={locked || !count}>取消全选</ActionButton>
      <span aria-live="polite" className={styles.push}>
        {!p.invalid && !p.waiting && !p.failed ? `共 ${formatCountBoundary(p.items.length).display} 条 · 已选 ${formatCountBoundary(count).display} 条` : null}
      </span>
    </div>
  </>;
}
export function SyncIdentity({ item }: { item: Choice }) {
  const label = choiceTitle(item);
  return <div className={styles.identity}>
    <span className={styles.title} title={label}>{label}</span>
    <span className={styles.meta}>{item.accountName}{item.platform && platformLabel[item.platform] ? ` · ${platformLabel[item.platform]}` : null}</span>
  </div>;
}

export function PickerRows({ picker: p, locked, accounts, repair }: { repair?: (item: Choice) => void; picker: Picker; locked: boolean; accounts: ReadonlyMap<string, Account> }) {
  if (p.invalid) return <p role="alert">请填写起止日期，结束日期须不早于开始日期。</p>;
  if (p.waiting) return <p role="status">正在读取所有匹配的笔记…</p>;
  if (p.failed) return <p role="alert">未能读取笔记。<ActionButton onClick={() => void p.retry()}>重试</ActionButton></p>;
  if (!p.items.length) return <p role="status">{p.online ? "该范围没有可同步的作品，请调整日期或列表筛选。" : "本页没有可同步的笔记，请切换到全部结果或选择日期。"}</p>;
  return <table className={styles.table} aria-label={p.online ? "跨页发布记录" : "本页发布记录"}>
    <colgroup><col className={styles.index}/><col/><col className={styles.account}/><col className={styles.date}/></colgroup>
    <thead><tr><th className={styles.index} scope="col">选择</th><th scope="col">笔记与账号</th><th scope="col">同步状态</th><th scope="col">发布日期</th></tr></thead>
    <tbody>{p.items.map(item => <tr key={item.ref} className={p.selected.has(item.ref) ? styles.editing : undefined}>
      <td className={styles.index}><input className={styles.checkbox} type="checkbox" checked={p.selected.has(item.ref)}
        aria-label={`选择：${choiceTitle(item)}`} disabled={locked || !!item.issue} onChange={e => p.toggle(item.ref, e.target.checked)}/></td>
      <th scope="row"><SyncIdentity item={item}/></th>
      <td>{choiceStatus(item, accounts.get(item.accountRef))}
        {item.issue && repair && <ActionButton size="compact" variant="quiet" disabled={locked}
          onClick={() => repair(item)}>修改链接</ActionButton>}
      </td><td className={styles.meta}>{item.businessDate}</td>
    </tr>)}</tbody>
  </table>;
}
