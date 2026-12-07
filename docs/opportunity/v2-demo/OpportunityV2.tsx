import { createContext, useContext, useEffect, useId, useReducer, useState, type Dispatch, type FormEvent, type KeyboardEvent as ReactKeyboardEvent } from 'react';
import { AppShell } from '@web/app/AppShell';
import { OpportunityStatusContext } from '@web/app/opportunityStatusContext';
import { ContextBreadcrumb } from '@web/shared/ContextBar';
import { Sidebar } from '@web/shared/Sidebar';
import { ActionButton } from '@web/shared/ActionButton';
import { InlineNotice } from '@web/shared/InlineNotice';
import { EmptyState } from '@web/shared/EmptyState';
import { SelectField } from '@web/shared/SelectField';
import { IntelligenceIcon } from '@web/shared/IntelligenceIcon';
import { ModalDialog } from '@web/corpus/ModalDialog';
import page from '@web/pages/opportunity/Opportunity.module.css';
import home from '@web/pages/opportunity/OpportunityHome.module.css';
import dialog from '@web/pages/corpus/creators/CreatorDialogs.module.css';
import v2 from './OpportunityV2.module.css';
import {
  ALL, AS_OF, BLOCKED, BLOCKED_RANK, byId, commentsOf, KIND, NOT_ELIGIBLE, OTHER_SOURCE_RATE, PAST, PICKS, QUEUE, QUOTA, RANK_RULE, REASONS, RECENT_FROM,
  STATUS, supplyOf, WEEK, WEEKS, worksOf, type Kind, type Opportunity, type Past, type Status, type Tone,
} from './data';

/* ---------- 状态：一个 reducer 承载全部用户动作，复刻时可直接对应命令接口 ---------- */
interface Correction { reason: string; note: string; published: boolean; backfill?: string }
type DemoState = 'normal' | 'empty' | 'protect' | 'updating';
interface State { corrections: Record<string, Correction>; claims: Record<string, true>; wrong: Record<string, string>; demo: DemoState; announce: string }
type Action =
  | { type: 'claim'; id: string }
  | { type: 'correct'; id: string; reason: string; note: string }
  | { type: 'undo'; id: string }
  | { type: 'markWrong'; work: string; kind: string }
  | { type: 'demo'; demo: DemoState };

const statusOf = (o: Opportunity, s: State): Status => (o.status === 'todo' && s.claims[o.id] ? 'writing' : o.status);
const isPublished = (status: Status) => status === 'published' || status === 'hit' || status === 'miss';
const usedBackfills = (s: State) => Object.values(s.corrections).flatMap(c => (c.backfill ? [c.backfill] : []));
const withdrawn = (o: Opportunity, s: State) => Boolean(s.corrections[o.id] && !s.corrections[o.id].published);

function reduce(s: State, a: Action): State {
  switch (a.type) {
    case 'claim': return { ...s, claims: { ...s.claims, [a.id]: true }, announce: `已领取「${byId.get(a.id)!.problem}」。` };
    case 'correct': {
      const o = byId.get(a.id)!;
      const published = isPublished(statusOf(o, s));
      // 自动递补：未发布的选题被标记选错时，取候补里排名最高、尚未递补的一个。
      const backfill = published ? undefined : QUEUE.find(q => !usedBackfills(s).includes(q.id))?.id;
      const next = backfill ? byId.get(backfill)! : undefined;
      return { ...s, corrections: { ...s.corrections, [a.id]: { reason: a.reason, note: a.note, published, backfill } },
        announce: published ? `已把「${o.problem}」记为选错。` : `已撤回「${o.problem}」。${next ? `第 ${next.rank} 名「${next.problem}」已递补。` : '候补已用完，本周少 1 个。'}` };
    }
    case 'undo': {
      const next = { ...s.corrections }; delete next[a.id];
      return { ...s, corrections: next, announce: `已撤销对「${byId.get(a.id)!.problem}」的纠正。` };
    }
    case 'markWrong': return { ...s, wrong: { ...s.wrong, [a.work]: a.kind }, announce: `已标记「${a.work}」${a.kind}。` };
    case 'demo': return { ...s, demo: a.demo, announce: '' };
  }
}
const Store = createContext<[State, Dispatch<Action>]>(null!);
const useStore = () => useContext(Store);

/* ---------- 小部件 ---------- */
const n = (value: number) => value.toLocaleString('zh-CN');
const Num = ({ children }: { children: string | number }) => <span className={page.metricValue}>{typeof children === 'number' ? n(children) : children}</span>;
const Badge = ({ tone, children }: { tone?: Tone; children: string }) => <span className={v2.badge} data-tone={tone}>{children}</span>;
const pad = (rank: number) => String(rank).padStart(2, '0');

/** 有人工纠正触发的递补时，给出被替换的选题与原因。 */
function replacedBy(o: Opportunity, s: State): string | undefined {
  const hit = Object.entries(s.corrections).find(([, c]) => c.backfill === o.id);
  if (hit) { const from = byId.get(hit[0])!; return `替换第 ${from.rank} 名「${from.problem}」，原因：被标记选错（${hit[1].reason}）`; }
  return o.backfillFor ? `替换第 ${BLOCKED_RANK} 名「${BLOCKED.problem}」，原因：草稿被内容护栏拦下` : undefined;
}
const isBackfill = (o: Opportunity, s: State) => Boolean(o.backfillFor) || usedBackfills(s).includes(o.id);

