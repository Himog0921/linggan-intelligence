import { recordMetrics, observationTables, clearObservations, latestStoredCommentObservation } from './observations.js';
import { collectorStore } from './collectorStore.js';
import db from './index.js';
import { normalizeNoteRecord } from './recordNormalization.js';

function mergeObservation(row, previous) {
  if (!previous) return row;
  const keepDetail = row.dataQuality === 'seed' && previous.dataQuality !== 'seed';
  const result = keepDetail ? previous : row;
  if (keepDetail && row.candidateSource) {
    result.candidateSource = row.candidateSource;
    for (const key of ['searchKeyword', 'searchPageUrl', 'batchSelectionMode', 'batchRank', 'batchLikesSnapshot']) {
      if (row.platform === 'xhs' && (key === 'searchKeyword' || key === 'searchPageUrl') && !row[key]) continue;
      result[key] = row[key];
    }
  }
  for (const key of ['mediaDownloadSummary', 'mediaDownloadedAt', 'publishedAt', 'publishedAtText', 'searchKeyword', 'searchPageUrl', 'candidateSource']) {
    if (!result[key] && previous[key]) result[key] = previous[key];
  }
  if (row.platform === 'xhs' && !result.batchSelectionMode && previous.candidateSource) {
    result.batchSelectionMode = previous.batchSelectionMode;
    result.batchRank = previous.batchRank;
    result.batchLikesSnapshot = previous.batchLikesSnapshot;
  }
  if (previous.mediaDownloadSummary && !row.mediaDownloadSummary) result.mediaDownloadStatus = previous.mediaDownloadStatus;
  if (!result.commentObservation && previous.commentObservation) {
    result.commentObservation = previous.commentObservation;
  }
  if (row.platform !== 'douyin' || previous.platform !== 'douyin') return result;

  // A photo detail can display only “赞” while its profile card gives an exact zero.
  // Retain the source and time of the count without replacing the detail timestamp.
  const source = keepDetail ? row : previous;
  const fromCard = source.qualityReason === 'surface_card_only';
  if ((result.likes == null || (keepDetail && result.likesObservation?.source === 'profile_card'))
      && Number.isFinite(source.likes) && (fromCard || source.likesObservation?.source === 'profile_card')) {
    result.likes = source.likes;
    result.likesObservation = fromCard
      ? { source: source.searchKeyword ? 'search_card' : 'profile_card', observedAt: source.collectedAt }
      : source.likesObservation;
  }
  return result;
}

async function mergeNoteWithStoredObservations(row, previous) {
  const note = mergeObservation(row, previous);
  if (note.platform === 'xhs' && !note.commentObservation) {
    const observation = await latestStoredCommentObservation(note.noteId, note.platform);
    if (observation) note.commentObservation = observation;
  }
  return note;
}

export const noteStore = collectorStore('notes', {
  async upsert(note) {
    const row = normalizeNoteRecord(note);
    await db.transaction('rw', db.notes, ...observationTables, async () => {
      if (note.collectedAt != null) await recordMetrics(row);
      await db.notes.put(await mergeNoteWithStoredObservations(row, await db.notes.get(row.noteId)));
    });
  },

  async bulkUpsert(notes) {
    if (!notes || notes.length === 0) return;
    await db.transaction('rw', db.notes, ...observationTables, async () => {
      const rows = notes.map(normalizeNoteRecord);
      for (const [i, row] of rows.entries()) {
        if (notes[i].collectedAt != null) await recordMetrics(row);
      }
      const previous = await db.notes.bulkGet(rows.map(row => row.noteId));
      const merged = await Promise.all(rows.map((row, index) => mergeNoteWithStoredObservations(row, previous[index])));
      await db.notes.bulkPut(merged);
    });
  },

  async getAll() {
    const notes = await db.notes.orderBy('createdAt').reverse().toArray();
    return notes.map(normalizeNoteRecord);
  },

  async getPage({ offset = 0, limit = 100 } = {}) {
    const safeOffset = Math.max(0, Number(offset || 0));
    const safeLimit = Math.max(1, Number(limit || 100));
    const notes = await db.notes
      .orderBy('createdAt')
      .reverse()
      .offset(safeOffset)
      .limit(safeLimit)
      .toArray();
    return notes.map(normalizeNoteRecord);
  },

  async getById(noteId) {
    const note = await db.notes.get(noteId);
    return note ? normalizeNoteRecord(note) : null;
  },

  async getByCollectionRunId(collectionRunId) {
    const id = String(collectionRunId || '').trim();
    if (!id) return [];
    const notes = await db.notes
      .filter(row => row.collectionRunId === id)
      .toArray();
    return notes.map(normalizeNoteRecord);
  },

  async updateById(noteId, patch) {
    const existing = await db.notes.get(noteId);
    await db.notes.put(normalizeNoteRecord({
      ...(existing || {}),
      ...(patch || {}),
      noteId,
    }));
  },

  async search(keyword) {
    const notes = await db.notes
      .filter(n => n.title?.includes(keyword) || n.content?.includes(keyword) || n.authorName?.includes(keyword))
      .toArray();
    return notes.map(normalizeNoteRecord);
  },

  async filterByType(type) {
    const notes = await db.notes.where('type').equals(type).toArray();
    return notes.map(normalizeNoteRecord);
  },

  async deleteById(noteId) {
    await db.transaction('rw', db.notes, ...observationTables, async () => {
      await db.notes.delete(noteId);
      await clearObservations('metrics', noteId);
    });
  },

  async clear() {
    await db.transaction('rw', db.notes, ...observationTables, async () => {
      await db.notes.clear();
      await clearObservations('metrics');
    });
  },

  async count() {
    return db.notes.count();
  },
});
