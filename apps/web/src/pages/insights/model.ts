import { formatCountBoundary } from '../../shared/formatting';
import type { Note, WorkSummary } from './api';

export const external = {
  viral_allround: '爆款全能', high_discussion: '平台高评', high_save_utility: '高藏干货', like_breakout: '点赞突围',
  regular_sample: '普通样本', hook_induced: '诱发互动', data_pending: '数据待补',
};
export const performance = {
  read_qualified: '阅读达标', high_engage_potential: '高互动潜质', regular_perf: '普通表现', immature: '未满七天', data_pending: '数据待补',
};
export const covers = { cover_excellent: '封面优秀', cover_pass: '封面及格', cover_weak: '封面偏弱', ctr_pending: '点击待补' };
export const diagnoses = { read_hit_weak_cover: '阅读达标·建议换封', excellent_cover_retest: '优封·建议复测', dual_benchmark: '双优·周会可看' };
export const hooks = {
  UNCHECKED_LOW_SAMPLE: '样本不足', CHECKED_HOOK_INDUCED: '样本出现明显诱发',
  CHECKED_CLEAN: '当前样本未见明显诱发', NOT_APPLICABLE: '不适用',
};
export const states = {
  scheduled: '已安排', blocked: '等待条件', queued: '已进采集', running: '采集中', satisfied: '本轮达标',
  exhausted: '当前可见已遍历', partial: '部分完成', retry_wait: '等待重试', failed: '采集失败', cancelled: '已取消',
};
export const events = { first_seen: '首次看到', qualified: '首次达标', requalified: '重新达标' };
export const tabs = [
  { key: 'all', label: '全部发现' }, { key: 'peers', label: '同行作品' },
  { key: 'team', label: '团队表现' }, { key: 'cross', label: '跨行业灵感' },
] as const;
export function label(map: Record<string, string>, code: string | null | undefined, empty = '待核') {
  return code && Object.hasOwn(map, code) ? map[code] : empty;
}
export function quantity(value: string | null | undefined, exact = false) {
  if (value == null) return '待补';
  if (!Number.isSafeInteger(Number(value))) return BigInt(value).toLocaleString('en-US');
  const result = formatCountBoundary(Number(value));
  return exact ? result.exact : result.display;
}
export function pct(value: number | null) {
  return value === null ? '待补' : (value / 100).toFixed(2) + '%';
}
export function maturity(note: Note) {
  if (note.maturity === 'date_pending') return '日期待核';
  if (note.maturity === 'mature') return '已到期';
  if (note.early) return '提前达标';
  return note.days == null ? '未满七天' : '还差 ' + note.days + ' 天';
}

