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
  const receipt = obs?.collectionReceipt;
  if (obs?.libraryCoverageChanged) return false;
  if (receipt?.scope !== 'all_public_comments' || receipt.state !== 'complete' || obs.partial === true) return false;
  if (Array.isArray(obs.replyGaps) && obs.replyGaps.some(gap => gap.expected > gap.observed)) return false;
  const count = receipt.uniqueCollectedCount;
  if (Number.isInteger(count) && count > 0) return true;
  return count === 0 && receipt.pageCommentCount === 0
    && ['confirmed_empty', 'explicit_empty_state'].includes(receipt.stopReason);
}

export function compareByNullableDesc(aVal, bVal) {
  const aOk = aVal !== null && aVal !== undefined && Number.isFinite(Number(aVal));
  const bOk = bVal !== null && bVal !== undefined && Number.isFinite(Number(bVal));
  if (!aOk && !bOk) return 0;
  if (!aOk) return 1;
  if (!bOk) return -1;
  return Number(bVal) - Number(aVal);
}
