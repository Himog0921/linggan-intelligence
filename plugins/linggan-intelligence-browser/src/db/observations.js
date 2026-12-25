// Local history keeps each reading independently of the latest library summary.
// These observations do not grant delivery or change the page reader's budget.
import db from './index.js';
import { normalizeXhsCommentId } from './recordNormalization.js';

const version = () => globalThis.chrome?.runtime?.getManifest?.()?.version;
const count = n => Number.isSafeInteger(n) && n >= 0 ? n : null;
const metrics = ['likes', 'collects', 'comments', 'shares'];

export function observationOrigin(input) {
  return input?.source === 'scheduled' || input?.triggerSource === 'scheduled' || input?.externalTaskId
    ? 'scheduled' : 'manual';
}

function header(kind, platform, noteId, origin, scope) {
  const key = JSON.stringify([kind, platform, noteId, origin, scope]);
  return { key, kind, platform, noteId, origin, scope };
}

// Called inside the note transaction. Detail collection may save the same record
// several times while adding media and receipts. Those are not distinct readings.
export async function recordMetrics(row) {
  if (!row.noteId || row.dataQuality === 'seed' || row.sourceTier === 'seed' || !Number.isFinite(row.collectedAt)) return;
  const values = Object.fromEntries(metrics.map(k => [k, count(row[k])]));
  if (metrics.every(k => values[k] === null)) return;
  const origin = observationOrigin(row);
  const scope = row.sourceTier || 'detail';
  const info = header('metrics', row.platform, row.noteId, origin, scope);
  const last = await db.observationHeads.get(info.key);
  if (last && row.collectedAt <= last.observedAt) return;
  const delta = Object.fromEntries(metrics.map(k => [k,
    values[k] != null && last?.values[k] != null ? values[k] - last.values[k] : null,
  ]));
  const observedAt = row.collectedAt;
  await db.observations.add({ ...info, collectorVersion:version(), observedAt, previousAt: last?.observedAt ?? null, values, delta });
  await db.observationHeads.put({ ...info, observedAt, values });
}

// Only the fields needed for the comparison cross the local library boundary.
// Relative display times, signed URLs and volatile ordering never count as edits.
export function commentSample(rows) {
  return rows.map(row => ({
    noteId: row.noteId, platform: row.platform, id: row.qualityReason === 'synthetic_comment_id' ? '' : row.commentId,
    text: String(row.text ?? '').trim() || null,
    likes: row.likeText === '赞' && row.sourceTier === 'dom' ? null : count(row.likes),
    replies: count(row.reportedReplyCount), level: row.level,
    root: row.rootCommentId || null,
  }));
}

const interrupted = new Set(['manual_stop','risk_control','access_denied','target_changed',
  'comment_page_failed','reply_page_failed','api_unobserved','collection_error','comment_collection_failed',
  'pagination_unknown','cursor_stalled','no_new_comments','no_progress']);

export function compareComments(previous, input) {
  const { platform, noteId, rows, stopReason } = input;
  const byId = new Map();
  let unknown = 0, duplicates = 0;
  for (const row of rows) {
    if ((row.noteId && row.noteId !== noteId) || (row.platform && row.platform !== platform)) {
      throw new Error('评论与观察目标不匹配');
    }
    const id = platform === 'xhs' ? normalizeXhsCommentId(row.id) : String(row.id || '').trim();
    if (!id) { unknown++; continue; }
    if (byId.has(id)) duplicates++;
    const root = platform === 'xhs' ? normalizeXhsCommentId(row.root) || null : row.root;
    byId.set(id, { ...row, id, root });
  }
  const known = new Map(previous?.known || []);
  const seen = new Set(previous?.seen || []);
  const baseline = !previous;
  const changes = { added: [], updated: [], unchanged: [], unseen: [] };
  let parents = 0, replies = 0;
  for (const [id, row] of byId) {
    if (row.level === 1) parents++;
    if (row.level > 1) replies++;
    const before = known.get(id);
    const current = { ...before };
    let changed = false;
    for (const field of ['text', 'likes', 'replies', 'root', 'level']) {
      if (row[field] == null) continue;
      if (before && before[field] !== row[field]) changed = true;
      current[field] = row[field];
    }
    known.set(id, current);
    seen.delete(id);
    if (!baseline) changes[!before ? 'added' : changed ? 'updated' : 'unchanged'].push(id);
  }
  // No rows after an error or an unverified empty response cannot replace a
  // valid comparison window. Positive rows still have value in a partial read.
  const explicitEmpty = ['confirmed_empty','explicit_empty_state'].includes(stopReason);
  const usable = byId.size > 0 || (explicitEmpty && !rows.length);
  const comparable = usable && !baseline && !interrupted.has(stopReason) && !unknown && !input.incremental;
  if (comparable) changes.unseen = [...seen];
  const summary = {
    baseline: baseline && usable, usable, parents, replies, unknown, duplicates,
    observed: usable ? byId.size : null,
    added: !baseline && usable ? changes.added.length : null,
    updated: !baseline && usable ? changes.updated.length : null,
    unchanged: !baseline && usable ? changes.unchanged.length : null,
    unseen: comparable ? changes.unseen.length : null,
  };
  return { summary, changes, known: [...known], seen: [...byId.keys()] };
}

