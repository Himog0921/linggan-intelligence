import { useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { ActionButton } from '../../../shared/ActionButton';
import { InlineNotice } from '../../../shared/InlineNotice';
import {
  createV2ManualSeed,
  opportunityV2ErrorMessage,
  readV2ManualSeeds,
  retryV2CandidateRefresh,
  saveV2Policy,
  withdrawV2ManualSeed,
} from './api';
import type { FallbackSourceKind, TopicPoolPolicy } from './types';
import { sourceKindShortLabels } from './why';
import styles from './OpportunityV2.module.css';

export type AdminPanelMode = 'none' | 'manual_seed' | 'policy';

const fallbackPresets: Array<{ label: string; order: [FallbackSourceKind, FallbackSourceKind, FallbackSourceKind] }> = [
  { label: '外部爆款 → 评论需求 → 我方爆款', order: ['external_hit', 'comment_problem', 'own_hit'] },
  { label: '评论需求 → 外部爆款 → 我方爆款', order: ['comment_problem', 'external_hit', 'own_hit'] },
  { label: '我方爆款 → 外部爆款 → 评论需求', order: ['own_hit', 'external_hit', 'comment_problem'] },
];

type AdminReceipt = { message: string; refresh: string | null };

function SavedNotice({ domain, receipt }: { domain: string; receipt: AdminReceipt }) {
  const client = useQueryClient();
  const retry = useMutation({
    mutationFn: () => retryV2CandidateRefresh(domain),
    retry: false,
    onSuccess: () => client.invalidateQueries({ queryKey: ['opportunity', 'v2', 'week', domain] }),
  });
  const state = retry.data ?? receipt.refresh;
  const refreshed = state === 'updated' || state === 'unchanged';
  return <>
    <InlineNotice>{receipt.message}</InlineNotice>
    {refreshed ? (retry.isSuccess ? <InlineNotice>候选池已刷新。</InlineNotice> : null)
      : <InlineNotice tone="warning" action={
        <ActionButton type="button" size="compact" variant="outline" disabled={retry.isPending} onClick={() => retry.mutate()}>
          {retry.isPending ? '正在刷新…' : '重试刷新候选池'}
        </ActionButton>
      }>
        {retry.isError ? '候选池刷新仍未确认' : state === 'failed' ? '候选池刷新失败' : '候选池刷新结果未知'}，无需重复提交。
      </InlineNotice>}
  </>;
}

function ManualSeedPanel({ domain, currentWeek, onClose }: { domain: string; currentWeek: string; onClose: () => void }) {
  const client = useQueryClient();
  const [title, setTitle] = useState('');
  const [angle, setAngle] = useState('');
  const [referenceUrl, setReferenceUrl] = useState('');
  const [priorityWeek, setPriorityWeek] = useState(currentWeek);
  const [note, setNote] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<AdminReceipt | null>(null);

  const seeds = useQuery({
    queryKey: ['opportunity', 'v2', 'manual-seeds', domain],
    queryFn: ({ signal }) => readV2ManualSeeds(domain, signal),
    retry: false,
  });

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!title.trim()) {
      setError('请填写选题标题。');
      return;
    }
    setBusy(true);
    setError(null);
    setSuccess(null);
    try {
      const { placement, refresh } = await createV2ManualSeed(domain, {
        title: title.trim(),
        angle: angle.trim() || null,
        referenceUrl: referenceUrl.trim() || null,
        priorityWeek: priorityWeek.trim() || null,
        note: note.trim() || null,
      });
      setTitle('');
      setAngle('');
      setReferenceUrl('');
      setNote('');
      const message = placement === 'extra_seat' ? '已补入本周名单，本周名额增加 1 个。'
        : placement === 'current_week' ? '已补入本周名单，使用已有空位。'
        : '已加入人工加塞候选池。';
      setSuccess({ message, refresh });
      await Promise.all([
        client.invalidateQueries({ queryKey: ['opportunity', 'v2', 'manual-seeds', domain] }),
        client.invalidateQueries({ queryKey: ['opportunity', 'v2', 'week', domain] }),
      ]);
    } catch (err) {
      setError(opportunityV2ErrorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  async function withdraw(seedRef: string) {
    setBusy(true);
    setError(null);
    setSuccess(null);
    try {
      const refresh = await withdrawV2ManualSeed(domain, seedRef, '管理员手动撤回');
      setSuccess({ message: '已撤回该条人工加塞。', refresh });
      await Promise.all([
        client.invalidateQueries({ queryKey: ['opportunity', 'v2', 'manual-seeds', domain] }),
        client.invalidateQueries({ queryKey: ['opportunity', 'v2', 'week', domain] }),
      ]);
    } catch (err) {
      setError(opportunityV2ErrorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  const activeItems = (seeds.data ?? []).filter(item => !item.withdrawn);

  return <section className={styles.adminPanel} aria-label="人工加塞管理">
    <div className={styles.adminPanelHead}>
      <h2>人工加塞选题</h2>
      <ActionButton size="compact" variant="quiet" onClick={onClose}>收起</ActionButton>
    </div>
    {error ? <InlineNotice tone="error">{error}</InlineNotice> : null}
    {success ? <SavedNotice domain={domain} receipt={success} /> : null}
    <form className={styles.adminForm} onSubmit={e => void submit(e)}>
      <label className={styles.adminField}>
        <span>选题标题 *</span>
        <input type="text" value={title} onChange={e => setTitle(e.target.value)} maxLength={200} placeholder="例如：考前一周 ADHD 如何稳住复习节奏" required />
      </label>
      <label className={styles.adminField}>
        <span>切入角度</span>
        <input type="text" value={angle} onChange={e => setAngle(e.target.value)} maxLength={500} placeholder="可选：给运营的切入方向建议" />
      </label>
      <div className={styles.adminGrid}>
        <label className={styles.adminField}>
          <span>优先周次（周一日期，留空参与下一轮周选）</span>
          <input type="text" value={priorityWeek} onChange={e => setPriorityWeek(e.target.value)} placeholder="YYYY-MM-DD" />
          <small>指定本周且名单已生成时，优先使用空位。满额时仅本周增加 1 个名额，保留原题。</small>
        </label>
        <label className={styles.adminField}>
          <span>参考链接</span>
          <input type="url" value={referenceUrl} onChange={e => setReferenceUrl(e.target.value)} maxLength={2048} placeholder="https://..." />
        </label>
      </div>
      <label className={styles.adminField}>
        <span>备注说明</span>
        <input type="text" value={note} onChange={e => setNote(e.target.value)} maxLength={1000} placeholder="可选：运营周会背景说明" />
      </label>
      <div className={styles.row}>
        <ActionButton type="submit" size="compact" variant="ink" disabled={busy}>{busy ? '提交中…' : '加入人工加塞'}</ActionButton>
      </div>
    </form>
    <div className={styles.adminList}>
      <h3>当前生效的人工加塞（{seeds.data ? activeItems.length : '—'}）</h3>
      {seeds.isPending ? <p className={styles.tableNote}>正在读取人工加塞列表…</p>
        : seeds.isError ? <p className={styles.tableNote}>{opportunityV2ErrorMessage(seeds.error)}</p>
        : !activeItems.length ? <p className={styles.tableNote}>暂无生效中的人工加塞。</p>
        : <ul className={styles.events}>
            {activeItems.map(item => <li key={item.seedRef}>
              <strong>{item.title}</strong>
              {item.priorityWeek ? ` · 优先周次 ${item.priorityWeek}` : ' · 未指定周次'}
              {item.angle ? ` · ${item.angle}` : ''}
              {' '}
              <ActionButton size="compact" variant="quiet" disabled={busy} onClick={() => void withdraw(item.seedRef)}>撤回</ActionButton>
            </li>)}
          </ul>}
    </div>
  </section>;
}

function PolicyPanel({ domain, initialPolicy, onClose }: { domain: string; initialPolicy: TopicPoolPolicy; onClose: () => void }) {
  const client = useQueryClient();
  const [savedVersion, setSavedVersion] = useState<number | null>(null);
  const [weeklyQuota, setWeeklyQuota] = useState(String(initialPolicy.weeklyQuota));
  const [ownHitPct, setOwnHitPct] = useState(String(initialPolicy.ownHitPct));
  const [externalHitPct, setExternalHitPct] = useState(String(initialPolicy.externalHitPct));
  const [commentProblemPct, setCommentProblemPct] = useState(String(initialPolicy.commentProblemPct));
  const [ownHitMinViews, setOwnHitMinViews] = useState(String(initialPolicy.ownHitMinViews));
  const [externalHitMinLikes, setExternalHitMinLikes] = useState(String(initialPolicy.externalHitMinLikes));
  const [cooldownWeeks, setCooldownWeeks] = useState(String(initialPolicy.cooldownWeeks));
  const [fallbackKey, setFallbackKey] = useState(initialPolicy.fallbackOrder.join(','));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<AdminReceipt | null>(null);

  const pctSum = (Number(ownHitPct) || 0) + (Number(externalHitPct) || 0) + (Number(commentProblemPct) || 0);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (pctSum !== 100) {
      setError(`三桶占比之和必须等于 100%，当前为 ${pctSum}%。`);
      return;
    }
    const preset = fallbackPresets.find(p => p.order.join(',') === fallbackKey);
    const fallbackOrder: [FallbackSourceKind, FallbackSourceKind, FallbackSourceKind] =
      preset?.order ?? initialPolicy.fallbackOrder;
    setBusy(true);
    setError(null);
    setSuccess(null);
    try {
      const { policy: saved, refresh } = await saveV2Policy(domain, {
        weeklyQuota: Number(weeklyQuota),
        ownHitPct: Number(ownHitPct),
        externalHitPct: Number(externalHitPct),
        commentProblemPct: Number(commentProblemPct),
        ownHitMinViews: Number(ownHitMinViews),
        externalHitMinLikes: Number(externalHitMinLikes),
        cooldownWeeks: Number(cooldownWeeks),
        fallbackOrder,
      });
      setSavedVersion(saved.version);
      setSuccess({ message: `已保存策略 v${saved.version}，将在下次周选时使用。`, refresh });
      await client.invalidateQueries({ queryKey: ['opportunity', 'v2', 'week', domain] });
    } catch (err) {
      setError(opportunityV2ErrorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  return <section className={styles.adminPanel} aria-label="配额策略设置">
    <div className={styles.adminPanelHead}>
      <h2>选题池配额策略（当前版本 v{savedVersion ?? initialPolicy.version}）</h2>
      <ActionButton size="compact" variant="quiet" onClick={onClose}>收起</ActionButton>
    </div>
    {error ? <InlineNotice tone="error">{error}</InlineNotice> : null}
    {success ? <SavedNotice domain={domain} receipt={success} /> : null}
    <form className={styles.adminForm} onSubmit={e => void submit(e)}>
      <div className={styles.adminGrid}>
        <label className={styles.adminField}>
          <span>每周总配额（1–100）</span>
          <input type="number" min={1} max={100} value={weeklyQuota} onChange={e => setWeeklyQuota(e.target.value)} required />
        </label>
        <label className={styles.adminField}>
          <span>冷却周数（1–52）</span>
          <input type="number" min={1} max={52} value={cooldownWeeks} onChange={e => setCooldownWeeks(e.target.value)} required />
        </label>
        <label className={styles.adminField}>
          <span>我方爆款占比 %</span>
          <input type="number" min={0} max={100} value={ownHitPct} onChange={e => setOwnHitPct(e.target.value)} required />
        </label>
        <label className={styles.adminField}>
          <span>外部爆款占比 %</span>
          <input type="number" min={0} max={100} value={externalHitPct} onChange={e => setExternalHitPct(e.target.value)} required />
        </label>
        <label className={styles.adminField}>
          <span>评论需求占比 %</span>
          <input type="number" min={0} max={100} value={commentProblemPct} onChange={e => setCommentProblemPct(e.target.value)} required />
        </label>
        <label className={styles.adminField}>
          <span>我方爆款最低浏览量</span>
          <input type="number" min={0} value={ownHitMinViews} onChange={e => setOwnHitMinViews(e.target.value)} required />
        </label>
        <label className={styles.adminField}>
          <span>外部爆款最低点赞数</span>
          <input type="number" min={0} value={externalHitMinLikes} onChange={e => setExternalHitMinLikes(e.target.value)} required />
        </label>
        <label className={styles.adminField}>
          <span>桶缺口自动递补顺序</span>
          <select value={fallbackKey} onChange={e => setFallbackKey(e.target.value)}>
            {fallbackPresets.map(preset => (
              <option key={preset.order.join(',')} value={preset.order.join(',')}>{preset.label}</option>
            ))}
            {!fallbackPresets.some(p => p.order.join(',') === fallbackKey) ? (
              <option value={fallbackKey}>
                {initialPolicy.fallbackOrder.map(k => sourceKindShortLabels[k]).join(' → ')}
              </option>
            ) : null}
          </select>
        </label>
      </div>
      <p className={styles.tableNote}>当前三桶占比合计：{pctSum}%（须等于 100%）。</p>
      <div className={styles.row}>
        <ActionButton type="submit" size="compact" variant="ink" disabled={busy}>{busy ? '保存中…' : '保存新版本策略'}</ActionButton>
      </div>
    </form>
  </section>;
}

export function TopicPoolAdminPanel({ mode, domain, currentWeek, policy, onClose }: {
  mode: AdminPanelMode;
  domain: string;
  currentWeek: string;
  policy: TopicPoolPolicy;
  onClose: () => void;
}) {
  if (mode === 'manual_seed') return <ManualSeedPanel key={`${domain}:${currentWeek}`} domain={domain} currentWeek={currentWeek} onClose={onClose} />;
  if (mode === 'policy') return <PolicyPanel key={domain} domain={domain} initialPolicy={policy} onClose={onClose} />;
  return null;
}