/**
 * 「为什么选它」统一定义：每个机会按同一顺序、同一句式，由数据生成，不写自由文字。
 * 需求（近 30 天新增与累计）→ 缺口（机会类型的判定依据）→ 可做（角度与护栏）→ 排名（统一排序规则）；递补时另加一行。
 */
function gapLine(o: Opportunity): string {
  const sup = supplyOf(o);
  switch (o.kind) {
    case 'none': return '已采集作品里没有回答这个问题的内容';
    case 'weak': return `外部 ${sup.extCount} 篇回答，最高 ${n(sup.extTop ?? 0)} 赞，未过 200 赞爆款线`;
    case 'ext': return `外部 ${sup.extCount} 篇回答，最高 ${n(sup.extTop ?? 0)} 赞，已过 200 赞爆款线，我方没做过`;
    case 'ours': return `我方发过 ${sup.oursCount} 篇，最高${sup.oursTop ?? '阅读未知'}，已过 5,000 阅读爆款线`;
  }
}
function reasons(o: Opportunity, s: State, inQueue: boolean): [string, string][] {
  const rows: [string, string][] = [
    ['需求', `近 30 天新增 ${o.recent} 人，累计 ${o.total} 人`],
    ['缺口', `${KIND[o.kind]}：${gapLine(o)}`],
    ['可做', inQueue ? `${o.angles.length} 个角度通过引文校验；草稿尚未生成` : `${o.angles.length} 个角度通过引文校验；草稿已通过内容护栏`],
    ['排名', inQueue ? `第 ${o.rank} 名，在候补中（配额 ${QUOTA} 个）` : `第 ${o.rank} 名，配额 ${QUOTA} 个`],
  ];
  const swap = replacedBy(o, s);
  return swap ? [...rows, ['递补', swap]] : rows;
}
/** 卡片上的短版：只给读数之外的结论（缺口判定 + 排名），数字已在卡片读数里。 */
const VERDICT: Record<Kind, string> = { none: '没人回答过', weak: '现有回答都没过 200 赞', ext: '外部已过 200 赞，我方没做过', ours: '我方做过且过 5,000 阅读，可再做' };
const reasonShort = (o: Opportunity, s: State) => `${VERDICT[o.kind]}；排第 ${o.rank} 名${replacedBy(o, s) ? '，递补入选' : ''}`;

/* ---------- 纠正对话框（S1：表单模态，Esc 关闭，焦点回到触发按钮） ---------- */
function CorrectDialog({ o, onClose }: { o: Opportunity; onClose: () => void }) {
  const [s, dispatch] = useStore();
  const titleId = useId();
  const published = isPublished(statusOf(o, s));
  const [reason, setReason] = useState(REASONS[0][0]);
  const [note, setNote] = useState('');
  const next = published ? undefined : QUEUE.find(q => !usedBackfills(s).includes(q.id));
  function submit(event: FormEvent) {
    event.preventDefault();
    dispatch({ type: 'correct', id: o.id, reason, note: note.trim() });
    onClose();
  }
  return <ModalDialog labelledBy={titleId} className={`${dialog.dialog} ${v2.dialog}`} onClose={onClose}>
    <form className={dialog.form} onSubmit={submit}>
      <header className={dialog.head}>
        <div><small>第 {o.rank} 名 · {o.problem}</small><h2 id={titleId}>{published ? '记为选错' : '标记选错'}</h2></div>
        <button type="button" className={dialog.textButton} aria-label="关闭对话框" onClick={onClose}><IntelligenceIcon name="close" size={16} />关闭</button>
      </header>
      <div className={dialog.body}>
        <p className={dialog.help}>{published
          ? '这篇笔记已经发布，不会撤回，也不递补。这条记录只用于调整选题规则。'
          : next ? `草稿会撤回，候补第 1 位「${next.problem}」自动递补。` : '草稿会撤回。候补已用完，本周会少 1 个。'}</p>
        <fieldset className={dialog.roles}>
          <legend>选错的原因</legend>
          {REASONS.map(([label, effect], index) => <label key={label}>
            <input type="radio" name="reason" value={label} checked={reason === label} onChange={() => setReason(label)} data-initial-focus={index === 0 ? '' : undefined} />
            <b>{label}</b><small>{effect}</small>
          </label>)}
        </fieldset>
        {reason === '其他' ? <label>说明<input value={note} onChange={event => setNote(event.target.value)} required placeholder="写一句为什么选错" /></label> : null}
      </div>
      <footer className={dialog.foot}>
        <span className={dialog.spacer} />
        <button type="button" onClick={onClose}>取消</button>
        <ActionButton type="submit" variant="primary">{published ? '记为选错' : '撤回并递补'}</ActionButton>
      </footer>
    </form>
  </ModalDialog>;
}