export async function recordCommentObservation(input) {
  const { noteId, platform, origin, limit, depth, sort, incremental, stopReason, rows } = input;
  if (!noteId || noteId === 'unknown' || !['xhs','douyin'].includes(platform) || !Array.isArray(rows)
      || !['manual','scheduled'].includes(origin) || stopReason === 'target_changed') return;
  const scope = JSON.stringify([limit, depth, sort, Boolean(incremental)]);
  const info = header('comments', platform, noteId, origin, scope);
  const receipt = input.collectionReceipt;
  const tables = receipt ? [...observationTables, db.notes] : observationTables;
  return db.transaction('rw', tables, async () => {
    const previous = await db.observationHeads.get(info.key);
    const { summary, changes, known, seen } = compareComments(previous, input);
    const observedAt = Date.now();
    const entry = { ...info, ...summary, collectorVersion:version(), observedAt, previousAt: previous?.observedAt ?? null,
      limit, depth, sort, incremental: Boolean(incremental), stopReason,
      partial: input.partial === true, pageCount: count(input.pageCount),
      collectionRunId: input.collectionRunId || null,
      ...(receipt && { collectionReceipt: receipt }) };
    // History retains counts and changed IDs, never comment bodies. Keep just one private comparison index per scope.
    if (summary.added != null) {
      entry.addedIds = changes.added;
      entry.updatedIds = changes.updated;
      if (summary.unseen != null) entry.unseenIds = changes.unseen;
    }
    await db.observations.add(entry);
    if (receipt) await db.notes.update(noteId, { commentObservation: commentObservationForNote(entry) });
    if (summary.usable && !interrupted.has(stopReason)) {
      await db.observationHeads.put({ ...info, observedAt, known, seen });
    }
    return entry;
  });
}

function commentObservationForNote(entry) {
  return {
    collectionRunId: entry.collectionRunId,
    observedAt: entry.observedAt,
    collectionReceipt: entry.collectionReceipt,
    partial: entry.collectionReceipt.state !== 'complete',
    stopReason: entry.stopReason,
    uniqueCollectedCount: entry.collectionReceipt.uniqueCollectedCount,
    parentCount: entry.parents,
    replyCount: entry.replies,
    ...(entry.libraryCoverageChanged && { libraryCoverageChanged: true }),
  };
}

export async function latestStoredCommentObservation(noteId, platform) {
  const entry = await db.observations.where('noteId').equals(noteId).reverse()
    .filter(row => row.kind === 'comments' && row.platform === platform && Boolean(row.collectionReceipt))
    .first();
  return entry ? commentObservationForNote(entry) : null;
}

export const observationTables = [db.observationHeads, db.observations];
export async function clearObservations(kind, noteId) {
  for (const table of observationTables) {
    if (noteId) await table.where('noteId').equals(noteId).and(row => row.kind === kind).delete();
    else await table.where('kind').equals(kind).delete();
  }
}

export async function forgetComment(row) {
  const id = row.platform === 'douyin' ? row.commentId : normalizeXhsCommentId(row.commentId);
  await db.observations.where('noteId').equals(row.noteId)
    .and(item => item.kind === 'comments' && item.platform === (row.platform || 'xhs'))
    .modify(item => {
      if (item.collectionReceipt) item.libraryCoverageChanged = true;
      for (const k of ['addedIds','updatedIds','unseenIds']) {
        if (item[k]?.includes(id)) item[k] = item[k].filter(value => value !== id);
      }
    });
  await db.observationHeads.where('noteId').equals(row.noteId)
    .and(item => item.kind === 'comments' && item.platform === (row.platform || 'xhs'))
    .modify(item => {
      item.known = item.known.filter(([key]) => key !== id);
      item.seen = item.seen.filter(key => key !== id);
    });
}

export function readObservations({ noteId } = {}) {
  const records = noteId ? db.observations.where('noteId').equals(noteId) : db.observations.orderBy('id');
  return records.reverse().toArray();
}
