import { useVectorQuery } from '../evidence/useVectorQuery';
import { useState } from 'react';
import { humanMoment } from '../../../shared/formatting';
import { StudioIcon } from '../StudioIcon';
import { Highlights } from './Highlights';
import { emphasis } from './motifs';
import { StageSelect } from './Comments';
import { Handle } from './WorkStory';
import { rankComments, role, usePrimarySuggestion, type RailContext } from './rail';
import type { Actions } from './Feed';
import { excludeDraftCopies, fromDraft, rankEvidence } from '../evidence/model';
import { LIBRARY_MIME, type LibraryItem } from './model';
import s from './Rail.module.css';

const modes = ['随文', '原话', '旧藏', '旧稿'] as const;
export function Dock({library, contextText, contextStage = '正文', onResearch, onInsert, onAttach, trace, marks}: Actions & RailContext & {trace?:(id:string)=>void; marks:typeof emphasis[number][]}) {
  const [mode, setMode] = useState<typeof modes[number]>('随文');
  const [collapsed, fold] = useState(false);
  const [first, change] = useState(0);
  const {items,rail} = library;
  const text = contextText || library.topic || '';
  const semantic = useVectorQuery(library, [library.title,text].filter(Boolean).join('。'));
  const voices = rankComments(items, text, rail.stage || contextStage, '随文', rail, [], semantic.scores);
  const pool = items.filter(row => !rail.omitted.includes(row.id));
  const candidates = mode === '随文' ? excludeDraftCopies(pool,library.draftLines ?? []) : pool;
  const ranked = rankEvidence(candidates, '相似', text, '', semantic.scores) as LibraryItem[];
  const ordered = [...new Set([...ranked, ...pool])];
  const mine = ordered.filter(row => row.saved);
  const relevant = ranked.filter(row => row.saved && !row.held);
  const memory = relevant[0];
  const direct = items.filter(row=>row.held && row.kind === 'reader').length;
  const context = [library.title,text].filter(Boolean).join(' ');
  const personal = pool.filter(fromDraft);
  const entries = mode === '旧稿' ? ordered.filter(row => personal.includes(row)) :
    mode === '旧藏' ? mine : mode === '原话' || !memory ? voices : [...new Set([memory,...voices])];
  const at = first < entries.length ? first : 0;
  const rows = entries.slice(at,at+3);
  usePrimarySuggestion(rail,rows[0]);
  return <div className={s.dock}>
    <div>
      {modes.filter(v => v !== '旧稿' || (library.account && personal.length)).map(label =>
        <button type="button" key={label} aria-pressed={label === mode} onClick={() => {setMode(label); change(0); fold(false);}}>
          {label}{label === '旧藏' && relevant.length ? ' ' + relevant.length : ''}
        </button>)}
      <i/><StageSelect rail={rail} stage={contextStage}/>
      {onResearch && <button className={s.quick} type="button" onClick={onResearch}>{direct ? '依据 '+direct : '选题研究'}</button>}
      <button type="button" className={s.next} aria-label="换一组" disabled={entries.length < 4}
        onClick={() => {change(at + 3 >= entries.length ? 0 : at + 3);fold(false);}}>
        <StudioIcon name="fresh" size={13}/><span>换一组</span>
      </button>
      <button type="button" aria-label={collapsed ? '展开推荐':'收起推荐'} onClick={() => fold(!collapsed)}>
        <StudioIcon name={collapsed ? 'up':'down'} size={13}/>
      </button>
    </div>
    {!collapsed && <section aria-label="随文推荐">
      {rows.map((row,index) => <div className={s.suggestion} key={row.id}>
        <button type="button" className={s.kind} data-personal={row.saved} title={row.kind === 'reader' ? '查看匹配原因和来源' : '挂到本段'} onClick={() => trace && row.kind === 'reader' ? trace(row.id) : onAttach(row)}>{row.historyKind ? '旧稿' : role(row)}</button>
        <div className={s.summary}>
          {!row.referenceOnly && <Handle item={row} insert={() => onInsert(row)}/>}
          <button type="button" onClick={() => onAttach(row)} draggable={!row.referenceOnly}
            onDragStart={e => { if (!row.referenceOnly) e.dataTransfer.setData(LIBRARY_MIME, row.id); }}>
            <span><Highlights text={row.text} context={context} marks={marks}/></span>
          </button>
        </div>
        <small title={humanMoment(row.date)}>{row.date ? humanMoment(row.date).slice(5,10).replace('-', '/') : '未知'}</small>
        <div className={s.end}>
          {!row.referenceOnly && <button type="button" aria-label={'插入第 ' + (index + 1) + ' 条'} onClick={() => onInsert(row)}><StudioIcon name="arrow" size={13}/></button>}
          <button type="button" aria-label="本稿不再推荐" onClick={() => rail.skip(row.id)}><StudioIcon name="x" size={13}/></button>
        </div>
        <aside><p><Highlights text={row.text} context={context} marks={marks}/></p>{row.title} · {humanMoment(row.date)}</aside>
      </div>)}
      {!rows.length && <small>{library.readerError || (library.readerLoading ? '正在读取原话…' : '这段暂时没有相近内容')}
        {rail.omitted.length > 0 && <button type="button" onClick={rail.restore}>恢复 {rail.omitted.length}</button>}</small>}
    </section>}
  </div>;
}