const WRONG = ['其实没回答这个问题', '回答类型判错了'];
function WrongDialog({ title, onClose }: { title: string; onClose: () => void }) {
  const [, dispatch] = useStore();
  const titleId = useId();
  const [kind, setKind] = useState(WRONG[0]);
  return <ModalDialog labelledBy={titleId} className={`${dialog.dialog} ${v2.dialog}`} onClose={onClose}>
    <form className={dialog.form} onSubmit={event => { event.preventDefault(); dispatch({ type: 'markWrong', work: title, kind }); onClose(); }}>
      <header className={dialog.head}>
        <div><small>外部回答 · {title}</small><h2 id={titleId}>标记判错</h2></div>
        <button type="button" className={dialog.textButton} aria-label="关闭对话框" onClick={onClose}><IntelligenceIcon name="close" size={16} />关闭</button>
      </header>
      <div className={dialog.body}>
        <p className={dialog.help}>只影响下周一的选题，不重算本周已入选的结果。</p>
        <fieldset className={dialog.roles}>
          <legend>哪里判错了</legend>
          {WRONG.map((label, index) => <label key={label}><input type="radio" name="wrong" checked={kind === label} onChange={() => setKind(label)} data-initial-focus={index === 0 ? '' : undefined} /><b>{label}</b></label>)}
        </fieldset>
      </div>
      <footer className={dialog.foot}><span className={dialog.spacer} /><button type="button" onClick={onClose}>取消</button><ActionButton type="submit" variant="primary">标记判错</ActionButton></footer>
    </form>
  </ModalDialog>;
}

/* ---------- 首页：紧凑卡片（P04 卡片外框与整卡入口，内容压成五行） ---------- */
function Card({ o, onCorrect }: { o: Opportunity; onCorrect: (o: Opportunity) => void }) {
  const [s, dispatch] = useStore();
  const fix = s.corrections[o.id];
  const status = statusOf(o, s);
  const off = withdrawn(o, s);
  const next = fix?.backfill ? byId.get(fix.backfill) : undefined;
  const nextClaimed = fix?.backfill ? Boolean(s.claims[fix.backfill]) : false;
  const owner = s.claims[o.id] ? '你' : o.owner;
  return <li><article className={`${home.card} ${v2.card} ${off ? v2.off : ''}`} aria-labelledby={`t-${o.id}`}>
    <div className={v2.cardHead}>
      <span className={home.identifier} title={`本周排名第 ${o.rank}`}>{pad(o.rank)}</span>
      <span className={v2.kind}>{KIND[o.kind]}</span>
      <span className={v2.tags}>{isBackfill(o, s) ? <Badge tone="warning">递补</Badge> : null}{off ? <Badge tone="warning">已撤回</Badge> : <Badge tone={STATUS[status][1]}>{STATUS[status][0]}</Badge>}</span>
    </div>
    <h3 className={v2.cardTitle} id={`t-${o.id}`}><a className={home.cardLink} href={`#${o.id}`}>{o.problem}</a></h3>
    <p className={v2.cardNums}><span><b>{o.total}</b>累计提及</span><span><b>+{o.recent}</b>近 30 天</span></p>
    <p className={v2.cardWhy}>{reasonShort(o, s)}</p>
    {fix ? <div className={v2.cardActions}>
      <InlineNotice tone="warning" action={fix.published || !nextClaimed ? <ActionButton variant="quiet" onClick={() => dispatch({ type: 'undo', id: o.id })}>撤销</ActionButton> : undefined}>
        {fix.published ? `已记为选错：${fix.reason}。笔记不撤回。`
          : `已撤回：${fix.reason}。${next ? `第 ${next.rank} 名已递补${nextClaimed ? '并被领取，不能撤销' : '；撤销后它退回候补'}。` : '候补已用完，本周少 1 个。'}`}
      </InlineNotice></div>
      : <div className={v2.cardActions}>
        <span className={v2.owner}>{owner ? `${owner}${o.reads ? ` · 阅读 ${o.reads}` : ''}` : '待领取'}</span>
        <span className={v2.row}>
          {status === 'todo' ? <ActionButton variant="ink" onClick={() => dispatch({ type: 'claim', id: o.id })}>领取</ActionButton> : null}
          {status === 'writing' ? <ActionButton variant="outline">打开草稿</ActionButton> : null}
          <ActionButton variant="quiet" onClick={() => onCorrect(o)}>{isPublished(status) ? '记为选错' : '标记选错'}</ActionButton>
        </span>
      </div>}
  </article></li>;
}

/* ---------- 首页：近 4 周表现，收成页头右侧一行，展开看每周 ---------- */
function usePerf() {
  const [s] = useStore();
  // 演示「自动保护已触发」时换一组低于其他来源的示例命中数，读数与提示一致。
  const weeks = s.demo === 'protect' ? WEEKS.map((w, i) => ({ ...w, hit: [1, 1, 2, 1][i] })) : WEEKS;
  const published = weeks.reduce((sum, w) => sum + w.published, 0);
  const hits = weeks.reduce((sum, w) => sum + w.hit, 0);
  const total = weeks.reduce((sum, w) => sum + w.picked, 0);
  return { weeks, published, hits, total, rate: Math.round(hits / published * 100), protect: s.demo === 'protect' };
}

