import db from './index.js';
import { noteStore } from './noteStore.js';
import { isNoteSeed, notePublicCommentCount } from './recordNormalization.js';
import { commentStore } from './commentStore.js';
import { readObservations } from './observations.js';
import { replyCoverage } from '../shared/replyCoverage.js';
import { localNoteId } from '../shared/targetIdentity.js';
import { pendingIds } from '../linggan/manualBatch.js';

function summarizeCommentGaps(comments = []) {
  if (!comments.length) return { totalGapReplies: 0, gapRootCount: 0, unknownRootCount: 0, gapRoots: [] };
  const rows = replyCoverage(comments);
  const gapRoots = [];
  let totalGapReplies = 0;
  let unknownRootCount = 0;
  for (const row of rows) {
    if (row.expected == null) {
      unknownRootCount += 1;
    } else if (row.missing > 0) {
      totalGapReplies += row.missing;
      gapRoots.push({
        rootCommentId: row.rootCommentId,
        expected: row.expected,
        observed: row.observed,
        missing: row.missing,
      });
    }
  }
  return {
    totalGapReplies,
    gapRootCount: gapRoots.length,
    unknownRootCount,
    gapRoots,
  };
}

/**
 * Pure local IndexedDB lookup for note IDs currently visible on a platform page.
 * Preserves unknown counts (never coerces missing counts to 0).
 */
export async function lookupLocalNoteStatuses(rawIds = [], { platform } = {}) {
  const ids = [...new Set((rawIds || []).map((v) => String(v || '').trim()).filter(Boolean))].slice(0, 120);
  if (!ids.length) return {};

  const localIds = ids.map((id) => localNoteId(id, platform));
  const [notes, metas] = await Promise.all([
    db.notes.bulkGet(localIds),
    db.noteMeta.bulkGet(localIds),
  ]);

  const result = {};
  const foundNoteIds = [];
  for (let i = 0; i < ids.length; i += 1) {
    const id = ids[i];
    const note = notes[i];
    if (!note) continue;
    foundNoteIds.push(id);
    const meta = metas[i] || null;
    result[id] = {
      collected: true,
      noteId: note.noteId,
      platform: note.platform || 'xhs',
      title: String(note.title || '').trim(),
      collectedAt: note.collectedAt ?? note.createdAt ?? null,
      seedOnly: isNoteSeed(note),
      dataQuality: note.dataQuality || null,
      qualityReason: note.qualityReason || null,
      pageCommentCount: notePublicCommentCount(note),
      storedCommentCount: null,
      replyGapCount: null,
      gapRootCount: null,
      unknownRootCount: null,
      gapRoots: null,
      mediaDownloadStatus: note.mediaDownloadStatus || null,
      projectId: meta?.projectId || '',
      tags: Array.isArray(meta?.tags) ? meta.tags : [],
    };
  }

  if (foundNoteIds.length) {
    const commentLists = await Promise.all(
      foundNoteIds.map((id) => commentStore.getByNoteId(result[id].noteId).catch(() => null)),
    );
    for (let i = 0; i < foundNoteIds.length; i += 1) {
      const id = foundNoteIds[i];
      const list = commentLists[i];
      if (list === null) continue;
      const gaps = summarizeCommentGaps(list);
      result[id].storedCommentCount = list.length;
      result[id].replyGapCount = gaps.totalGapReplies;
      result[id].gapRootCount = gaps.gapRootCount;
      result[id].unknownRootCount = gaps.unknownRootCount;
      result[id].gapRoots = gaps.gapRoots;
    }
  }

  return result;
}

/**
 * Unified single-note aggregate for Dashboard Detail Drawer and Side Panel.
 */
export async function getNoteAggregate(noteId, { platform } = {}) {
  const id = localNoteId(noteId, platform);
  if (!id) return null;
  const [note, comments, allObservations, mediaAssets, meta] = await Promise.all([
    noteStore.getById(id),
    commentStore.getByNoteId(id).catch(() => null),
    readObservations({ noteId: id }).catch(() => null),
    db.mediaAssets.where('contentId').equals(id).toArray().catch(() => null),
    db.noteMeta.get(id).catch(() => null),
  ]);
  const gaps = comments === null ? null : summarizeCommentGaps(comments);
  const latestCommentObs = allObservations?.find((obs) => obs.kind === 'comments') || null;
  return {
    note,
    comments,
    observations: allObservations,
    mediaAssets,
    meta: meta || { noteId: id, projectId: '', tags: [], memo: '' },
    gaps,
    latestAddedCommentIds: allObservations === null ? null : (latestCommentObs?.addedIds ?? []),
  };
}

/**
 * List unfinished manual batch runs that can be resumed from the Resume Center.
 */
export async function getResumableManualRuns() {
  const runs = await db.collectionRuns.orderBy('startedAt').reverse().limit(40).toArray().catch(() => []);
  const seenPages = new Set();
  const items = [];
  for (const run of runs) {
    if (!run.manualScope?.page || run.externalTaskId) continue;
    const key = `${run.platform}|${run.taskType}|${run.manualScope.page}`;
    if (seenPages.has(key)) continue;
    seenPages.add(key);
    const remaining = pendingIds(run);
    if (!remaining.length) continue;
    items.push({
      collectionRunId: run.collectionRunId,
      platform: run.platform || 'xhs',
      taskType: run.taskType || 'batchNotes',
      pageUrl: run.manualScope?.page || '',
      remainingCount: remaining.length,
      totalCount: Array.isArray(run.manualScope?.ids) ? run.manualScope.ids.length : remaining.length,
      startedAt: run.startedAt || run.createdAt || null,
      status: run.status || 'unknown',
    });
  }
  return items;
}

export async function dismissResumableRun(collectionRunId) {
  const id = String(collectionRunId || '').trim();
  if (!id) return false;
  const run = await db.collectionRuns.get(id);
  if (!run) return false;
  await db.collectionRuns.put({
    ...run,
    status: 'stopped',
    stopReason: 'manual_stop',
    finishedAt: Date.now(),
  });
  return true;
}
