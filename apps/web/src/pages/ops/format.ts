import type {
  Attention,
  Insight,
  Ranking,
  TrendPoint,
  Window,
  Publication,
} from "./api";
export const missing = "—";
export function publicationBatchTitle(item: Pick<Publication, "source" | "title" | "url">) {
  if (item.title?.trim()) return item.title;
  // Show a short locator for untitled works without repeating the URL or tracking parameters.
  const normalized = safeHref(item.url);
  const url = normalized ? new URL(normalized) : null;
  const modal = url?.hostname === "www.douyin.com" ? url.searchParams.get("modal_id") : null;
  const locator = modal && /^\d{15,22}$/.test(modal) ? modal : url?.pathname.split("/").filter(Boolean).at(-1);
  const missingTitle = item.source === "imported" ? "标题未迁入" : "暂无标题";
  return locator ? `${missingTitle} · ${locator}` : missingTitle;
}
export function count(value: number | null | undefined) {
  if (value == null)
    return { text: missing, title: "没有值或未知", missing: true };
  const exact = value.toLocaleString("zh-CN");
  return {
    text:
      Math.abs(value) < 10000
        ? exact
        : `${(value / 10000).toFixed(1).replace(/\.0$/, "")}万`,
    title: Math.abs(value) < 10000 ? "" : exact,
    missing: false,
  };
}
export const number = (value: number | null | undefined) =>
  value == null ? missing : value.toLocaleString("zh-CN");
export function percent(value: number | null | undefined, digits = 1) {
  return value == null
    ? missing
    : `${value.toFixed(digits).replace(/\.0+$/, "")}%`;
}
export function safeHref(value: string) {
  try {
    const u = new URL(value);
    return ["http:", "https:"].includes(u.protocol) ? u.href : null;
  } catch {
    return null;
  }
}
export function accountProfileHref(value: string | null, platform: string) {
  const text = value?.trim();
  if (!text) return null;
  if (platform !== "douyin") return safeHref(text);

  // Imported profiles can contain the full Douyin share text.
  const tokens = text.split(/\s+/);
  if (tokens.length === 1) return safeHref(text);
  const links = tokens.filter((token) => /^https:\/\/v\.douyin\.com\/[a-z0-9_-]+\/?$/i.test(token));
  return links.length === 1 ? links[0] : null;
}
export const platformLabel: Record<string, string> = {
  xhs: "小红书",
  douyin: "抖音",
  both: "双平台",
};
export const accountStatus: Record<string, string> = {
  active: "运营中",
  violation_disabled: "违规停用",
  warming: "养号中",
  paused: "暂停",
  archived: "已归档",
};
export const sliceTitle = {
  yesterday: "昨日加微",
  week: "本周加微",
  month: "本月加微",
  custom: "当期加微",
};
export const metricLabel: Record<string, string> = {
  published: "发布",
  links_opened: "链接打开",
  followers_gained: "加微",
};
export const riskLabel: Record<string, string> = {
  high: "待复盘",
  medium: "待确认",
};
export const nextStep = {
  drop: "查看排行并复盘下降原因",
  zero_report: "确认是否漏填（切换前在工作台补）",
  pending_views: "补阅读量（切换前在工作台填）",
  owner_mismatch: "确认账号负责人和发布负责人",
};
export function delta(value: number | null | undefined) {
  return value == null
    ? { text: "环比 —", tone: "" }
    : value === 0
      ? { text: "持平上期", tone: "" }
      : {
          text: `${value > 0 ? "↑" : "↓"}${percent(Math.abs(value))}`,
          tone: value > 0 ? "up" : "down",
        };
}
export function insight(item: Insight) {
  if (item.kind === "pace") {
    if (item.pace === "achieved")
      return {
        tone: "ok",
        text: `目标已达成（完成 ${percent(item.achievedPct)}）`,
      };
    const projected =
      item.projectedPct === null ? missing : `${item.projectedPct}%`;
    if (item.pace === "behind")
      return {
        tone: "risk",
        text: `目标有缺口：按当前节奏预计完成 ${projected}`,
      };
    if (item.projectedPct !== null && item.projectedPct >= 100)
      return { tone: "ok", text: `节奏正常：按当前节奏预计完成 ${projected}` };
    return { tone: "", text: `按当前节奏预计完成 ${projected}` };
  }
  if (item.kind === "drag")
    return {
      tone: "watch",
      text: `${metricLabel[item.metric || ""] || item.metric}下滑是主因（环比 −${percent(item.deltaPct === null ? null : Math.abs(item.deltaPct))}）`,
    };
  return { tone: "risk", text: `${item.names.join("、")}需今天复盘` };
}
export function attention(item: Attention) {
  if (item.kind === "drop")
    return {
      text: `${item.operator} · ${metricLabel[item.metric || ""] || item.metric}比上期下降 ${percent(item.dropPct === null ? null : Math.abs(item.dropPct))}（${number(item.previousValue)} → ${number(item.currentValue)}）`,
      action: nextStep.drop,
    };
  if (item.kind === "zero_report")
    return {
      text: `${item.operator} · ${item.zeroMetrics.map((z) => metricLabel[z.metric] || z.metric).join("、")}本期 ${number(item.count)} 天都记的是 0（上期 ${item.zeroMetrics.map((z) => number(z.previousValue)).join("、")}）`,
      action: nextStep.zero_report,
    };
  if (item.kind === "pending_views")
    return {
      text: `${item.operator} · 待补阅读量 ${number(item.count)} 篇${item.oldestDate ? `，最早 ${item.oldestDate}` : ""}`,
      action: nextStep.pending_views,
    };
  return {
    text: `账号「${item.account}」由 ${item.accountOperator} 负责，发布人是 ${item.operator}（${number(item.count)} 条）`,
    action: nextStep.owner_mismatch,
  };
}
export function rankingStep(row: Ranking) {
  return row.riskKind === "drop"
    ? `复盘${metricLabel[row.riskMetric || ""] || ""}下降`
    : {
        zero_report: "确认是否漏填",
        pending_views: "补阅读量",
        owner_mismatch: "确认负责人",
      }[row.riskKind || ""] || "";
}
export function scale(values: (number | null)[], height: number) {
  const max = Math.max(0, ...values.filter((v): v is number => v !== null));
  return (v: number | null) =>
    v === null || max === 0 ? 0 : (v / max) * height;
}
export const span = (r: { from: string; to: string }) =>
  r.from === r.to ? r.from : `${r.from} ~ ${r.to}`;