function PerfSummary({ open, onToggle }: { open: boolean; onToggle: () => void }) {
  const p = usePerf();
  return <p className={v2.pulse}>
    <span>近 4 周命中率 <b>{p.rate}%</b>（{p.hits} / {p.published} 篇）</span>
    <span>其他来源 <b>{OTHER_SOURCE_RATE}%</b></span>
    <span>自动保护 {p.protect ? <Badge tone="danger">已触发</Badge> : <Badge tone="success">未触发</Badge>}</span>
    <button type="button" className={v2.textToggle} aria-expanded={open} aria-controls="perf-weeks" onClick={onToggle}>{open ? '收起每周' : '每周明细'}</button>
  </p>;
}

function PerfWeeks() {
  const p = usePerf();
  return <section id="perf-weeks" className={v2.perfWeeks} aria-label="近 4 周每周表现">
    <ul className={v2.weeks}>{p.weeks.map(w => <li key={w.key}>
      <span>{w.label}</span>
      <span className={v2.rail} role="img" aria-label={`${w.label}：入选 ${w.picked} 个，发布 ${w.published} 篇，命中 ${w.hit} 篇`}>
        <i className={v2.hit} style={{ width: `${w.hit / w.picked * 100}%` }} /><i className={v2.miss} style={{ width: `${(w.published - w.hit) / w.picked * 100}%` }} />
      </span>
      <Num>{`${w.hit} / ${w.published}`}</Num>
    </li>)}</ul>
    <div className={v2.legend}>
      <span><i className={v2.hit} />命中 <b>{p.hits}</b></span>
      <span><i className={v2.miss} />未命中 <b>{p.published - p.hits}</b></span>
      <span><i className={v2.unpub} />撤回未发布 <b>{p.total - p.published}</b></span>
      <span>每周入选 {QUOTA} 个，阅读 ≥ 5,000 记为命中</span>
    </div>
  </section>;
}

/* ---------- 首页：本周 ---------- */
function weekList(s: State) {
  const used = usedBackfills(s);
  const list = [...PICKS, ...QUEUE.filter(q => used.includes(q.id))].sort((a, b) => a.rank - b.rank);
  return { used, list, active: list.filter(o => !withdrawn(o, s)), left: QUEUE.filter(q => !used.includes(q.id)) };
}

function WeekResult({ kind }: { kind: 'all' | Kind }) {
  const [s] = useStore();
  const { used, list, active } = weekList(s);
  const quota = s.demo === 'protect' ? 2 : QUOTA;
  const shown = list.filter(o => kind === 'all' || o.kind === kind);
  return <p className={v2.result} aria-live="polite">
    <span>{WEEK.range}</span>
    <span>有效入选 <b>{Math.min(active.length, quota)} / {quota}</b></span>
    <span>已领取 <b>{active.filter(o => statusOf(o, s) !== 'todo').length}</b></span>
    <span>已发布 <b>{active.filter(o => isPublished(statusOf(o, s))).length}</b></span>
    <span>递补 <b>{list.filter(o => o.backfillFor).length + used.length}</b></span>
    {kind === 'all' ? null : <span>当前显示 <b>{shown.length}</b> 个</span>}
  </p>;
}

function ThisWeek({ kind }: { kind: 'all' | Kind }) {
  const [s] = useStore();
  const [correcting, setCorrecting] = useState<Opportunity | null>(null);
  const { list, left } = weekList(s);
  const shown = list.filter(o => kind === 'all' || o.kind === kind);
  if (s.demo === 'empty') return <EmptyState kind="no_material" title="本周没有机会入选。">本周没有通过资格检查的已核验问题：评论研究这周没有发布新问题，已有问题都在冷却期内。这不代表评论区没有新的讨论。</EmptyState>;
  return <>
    {shown.length ? <ul className={v2.cards} aria-label="本周入选">{shown.map(o => <Card key={o.id} o={o} onCorrect={setCorrecting} />)}</ul>
      : <EmptyState title={`本周没有「${kind === 'all' ? '' : KIND[kind]}」的入选。`}>换一个机会类型，或选择“全部机会类型”。</EmptyState>}
    <details className={home.silent}><summary>没有入选的问题：候补 {left.length} 个，不符合资格 {NOT_ELIGIBLE.length} 个</summary>
      <table className={v2.table}><thead><tr><th className={v2.num}>排名</th><th>问题</th><th>状态</th><th className={v2.num}>累计提及</th></tr></thead>
        <tbody>
          {left.map((q, i) => <tr key={q.id}><td className={v2.num}>{q.rank}</td><td><a href={`#${q.id}`}>{q.problem}</a></td><td>{i === 0 ? '候补第 1 位，下次有人标记选错或护栏拦截时自动递补' : `候补第 ${i + 1} 位`}</td><td className={v2.num}>{q.total} 人</td></tr>)}
          {left.length === 0 ? <tr><td /><td colSpan={3}>候补已用完。再有选错，本周会少于配额。</td></tr> : null}
          {NOT_ELIGIBLE.map(([problem, why, total]) => <tr key={problem}><td className={v2.num}>—</td><td>{problem}</td><td>{why}</td><td className={v2.num}>{total} 人</td></tr>)}
        </tbody></table>
    </details>
    {correcting ? <CorrectDialog key={correcting.id} o={correcting} onClose={() => setCorrecting(null)} /> : null}
  </>;
}

