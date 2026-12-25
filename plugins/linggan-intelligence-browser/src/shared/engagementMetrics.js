import { notePublicCommentCount } from '../db/recordNormalization.js';
import { parseObservedCount } from './utils.js';

/**
 * Pure factual engagement ratio helpers.
 * Strictly preserves unknown / unmeasured values as `null` — never coerces
 * missing metrics or zero denominators into 0%.
 */
export function computeEngagementRatios(note = {}) {
  const likes = parseObservedCount(note?.likes);
  const collects = parseObservedCount(note?.collects);
  const comments = parseObservedCount(notePublicCommentCount(note));

  const collectToLikeRatio = likes !== null && likes > 0 && collects !== null
    ? collects / likes
    : null;
  const commentToLikeRatio = likes !== null && likes > 0 && comments !== null
    ? comments / likes
    : null;

  return {
    likes,
    collects,
    comments,
    collectToLikeRatio,
    commentToLikeRatio,
  };
}

export function formatRatioPercent(ratio) {
  if (ratio === null || ratio === undefined || !Number.isFinite(Number(ratio))) return '—';
  const pct = Number(ratio) * 100;
  if (pct >= 100) return `${Math.round(pct)}%`;
  return `${pct.toFixed(1)}%`;
}

export function isHighCollectRatio(note = {}, { minLikes = 20, minRatio = 0.5 } = {}) {
  const { likes, collectToLikeRatio } = computeEngagementRatios(note);
  return likes !== null && likes >= minLikes && collectToLikeRatio !== null && collectToLikeRatio >= minRatio;
}

export function isHighCommentRatio(note = {}, { minLikes = 20, minRatio = 0.08 } = {}) {
  const { likes, commentToLikeRatio } = computeEngagementRatios(note);
  return likes !== null && likes >= minLikes && commentToLikeRatio !== null && commentToLikeRatio >= minRatio;
}

export function isCommentsComplete(note = {}) {
  const obs = note?.commentObservation;
  if (!obs || typeof obs !== 'object') return false;
  if (obs.partial) return false;
  const gaps = Array.isArray(obs.replyGaps)
    ? obs.replyGaps.filter((g) => (g.expected ?? 0) > (g.observed ?? 0))
    : [];
  if (gaps.length > 0) return false;
  return Number(obs.uniqueCollectedCount || 0) > 0;
}

export function compareByNullableDesc(aVal, bVal) {
  const aOk = aVal !== null && aVal !== undefined && Number.isFinite(Number(aVal));
  const bOk = bVal !== null && bVal !== undefined && Number.isFinite(Number(bVal));
  if (!aOk && !bOk) return 0;
  if (!aOk) return 1;
  if (!bOk) return -1;
  return Number(bVal) - Number(aVal);
}