export const groups = {
  external_tier: { title: '外部主类', labels: external, own: false },
  hook_check_state: { title: '评论抽检', labels: hooks, own: false },
  own_perf_tier: { title: '阅读表现', labels: performance, own: true },
  cover_ctr_tier: { title: '封面点击', labels: covers, own: true },
  diagnosis: { title: '复盘建议', labels: diagnoses, own: true },
};
export type Group = keyof typeof groups;
export const groupKeys = Object.keys(groups) as Group[];
export type Changes = Record<string, string | null>;
export function values(params: URLSearchParams, key: string) {
  return params.get(key)?.split(',').filter(Boolean) ?? [];
}
export function groupChanges(params: URLSearchParams, key: Group, value: string): Changes {
  const selected = new Set(values(params, key));
  if (selected.has(value)) selected.delete(value);
  else selected.add(value);
  const change: Changes = { [key]: [...selected].join(','), featured: 'false' };
  for (const other of groupKeys) if (groups[other].own !== groups[key].own) change[other] = null;
  return change;
}
export const clearGroups = Object.fromEntries(groupKeys.map(k => [k, null]));
export const clearFilters = { ...clearGroups, q: null, from: null, to: null, sort: null, method_ref: null };
export const viewOf = (params: URLSearchParams) => tabs.find(tab => tab.key === params.get('view'))?.key ?? 'all';
export const isSaved = (params: URLSearchParams) => params.get('bookmarked') === 'true';
export function featured(params: URLSearchParams) {
  return !params.has('method_ref') && !isSaved(params) && params.get('featured') !== 'false' && !groupKeys.some(key => params.has(key));
}
const baseSort = { event: '发现时间', published: '发布时间' };
export function sortOptions(params: URLSearchParams) {
  switch (viewOf(params)) {
    case 'all': return baseSort;
    case 'team': return { ...baseSort, view_count: '阅读量', cover_ctr_bps: '封面点击率' };
    default: return { ...baseSort, like_count: '点赞数', collect_count: '收藏数', comment_count: '平台评论数' };
  }
}
export function queryOf(params: URLSearchParams, domain: string) {
  const view = viewOf(params);
  const query = new URLSearchParams({
    domain_ref: domain, scope: view === 'peers' || view === 'team' || (view === 'all' && isSaved(params)) ? 'current' : 'authorized',
    source_kind: view === 'team' ? 'own_publication' : view === 'all' ? 'all' : 'external_material',
    featured: String(featured(params)), sort: params.get('sort') || 'event',
  });
  if (view === 'cross') query.set('cross_industry', 'true');
  if (isSaved(params)) query.set('bookmarked', 'true');
  for (const key of ['q', 'from', 'to', 'method_ref', ...groupKeys]) {
    const value = params.get(key);
    if (value) query.set(key, value);
  }
  return query.toString();
}
// User selects the last included Shanghai calendar day. The wire range ends at the next midnight.
export function shiftDay(date: string | null, delta: number) {
  if (!date || !/^\d{4}-\d{2}-\d{2}$/.test(date)) return '';
  const time = Date.parse(date + 'T00:00:00Z');
  return Number.isFinite(time) ? new Date(time + delta * 86_400_000).toISOString().slice(0, 10) : '';
}

export function reason(code: string) {
  return label({
    low_sample: '高评样本不足', expand: '扩大抽检样本', growth: '评论有增长', probe: '核查未知总评',
    visible_gap: '仍有可见评论待采', unknown_total: '总评未知', inspection: '历史抽检', refresh: '定期复查',
    operator_retry: '管理员重试', blocked: '等待条件', scheduled: '已安排', retry_wait: '等待重试',
    selected_collection_run: '当前只允许指定任务', collection_governance_disabled: '采集开关未开启',
    authorization_missing: '缺少自动采集授权', station_busy: '工位忙碌', comment_run_budget: '本轮预算不足',
    execution_scope_lost: '执行范围已失效', external_scope_lost: '外部用途已失效', operator_stopped: '管理员已停止',
    target_reached: '达到新增目标', visible_traversal_complete: '当前可见范围已遍历', inflight_finished: '在途任务结束',
    access_restricted: '访问受限', discussion_partial: '仅取得部分讨论',
  }, code, '详情请核对采集任务（' + code + '）');
}

export const researchBlockTitles = {
  conclusion: '一句话判断', construction: '原作如何展开', readers: '读者补充', expression: '表达可以借什么',
};

export const borrowKinds = { title: '标题', cover: '封面', cover_title: '图题', opening: '开头', structure: '结构',
  wording: '措辞', ending: '结尾', construction: '结构', expression: '表达' };

export function borrowPreview(summary: WorkSummary | null | undefined) {
  const preview = summary?.studyPreview;
  return summary?.identity === 'external' && (summary.allowedUse === 'content' || summary.allowedUse === 'expression_only')
    && preview?.state === 'available' && preview.shortAction?.trim() && preview.fragment && preview.revision
    && preview.proofCount !== null && preview.proofCount > 0
    ? { ...preview, shortAction: preview.shortAction, fragment: preview.fragment, revision: preview.revision } : null;
}