function PastWeek({ week }: { week: keyof typeof PAST }) {
  const data = PAST[week];
  const result = (r: Past) => r[3] === 'hit' ? <Badge tone="success">命中</Badge> : r[3] === 'miss' ? <Badge>未命中</Badge> : <Badge tone="warning">已撤回，未发布</Badge>;
  return <div className={v2.scroll}><table className={v2.table}><thead><tr><th>问题</th><th>机会类型</th><th>负责运营</th><th>结果</th><th className={v2.num}>阅读</th></tr></thead>
    <tbody>{data.rows.map(r => <tr key={r[0]}><td>{r[0]}</td><td>{KIND[r[1]]}</td><td>{r[2]}</td><td>{result(r)}</td><td className={v2.num}>{r[4]}</td></tr>)}</tbody></table></div>;
}

function Home() {
  const [s, dispatch] = useStore();
  const [week, setWeek] = useState<'now' | keyof typeof PAST>('now');
  const [kind, setKind] = useState<'all' | Kind>('all');
  const [weeksOpen, setWeeksOpen] = useState(false);
  const notes = [
    `第 ${BLOCKED_RANK} 名「${BLOCKED.problem}」的草稿被内容护栏拦下（逐字引用了评论原文），已撤回，候补第 1 位自动递补。`,
    ...Object.entries(s.corrections).map(([id, c]) => { const o = byId.get(id)!; return `第 ${o.rank} 名「${o.problem}」${c.published ? '被记为选错' : '被标记选错，已递补'}（${c.reason}）。`; }),
  ];
  const past = week === 'now' ? null : PAST[week];
  return <div className={`${home.page} ${v2.homePage}`}>
    <header className={v2.head}>
      <div><h1>机会首页</h1><p>每周一自动选题，选错可以纠正，名额自动递补。下次选题：{WEEK.next} · 数据截至 {AS_OF}</p></div>
      <PerfSummary open={weeksOpen} onToggle={() => setWeeksOpen(!weeksOpen)} />
    </header>
    {weeksOpen ? <PerfWeeks /> : null}

    {s.demo === 'updating' ? <InlineNotice>部分机会的数据正在更新，数字可能稍后变化。</InlineNotice> : null}
    {s.demo === 'protect' ? <InlineNotice tone="error">自动保护已触发：近 4 周机会卡选题的命中率低于其他来源，本周配额从 8 个降到 2 个。命中率回升后自动恢复。</InlineNotice>
      : notes.length && week === 'now' ? <ul className={v2.events} aria-label="本周已自动处理">{notes.map(t => <li key={t}><Badge tone="warning">已自动处理</Badge><span>{t}</span></li>)}</ul> : null}

    <div className={v2.toolbar} role="group" aria-label="机会筛选">
      <div className={v2.field}><SelectField label="周次" value={week} onChange={setWeek} compact options={[{ value: 'now', label: `本周 · ${WEEK.label}` }, ...(['w48', 'w47', 'w46', 'w45'] as const).map(k => ({ value: k, label: `第 ${k.slice(1)} 周` }))]} /></div>
      {week === 'now' ? <div className={v2.field}><SelectField label="机会类型" value={kind} onChange={setKind} compact options={[{ value: 'all', label: '全部机会类型' }, ...(Object.keys(KIND) as Kind[]).map(key => ({ value: key, label: KIND[key] }))]} /></div> : null}
      {past ? <p className={v2.result}><span>{past.range}</span><span>入选 <b>{past.rows.length}</b></span><span>已发布 <b>{past.rows.filter(r => r[3] !== 'void').length}</b></span><span>命中 <b>{past.rows.filter(r => r[3] === 'hit').length}</b></span></p>
        : s.demo === 'empty' ? null : <WeekResult kind={kind} />}
    </div>

    {week === 'now' ? <ThisWeek kind={kind} /> : <PastWeek week={week} />}

    <p className={v2.limitation}>提及人数反映讨论热度，不等于问题对用户的重要性；评论只代表愿意留言的人，且每篇作品只采集平台排序靠前的部分评论。</p>

    <aside className={v2.demo} aria-label="演示控制">
      <span>演示控制，不进入正式产品 · 页面数据为示例，不是真实评论</span>
      <SelectField label="演示页面状态" value={s.demo} onChange={demo => dispatch({ type: 'demo', demo })} compact options={[{ value: 'normal', label: '正常' }, { value: 'empty', label: '本周没有入选' }, { value: 'protect', label: '自动保护已触发' }, { value: 'updating', label: '数据更新中' }]} />
    </aside>
  </div>;
}

/* ---------- 详情：左侧读数 + 分区列表，右侧决策栏 ---------- */
type Tab = 'comments' | 'works' | 'existing' | 'history';
const PAGE_SIZE = 10;
const ANSWER_TONE: Record<string, Tone> = { 直接回答: 'success', 部分回答: 'info', 没有回答: undefined, 尚未判断: 'unknown' };

function Pager({ start, count, total, onPage }: { start: number; count: number; total: number; onPage: (delta: number) => void }) {
  if (total <= PAGE_SIZE) return null;
  return <div className={v2.pager}><span>第 {start + 1}–{start + count} 条，共 {total} 条</span>
    <span className={v2.row}><ActionButton variant="outline" disabled={start === 0} onClick={() => onPage(-1)}>上一页</ActionButton><ActionButton variant="outline" disabled={start + count >= total} onClick={() => onPage(1)}>下一页</ActionButton></span></div>;
}