export const blockEmptyText = (w: Window, text: string) =>
  w.covered === null ? "这段时间还没有迁入的数据" : text;
export function trendPointNote(p: TrendPoint) {
  const historical = p.coverage === "not_migrated"
    ? "还没迁入"
    : p.coverage === "partial"
      ? `按 ${p.coveredTo} 及以前计算`
      : "";
  return [historical, p.nativeFacts ? "含原生稀疏事实" : ""].filter(Boolean).join("；");
}
export function trendAccessibleLabel(
  points: TrendPoint[],
  granularity: string,
) {
  return [
    `加微与爆款长趋势，${points.length} 个${{ day: "日", week: "周", month: "月" }[granularity]}`,
    ...points
      .filter((p) => p.coverage === "partial" || p.nativeFacts)
      .map((p) => `${p.label} · ${trendPointNote(p)}`),
  ].join("；");
}

export const expiredSyncAuthorizationCode = "authorization_expired_or_revoked";
export const expiredSyncAuthorizationLabel = "授权已过期或撤销";
export const expiredSyncAuthorizationDetail = "本次同步的采集授权已过期或撤销，请联系管理员补齐授权后重新提交。";

export const visibilityGuidance = "工位未能打开原作品，本次未回写。若运营已将作品设为私密，无需重试。若作品应当公开，请检查作品权限、链接和工位登录状态，确认能打开后再同步。";

export const syncLabels: Record<Publication["sync"]["state"], string> = {
  not_requested: "未提交同步",
  not_submitted: "未进入采集链",
  queued: "等待分派",
  waiting_execution: "等待执行工位",
  awaiting_collection: "已分派，等待采集",
  collecting: "正在采集",
  package_pending_receipt: "回包等待核验",
  receipt_accepted_projection_pending: "回执合格，等待材料关联",
  receipt_lost_authority: "回执失去授权",
  receipt_accepted: "回执已接受",
  material_projected: "已关联材料",
  author_mismatch: "作者不匹配",
  detail_page_unavailable: "详情未能打开，请核对可见性",
  no_qualified_result: "未得到合格结果",
  stopped: "执行已停止",
  chain_unavailable: "状态暂不可读",
};
