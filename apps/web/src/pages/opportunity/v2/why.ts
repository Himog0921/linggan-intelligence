import type {
  CorrectionReason,
  FallbackSourceKind,
  OpportunityKind,
  PickCard,
  Rules,
  TopicSourceKind,
  WhyFacts,
} from './types';

export const sourceKindLabels: Record<TopicSourceKind, string> = {
  own_hit: '我方爆款复用',
  external_hit: '外部爆款改编',
  comment_problem: '评论需求',
  manual_seed: '人工加塞',
};

export const sourceKindShortLabels: Record<FallbackSourceKind, string> = {
  own_hit: '我方爆款',
  external_hit: '外部爆款',
  comment_problem: '评论需求',
};

export const sourceKindTones: Record<TopicSourceKind, string | undefined> = {
  own_hit: 'success',
  external_hit: 'info',
  comment_problem: undefined,
  manual_seed: 'warning',
};

export function cardSourceKind(card: PickCard): TopicSourceKind {
  return card.sourceKind ?? 'comment_problem';
}

export function cardSourceRef(card: PickCard): string {
  return card.sourceRef ?? card.problemRef;
}

export function metaNumber(meta: Record<string, unknown> | null | undefined, key: string): number | null {
  if (!meta) return null;
  const value = meta[key];
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

export function metaString(meta: Record<string, unknown> | null | undefined, key: string): string | null {
  if (!meta) return null;
  const value = meta[key];
  return typeof value === 'string' && value.trim().length > 0 ? value.trim() : null;
}

export function metaBool(meta: Record<string, unknown> | null | undefined, key: string): boolean {
  return Boolean(meta && meta[key] === true);
}

export function formatPercent(value: number | null): string {
  return value === null ? '—' : `${value.toFixed(1)}%`;
}

export function formatRatioPercent(value: number | null): string {
  return value === null ? '—' : `${(value * 100).toFixed(1)}%`;
}

export function safeHttpUrl(value: string | null): string | null {
  if (!value) return null;
  try {
    const parsed = new URL(value);
    return parsed.protocol === 'http:' || parsed.protocol === 'https:' ? parsed.href : null;
  } catch {
    return null;
  }
}

export function formatClaimOwners(card: PickCard): string | null {
  const names = card.owners && card.owners.length > 0
    ? card.owners.map(item => item.displayName)
    : card.owner ? [card.owner.displayName] : [];
  if (!names.length) return null;
  if (names.length <= 3) return names.join('、');
  return `${names.slice(0, 2).join('、')} 等 ${names.length} 人`;
}

export const opportunityKinds: Record<OpportunityKind, string> = {
  unanswered: '无人回答', weakly_answered: '回答不够好', external_hit_adaptable: '外部爆款可改编', own_hit_reusable: '我方爆款可复用',
};

export const correctionReasons: Record<CorrectionReason, string> = {
  wrong_merge: '问题归并错了', not_target_audience: '不是目标人群', angle_unfit: '角度不合适', recently_done: '近期做过类似选题', other: '其他',
};

const numberFormat = new Intl.NumberFormat('zh-CN');
export function readout(value: number | null): string {
  return value === null ? '—' : numberFormat.format(value);
}

function gapLines(gap: WhyFacts['gap'], rules: Rules) {
  const externalSize = readout(gap.externalCount);
  const externalTop = readout(gap.externalTopLikes);
  const externalLine = readout(rules.externalHitLikes);
  const ownLine = readout(rules.ownHitReads);
  const notDone = gap.ownCount === 0 ? '，我方没做过' : '';
  if (gap.kind === 'own_hit_reusable' && rules.ownHitReads === null) {
    return { short: '我方内容可复用', full: `我方最高阅读 ${readout(gap.ownTopReads)}，入选门槛未记录` };
  }
  if ((gap.kind === 'weakly_answered' || gap.kind === 'external_hit_adaptable') && rules.externalHitLikes === null) {
    return { short: opportunityKinds[gap.kind], full: `外部最高 ${externalTop} 赞，入选门槛未记录` };
  }
  switch (gap.kind) {
    case 'unanswered':
      return { short: '没人回答过', full: '已采集作品里没有回答这个问题的内容' };
    case 'weakly_answered':
      return { short: `现有回答未过 ${externalLine} 赞`, full: `外部 ${externalSize} 篇回答，最高 ${externalTop} 赞，未过 ${externalLine} 赞爆款线` };
    case 'external_hit_adaptable':
      return { short: `外部已过 ${externalLine} 赞${notDone}`, full: `外部 ${externalSize} 篇回答，最高 ${externalTop} 赞，已过 ${externalLine} 赞爆款线${notDone}` };
    case 'own_hit_reusable':
      return { short: `我方已过 ${ownLine} 阅读，可再做`, full: `我方发过 ${readout(gap.ownCount)} 篇，最高阅读 ${readout(gap.ownTopReads)}，已过 ${ownLine} 阅读爆款线` };
    case null:
      return { short: '已有内容尚未判断', full: '已有内容尚未判断' };
  }
}

export function whyBackfill(backfill: WhyFacts['backfill']): string | null {
  if (backfill === null) return null;
  const reason = backfill.cause === 'guardrail_blocked' ? '草稿被内容护栏拦下'
    : backfill.reason === null ? '被标记选错' : `被标记选错（${correctionReasons[backfill.reason]}）`;
  return `替换第 ${readout(backfill.replacedRank)} 名「${backfill.replacedProblem}」，原因：${reason}`;
}

function rankPhrase(rank: WhyFacts['rank']) {
  return rank.position === null ? '排名 —' : `排第 ${readout(rank.position)} 名`;
}

/** 卡片理由只说缺口；排名由卡片编号表达，递补由徽标和替换说明表达。 */
export function whyShort(facts: WhyFacts, rules: Rules, card?: PickCard): string {
  const source = card?.sourceKind ?? 'comment_problem';
  const meta = card?.sourceMeta;
  if (source === 'own_hit') {
    const lens = meta && typeof meta.lens === 'object' && meta.lens !== null ? (meta.lens as Record<string, unknown>) : null;
    const lensSummary = [lens?.situation, lens?.offer].filter((v): v is string => typeof v === 'string' && v.trim().length > 0).join(' · ');
    if (lensSummary) return `复用结构：${lensSummary}`;
    if (rules.ownHitReads === null) return facts.gap.ownTopReads === null ? '我方内容可复用' : `入选时浏览 ${readout(facts.gap.ownTopReads)}，可拆解复用`;
    return `入选时我方浏览达到 ${readout(rules.ownHitReads)}，可拆解复用`;
  }
  if (source === 'external_hit') {
    const summary = metaString(meta, 'understandingSummary');
    if (summary) return summary;
    const ratio = metaNumber(meta, 'commentToLikeRatio');
    if (ratio !== null && ratio >= 0.15) return `高讨论密度（评赞比 ${formatRatioPercent(ratio)}），适合改编`;
    if (rules.externalHitLikes === null) return facts.gap.externalTopLikes === null ? '外部内容可改编' : `入选时获赞 ${readout(facts.gap.externalTopLikes)}，适合改编`;
    return `入选时外部作品达到 ${readout(rules.externalHitLikes)} 赞，适合改编`;
  }
  if (source === 'manual_seed') {
    const angle = metaString(meta, 'angle');
    const note = metaString(meta, 'note');
    return angle ?? note ?? '运营人工加塞选题';
  }
  return gapLines(facts.gap, rules).short;
}

export function whyFull(facts: WhyFacts, rules: Rules) {
  const gap = gapLines(facts.gap, rules).full;
  const angles = facts.feasible.anglesPending ? '角度校验未接入' : `${readout(facts.feasible.validAngles)} 个角度通过引文校验`;
  const draft = { passed: '草稿已通过内容护栏', blocked: '草稿被内容护栏拦下', not_generated: '草稿尚未生成' }[facts.feasible.draft];
  return {
    demand: `近 ${rules.recentWindowDays} 天新增 ${readout(facts.demand.recentNew)} 人，累计 ${readout(facts.demand.total)} 人`,
    gap: facts.gap.kind === null ? gap : `${opportunityKinds[facts.gap.kind]}：${gap}`,
    feasible: `${angles}；${draft}`,
    rank: `${rankPhrase(facts.rank)}${facts.rank.inQueue ? '，在候补中' : ''}，配额 ${readout(facts.rank.quota)} 个`,
    rankRule: `按近 ${rules.recentWindowDays} 天新增提及人数排序，相同时比累计提及人数`,
    backfill: whyBackfill(facts.backfill),
  };
}