function CommentsPanel({ o, range, setRange }: { o: Opportunity; range: 'all' | 'recent'; setRange: (r: 'all' | 'recent') => void }) {
  const [sort, setSort] = useState<'likes' | 'date'>('likes');
  const [start, setStart] = useState(0);
  const all = commentsOf(o).filter(c => range === 'all' || c.date >= RECENT_FROM);
  const rows = [...all].sort((x, y) => sort === 'likes' ? (y.likes ?? -1) - (x.likes ?? -1) : y.date.localeCompare(x.date));
  const visible = rows.slice(start, start + PAGE_SIZE);
  return <>
    <div className={v2.panelTools}>
      <div className={v2.field}><SelectField label="评论范围" value={range} onChange={r => { setRange(r); setStart(0); }} compact options={[{ value: 'all', label: '全部评论' }, { value: 'recent', label: '近 30 天' }]} /></div>
      <div className={v2.field}><SelectField label="排序" value={sort} onChange={v => { setSort(v); setStart(0); }} compact options={[{ value: 'likes', label: '点赞最多' }, { value: 'date', label: '最新' }]} /></div>
      <p className={v2.result}><span>{range === 'all' ? `累计 ${o.total} 人提及` : `近 30 天新增 ${o.recent} 人提及`}</span><span>示例列出 <b>{rows.length}</b> 条评论</span></p>
    </div>
    {rows.length ? <div className={v2.scroll}><table className={v2.table}>
      <thead><tr><th>原声</th><th className={v2.num}>点赞</th><th>评论时间</th><th>所在作品</th><th><span className="v7-sr-only">操作</span></th></tr></thead>
      <tbody>{visible.map((c, i) => <tr key={start + i}>
        <td className={c.text === null ? v2.tomb : v2.quote}>{c.text ?? '来源已撤回：原文不再展示，保留引用记录'}</td>
        <td className={v2.num}>{c.text === null ? '—' : c.likes === null ? <span title="点赞数未取得，不是 0">未知</span> : n(c.likes)}</td>
        <td className={v2.nowrap}><span className={page.metricValue}>{c.date}</span></td>
        <td>{c.work}</td>
        <td className={v2.nowrap}>{c.text === null ? null : <a href="#">查看原评论</a>}</td>
      </tr>)}</tbody></table></div>
      : <EmptyState title="近 30 天没有新的提及。">切换到“全部评论”查看累计的原声。</EmptyState>}
    <Pager start={start} count={visible.length} total={rows.length} onPage={d => setStart(start + d * PAGE_SIZE)} />
  </>;
}

function WorksPanel({ o }: { o: Opportunity }) {
  const rows = worksOf(o);
  return <>
    <div className={v2.panelTools}><p className={v2.result}><span>共 <b>{o.works}</b> 篇作品的评论区提到这个问题</span><span>示例列出 <b>{rows.length}</b> 篇，按本问题提及人数排序</span></p></div>
    <div className={v2.scroll}><table className={v2.table}>
      <thead><tr><th>作品</th><th>作者</th><th className={v2.num}>作品点赞</th><th className={v2.num}>本问题提及</th><th>是否回答了这个问题</th><th><span className="v7-sr-only">操作</span></th></tr></thead>
      <tbody>{[...rows].sort((x, y) => y.mentioners - x.mentioners).map(w => <tr key={w.title}>
        <td>{w.title}</td><td>{w.author}</td>
        <td className={v2.num}>{w.likes === null ? <span title="点赞数未取得，不是 0">未知</span> : n(w.likes)}</td>
        <td className={v2.num}>{w.mentioners} 人</td>
        <td><Badge tone={ANSWER_TONE[w.answer]}>{w.answer}</Badge></td>
        <td className={v2.nowrap}><a href="#">打开作品</a></td>
      </tr>)}</tbody></table></div>
  </>;
}

function ExistingPanel({ o, onWrong }: { o: Opportunity; onWrong: (title: string) => void }) {
  const [s] = useStore();
  const sup = supplyOf(o);
  return <>
    <div className={v2.panelTools}><p className={v2.result}><span>外部回答 <b>{sup.extCount}</b> 篇</span><span>我方相关笔记 <b>{sup.oursCount}</b> 篇</span><span>{gapLine(o)}</span></p></div>
    <h3 className={v2.subhead}>外部回答{o.external.length < sup.extCount ? <span className={v2.tabCount}>　示例列出 {o.external.length} / {sup.extCount} 篇，按点赞排序</span> : null}</h3>
    {o.external.length ? <div className={v2.scroll}><table className={v2.table}>
      <thead><tr><th>作品与回答片段</th><th>作者</th><th className={v2.num}>点赞</th><th>判断</th><th><span className="v7-sr-only">操作</span></th></tr></thead>
      <tbody>{o.external.map(w => <tr key={w.title}>
        <td><strong>{w.title}</strong><span className={v2.quoteLine}>“{w.quote}”</span></td>
        <td>{w.author}</td><td className={v2.num}>{n(w.likes)}</td>
        <td><Badge tone={w.match === '直接回答' ? 'success' : 'info'}>{w.match}</Badge><span className={v2.by}>{w.source === 'ai' ? 'AI 判断' : '人工确认'}</span></td>
        <td className={v2.nowrap}>{s.wrong[w.title] ? <span className={v2.by}>已标记：{s.wrong[w.title]}，下周一生效</span> : <ActionButton variant="quiet" onClick={() => onWrong(w.title)}>判错了</ActionButton>}</td>
      </tr>)}</tbody></table></div>
      : <p className={page.notice}>已采集的作品里，没有找到正面回答这个问题的内容。</p>}
    <h3 className={v2.subhead}>我方相关笔记</h3>
    {o.ours.length ? <div className={v2.scroll}><table className={v2.table}><thead><tr><th>笔记</th><th>发布周次</th><th className={v2.num}>阅读</th></tr></thead>
      <tbody>{o.ours.map(w => <tr key={w.title}><td>{w.title}</td><td>{w.week}</td><td className={v2.num}>{w.reads.replace('阅读 ', '')}</td></tr>)}</tbody></table></div>
      : <p className={page.notice}>我方还没有发过相关笔记。</p>}
  </>;
}

