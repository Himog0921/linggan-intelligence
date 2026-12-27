import { useState } from 'react';
import { ActionButton } from '../../shared/ActionButton';
import { FindField } from '../../shared/FindField';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { SelectField } from '../../shared/SelectField';
import { ViewSwitch } from '../../shared/ViewSwitch';
import { clearFilters, clearGroups, featured, groupChanges, groupKeys, groups, isSaved, label, shiftDay, sortOptions, tabs, values, viewOf, type Changes } from './model';
import s from './Discovery.module.css';

export function Filters({ params, update }: { params: URLSearchParams; update: (changes: Changes) => void }) {
  const [open, setOpen] = useState(false);
  const [dates, setDates] = useState(false);
  const view = viewOf(params);
  const to = shiftDay(params.get('to'), -1);
  const active = groupKeys.flatMap(key => values(params, key).map(value => ({
    title: label(groups[key].labels, value), change: groupChanges(params, key, value), key: key + value,
  })));
  const q = params.get('q');
  const from = params.get('from');
  if (params.has('method_ref')) active.push({ title: '同一表达方法', change: { method_ref: null }, key: 'method_ref' });
  if (q) active.push({ title: '搜索“' + q + '”', change: { q: null }, key: 'q' });
  if (from || to) active.push({ title: (from || '不限') + ' 至 ' + (to || '不限'), change: { from: null, to: null }, key: 'time' });
  return <>
    <div className={s.controls}>
    <div className={s.views}>
      <ViewSwitch label="浏览范围" value={view} options={tabs}
        onChange={next => {
          const selected = next === 'all' ? [] : groupKeys.filter(key => groups[key].own !== (next === 'team'));
          update({ ...Object.fromEntries(selected.map(key => [key, null])), view: next,
            sort: params.get('sort') && Object.hasOwn(sortOptions(new URLSearchParams({ view: next })), params.get('sort')!)
              ? params.get('sort') : null, ...(next === 'team' ? { method_ref: null } : {}) });
        }} />
      {!isSaved(params) && <div className={s.samples} role="group" aria-label="精选范围">
        <button type="button" aria-pressed={featured(params)} onClick={() => update({ ...clearGroups, featured: null })}>只看精选</button>
        <button type="button" aria-pressed={!featured(params)} onClick={() => update({ featured: 'false' })}>看全部样本</button>
      </div>}
    </div>
    <div className={s.tools}>
      <FindField label="搜索标题、等级或借法" placeholder="搜索标题、等级或借法" value={q ?? ''} onCommit={q => update({ q })} contextKey={view}
        trigger="debounce_250" maxLength={200} shortcut className={s.search}/>
      <ActionButton className={s.period} variant={dates ? 'ink' : 'outline'} aria-expanded={dates} aria-controls="discovery-dates"
        onClick={() => setDates(!dates)}><IntelligenceIcon name="daily" size={16}/>发现时段</ActionButton>
      <div className={s.order}><SelectField label="排序依据" value={params.get('sort') || 'event'}
        options={Object.entries(sortOptions(params)).map(([value, label]) => ({ value, label: label + ' ↓' }))}
        onChange={sort => update({ sort })} iconChevron /></div>
      <ActionButton aria-expanded={open} aria-controls="discovery-filters" variant={open ? 'ink' : 'outline'} onClick={() => setOpen(!open)}>
        <IntelligenceIcon name="filter" size={16}/>筛选{active.length > 0 && ' ' + active.length}
      </ActionButton>
    </div>
    </div>
    {dates && <div id="discovery-dates" className={s.dates} role="group" aria-label="发现时段">
      <span>北京时间，含首尾两天</span>
      <label>开始日期<input type="date" value={from ?? ''} max={to}
        onChange={event => update({ from: event.target.value })}/></label>
      <label>结束日期<input type="date" value={to} min={from ?? ''}
        onChange={event => update({ to: shiftDay(event.target.value, 1) })}/></label>
      <ActionButton variant="quiet" onClick={() => setDates(false)}>收起时段</ActionButton>
    </div>}
    <section id="discovery-filters" aria-label="筛选条件" className={s.filters} hidden={!open}>
      {groupKeys.map(key => {
        const group = groups[key];
        if (view !== 'all' && group.own !== (view === 'team')) return null;
        return <div className={s.filterRow} key={key} role="group" aria-label={group.title}>
          <strong>{group.title}</strong>
          {Object.entries(group.labels).map(([value, title]) => <button type="button" key={value}
            aria-pressed={values(params, key).includes(value)} onClick={() => update(groupChanges(params, key, value))}>{title}</button>)}
        </div>;
      })}
      <ActionButton size="compact" onClick={() => setOpen(false)}>收起筛选</ActionButton>
    </section>
    {active.length > 0 && <div className={s.active} role="group" aria-label="已选条件">
      {active.map(item => <button type="button" aria-label={'移除' + item.title} key={item.key} onClick={() => update(item.change)}>
        {item.title} <IntelligenceIcon name="close" size={14}/></button>)}
      <ActionButton variant="quiet" onClick={() => update(clearFilters)}>清空条件</ActionButton>
    </div>}
  </>;
}