function Detail({ o }: { o: Opportunity }) {
  const [s, dispatch] = useStore();
  const ids = useId();
  const [tab, setTab] = useState<Tab>('comments');
  const [range, setRange] = useState<'all' | 'recent'>('all');
  const [correcting, setCorrecting] = useState(false);
  const [judging, setJudging] = useState<string | null>(null);
  const fix = s.corrections[o.id];
  const status = statusOf(o, s);
  const inQueue = QUEUE.includes(o) && !usedBackfills(s).includes(o.id);
  const sup = supplyOf(o);
  const tabs: [Tab, string, string][] = [['comments', '评论', `${o.total} 人`], ['works', '涉及作品', `${o.works}`], ['existing', '已有内容', `${sup.extCount + sup.oursCount}`], ['history', '历史', `${o.history.length}`]];
  const go = (next: Tab, nextRange?: 'all' | 'recent') => {
    setTab(next); if (nextRange) setRange(nextRange);
    requestAnimationFrame(() => document.getElementById(`${ids}-tab-${next}`)?.focus());
  };
  const onTabKey = (event: ReactKeyboardEvent) => {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const i = tabs.findIndex(t => t[0] === tab);
    const j = event.key === 'Home' ? 0 : event.key === 'End' ? tabs.length - 1 : (i + (event.key === 'ArrowRight' ? 1 : -1) + tabs.length) % tabs.length;
    go(tabs[j][0]);
  };
  return <>
    <a className={v2.back} href="#">← 返回机会首页</a>
    <header className={v2.detailHead}><h1>{o.problem}</h1>
      <div className={v2.tags}>
        <Badge>{KIND[o.kind]}</Badge>
        {isBackfill(o, s) ? <Badge tone="warning">递补</Badge> : null}
        {inQueue ? <Badge tone="unknown">候补</Badge> : withdrawn(o, s) ? <Badge tone="warning">已撤回</Badge> : <Badge tone={STATUS[status][1]}>{STATUS[status][0]}</Badge>}
        <span className={v2.sample}>{inQueue ? '在候补中' : `${WEEK.label}，${WEEK.picked} 入选`} · 数据截至 {AS_OF}</span>
      </div>
    </header>

    <div className={v2.detail}>
      <div className={v2.mainCol}>
        <div className={v2.readouts} role="group" aria-label="关键读数，点击查看明细">
          <button type="button" aria-controls={`${ids}-panel`} onClick={() => go('comments', 'all')}><strong>{o.total}</strong><span>累计提及人数</span><em>查看</em></button>
          <button type="button" aria-controls={`${ids}-panel`} onClick={() => go('comments', 'recent')}><strong>+{o.recent}</strong><span>近 30 天新增</span><em>查看</em></button>
          <button type="button" aria-controls={`${ids}-panel`} onClick={() => go('works')}><strong>{o.works}</strong><span>涉及作品</span><em>查看</em></button>
          <button type="button" aria-controls={`${ids}-panel`} onClick={() => go('existing')}><strong>{sup.extCount}</strong><span>外部回答</span><em>查看</em></button>
        </div>

        <div className={v2.tabs} role="tablist" aria-label="机会详情分区" onKeyDown={onTabKey}>
          {tabs.map(([key, label, count]) => <button key={key} id={`${ids}-tab-${key}`} type="button" role="tab" aria-selected={tab === key} aria-controls={`${ids}-panel`} tabIndex={tab === key ? 0 : -1} onClick={() => go(key)}>
            {label}<span className={v2.tabCount}>{count}</span></button>)}
        </div>
        <section id={`${ids}-panel`} role="tabpanel" aria-labelledby={`${ids}-tab-${tab}`} className={v2.panel}>
          {tab === 'comments' ? <CommentsPanel key={range} o={o} range={range} setRange={setRange} />
            : tab === 'works' ? <WorksPanel o={o} />
            : tab === 'existing' ? <ExistingPanel o={o} onWrong={setJudging} />
            : o.history.length ? <div className={v2.scroll}><table className={v2.table}><thead><tr><th>周次</th><th>选题</th><th>结果</th></tr></thead><tbody>{o.history.map(row => <tr key={row[0]}><td>{row[0]}</td><td>{row[1]}</td><td>{row[2]}</td></tr>)}</tbody></table></div>
            : <EmptyState title="这个问题第一次入选。">还没有转过选题，也没有被纠正过。</EmptyState>}
        </section>
      </div>

      <aside className={v2.decision} aria-label="选题决策">
        <section className={v2.railHead} aria-label="状态与操作">
          <p className={v2.railStatus}>
            <Badge tone={inQueue ? 'unknown' : withdrawn(o, s) ? 'warning' : STATUS[status][1]}>{inQueue ? '候补' : withdrawn(o, s) ? '已撤回' : STATUS[status][0]}</Badge>
            <span>{s.claims[o.id] ? '你负责' : o.owner ? `${o.owner}负责` : '待领取'}{o.reads ? ` · 当前阅读 ${o.reads}` : ''}</span>
          </p>
          {fix ? <InlineNotice tone="warning" action={<ActionButton variant="quiet" onClick={() => dispatch({ type: 'undo', id: o.id })}>撤销</ActionButton>}>{fix.published ? `已记为选错：${fix.reason}。笔记不撤回。` : `已撤回：${fix.reason}。名额已自动递补。`}</InlineNotice>
            : inQueue ? null : <div className={v2.row}>
              {status === 'todo' ? <ActionButton variant="ink" onClick={() => dispatch({ type: 'claim', id: o.id })}>领取</ActionButton> : null}
              {status === 'writing' ? <ActionButton variant="outline">打开草稿</ActionButton> : null}
              <ActionButton variant="quiet" onClick={() => setCorrecting(true)}>{isPublished(status) ? '记为选错' : '标记选错'}</ActionButton>
            </div>}
        </section>
        <section className={v2.railBlock} aria-labelledby={`${ids}-why`}>
          <h2 id={`${ids}-why`}>为什么选它</h2>
          <dl className={v2.reasons}>{reasons(o, s, inQueue).map(([k, v]) => {
            const cut = k === '缺口' ? v.indexOf('：') : -1;
            return <div key={k}><dt>{k}</dt><dd>
              {cut > 0 ? <><strong>{v.slice(0, cut)}</strong>{v.slice(cut + 1)}</> : v}
              {k === '排名' ? <small>排序规则：{RANK_RULE}</small> : null}
            </dd></div>;
          })}</dl>
        </section>
        <section className={v2.railBlock} aria-labelledby={`${ids}-angles`}>
          <h2 id={`${ids}-angles`}>选定角度</h2>
          <ol className={v2.angles}>{o.angles.map((angle, i) => <li key={angle.title}>
            {i === 0 && !inQueue ? <Badge tone="info">草稿采用</Badge> : null}
            <strong>{angle.title}</strong>
            <span>{angle.why}</span>
            <q>{angle.cite}</q>
          </li>)}</ol>
        </section>
      </aside>
    </div>

    <details className={v2.fold}><summary>数字怎么算</summary>
      <p>提及人数按评论者去重，只统计已核验问题下的有效评论；近 30 天从 {RECENT_FROM} 起按评论时间计算。</p>
      <p>已有内容只覆盖已采集的作品。爆款线：外部作品点赞 ≥ 200，我方笔记阅读 ≥ 5,000。</p>
      <p>每篇作品只采集平台排序靠前的部分评论，评论只代表愿意留言的人。列表里不显示评论者身份。</p>
    </details>
    {correcting ? <CorrectDialog o={o} onClose={() => setCorrecting(false)} /> : null}
    {judging ? <WrongDialog key={judging} title={judging} onClose={() => setJudging(null)} /> : null}
  </>;
}

/* ---------- 外壳 ---------- */
export function OpportunityV2() {
  const [hash, setHash] = useState(() => location.hash.slice(1));
  const store = useReducer(reduce, { corrections: {}, claims: {}, wrong: {}, demo: 'normal', announce: '' });
  useEffect(() => {
    const onHash = () => { setHash(location.hash.slice(1)); document.querySelector('main')?.scrollTo(0, 0); };
    addEventListener('hashchange', onHash);
    return () => removeEventListener('hashchange', onHash);
  }, []);
  const selected = ALL.find(o => o.id === hash);
  useEffect(() => { document.title = `${selected ? '机会卡' : '机会首页'} · Linggan Intelligence`; }, [selected]);
  const crumb = <ContextBreadcrumb items={[<a className={page.breadcrumbLink} key="home" href="#">洞察</a>, selected ? '机会卡' : '机会首页']} />;
  return <OpportunityStatusContext.Provider value={{ state: 'enabled', retry: () => {} }}>
    <Store.Provider value={store}>
      <AppShell active="opportunity" boundaryLabel="本机服务状态" contextBar={{ breadcrumb: crumb, meta: 'ADHD' }}>
        <div className="v7-shell">
          <Sidebar aria-label="洞察导航" eyebrow="INSIGHT / NAV" title="洞察工作区" foot="观察领域 · ADHD" items={[{ id: 'home', label: '机会首页', index: '01', icon: 'overview', href: '#' }]} activeId="home" />
          <main className={selected ? `${page.main} ${v2.reading}` : page.main}>
            {selected ? <Detail key={selected.id} o={selected} /> : <Home />}
            <p className="v7-sr-only" role="status" aria-live="polite">{store[0].announce}</p>
          </main>
        </div>
      </AppShell>
    </Store.Provider>
  </OpportunityStatusContext.Provider>;
}
