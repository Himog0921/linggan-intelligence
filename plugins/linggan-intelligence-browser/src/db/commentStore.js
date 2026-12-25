import { directReplyEvidence } from '../shared/commentEvidence.js';
import { recordCommentObservation, observationTables, forgetComment, clearObservations } from './observations.js';
import { replyCoverage } from '../shared/replyCoverage.js';
import { collectorStore } from './collectorStore.js';
import db from './index.js';
import { normalizeCommentRecord, normalizeXhsCommentId } from './recordNormalization.js';

function key(row) {
  const platform = row.platform || 'xhs';
  const id = platform === 'xhs' ? normalizeXhsCommentId(row.commentId) : row.commentId;
  return JSON.stringify([platform, row.noteId, id]);
}

function aliases(row) {
  const id = row.commentId;
  return row.platform === 'xhs' && /^[0-9a-f]{24}$/i.test(id) ? [id, 'comment-' + id] : [id];
}

function keepApiComment(existing, incoming) {
  return existing?.sourceTier === 'api' && existing.dataQuality === 'full'
    && (incoming.sourceTier === 'dom' || incoming.qualityReason === 'visible_comments_only');
}

export function mergeComment(existing, incoming) {
  if (!existing) return incoming;
  const preferApi = keepApiComment(existing, incoming);
  const next = { ...(preferApi ? existing : incoming) };
  const fallback = preferApi ? incoming : existing;
  if (next.likes == null && fallback.likes != null) {
    next.likes = fallback.likes;
    next.likeText = fallback.likeText;
  }
  if (!next.publishedAtText && fallback.publishedAtText) {
    next.publishedAtText = fallback.publishedAtText;
    next.publishedAtTextObservedAt = fallback.publishedAtTextObservedAt ?? fallback.collectedAt;
  }
  for (const key of ['reportedReplyCount', 'text', 'time', 'publishedAt',
    'authorId', 'author', 'profileUrl', 'location', 'ipLocation', 'replyToUserName',
    'images', 'commentImageUrls', 'commentEmojiUrls', 'repairHistory']) {
    if ((next[key] == null || next[key] === '' || next[key]?.length === 0) && fallback[key] != null) {
      next[key] = fallback[key];
    }
  }
  if (next.level > 1 && next.rootCommentId && next.rootCommentId === fallback.rootCommentId) {
    const target = directReplyEvidence(next, next.rootCommentId, next.commentId);
    Object.assign(next, target.replyToCommentId ? target : directReplyEvidence(fallback, next.rootCommentId, next.commentId));
  }
  return next;
}

function byIdentity(rows) {
  const result = new Map();
  for (const row of rows) {
    const identity = key(row);
    // Correct old XHS DOM rows before merging aliases. Never overwrite a
    // measured API zero or a literal '0' shown on the page.
    const labelOnly = (row.platform || 'xhs') === 'xhs' && row.sourceTier === 'dom'
      && row.likes === 0 && row.likeText === '赞';
    result.set(identity, mergeComment(result.get(identity), labelOnly ? { ...row, likes: null } : row));
  }
  return result;
}

// Older installations can contain both a DOM id and its API id. Keep the raw
// rows intact and filter before pagination so the dashboard and export agree.
async function hiddenAliases() {
  const legacy = (await db.comments.where('commentId').startsWith('comment-').keys())
    .filter(id => normalizeXhsCommentId(id) !== id);
  if (!legacy.length) return new Set();
  const ids = [...new Set(legacy.flatMap(id => [id, normalizeXhsCommentId(id)]))];
  const rows = await db.comments.where('commentId').anyOf(ids).toArray();
  const chosen = byIdentity(rows);
  return new Set(rows.filter(row => chosen.get(key(row)).id !== row.id).map(row => row.id));
}

function uniqueComments(rows) {
  return Array.from(byIdentity(rows).values(), normalizeCommentRecord);
}

export const commentStore = collectorStore('comments', {
  observe: recordCommentObservation,
  async upsert(comment) {
    await this.bulkUpsert([comment]);
  },

  async bulkUpsert(comments) {
    if (!comments || comments.length === 0) return;

    await db.transaction('rw', db.comments, async () => {
      const incoming = byIdentity(comments.map(normalizeCommentRecord));
      const ids = [...incoming.values()].flatMap(aliases);
      const existingMap = byIdentity(await db.comments.where('commentId').anyOf(ids).toArray());

      const toAdd = [];
      const toUpdate = [];

      for (const [identity, comment] of incoming) {
        const existing = existingMap.get(identity);
        if (existing) {
          // Retain indexed spelling so legacy aliases stay discoverable.
          toUpdate.push({ ...mergeComment(existing, comment), id: existing.id, commentId: existing.commentId });
        } else {
          toAdd.push(comment);
        }
      }

      if (toAdd.length > 0) {
        await db.comments.bulkAdd(toAdd);
      }
      if (toUpdate.length > 0) {
        await db.comments.bulkPut(toUpdate);
      }
    });
  },

  async getAll() {
    const comments = await db.comments.orderBy('createdAt').reverse().toArray();
    return uniqueComments(comments);
  },

  async getPage({ offset = 0, limit = 100 } = {}) {
    const safeOffset = Math.max(0, Number(offset || 0));
    const safeLimit = Math.max(1, Number(limit || 100));
    const hidden = await hiddenAliases();
    const rows = db.comments.orderBy('createdAt').reverse();
    if (hidden.size) rows.filter(row => !hidden.has(row.id));
    const comments = await rows
      .offset(safeOffset)
      .limit(safeLimit)
      .toArray();
    return uniqueComments(comments);
  },

  async coverage(noteId, selectedRoot) {
    return replyCoverage(await this.getByNoteId(noteId), selectedRoot);
  },

  async recordRepair(noteId, rootId, event) {
    const root = (await this.getByNoteId(noteId)).find(row => row.commentId === rootId && row.level === 1);
    if (root) await db.comments.update(root.id, { repairHistory: [...(root.repairHistory || []), event] });
  },

  async getByNoteId(noteId) {
    const comments = await db.comments.where('noteId').equals(noteId).toArray();
    return uniqueComments(comments);
  },

  async getByCollectionRunId(collectionRunId) {
    const id = String(collectionRunId || '').trim();
    if (!id) return [];
    const comments = await db.comments.filter(row => row.collectionRunId === id).toArray();
    return uniqueComments(comments);
  },

  async search(keyword) {
    const comments = await db.comments
      .filter(c => c.text?.includes(keyword) || c.author?.includes(keyword))
      .toArray();
    return uniqueComments(comments);
  },

  async filterByLocation(location) {
    const comments = await db.comments
      .filter(c => c.location?.includes(location))
      .toArray();
    return uniqueComments(comments);
  },

  async deleteById(id) {
    await db.transaction('rw', db.comments, db.notes, ...observationTables, async () => {
      const row = await db.comments.get(id);
      if (!row) return;
      await forgetComment(row);
      const note = await db.notes.get(row.noteId);
      if (note?.commentObservation && (note.platform || 'xhs') === (row.platform || 'xhs')) {
        await db.notes.update(row.noteId, { 'commentObservation.libraryCoverageChanged': true });
      }
      const ids = aliases(normalizeCommentRecord(row));
      await db.comments.where('commentId').anyOf(ids).and(other => key(other) === key(row)).delete();
    });
  },

  async clear() {
    await db.transaction('rw', db.comments, db.notes, ...observationTables, async () => {
      await db.comments.clear();
      await clearObservations('comments');
      await db.notes.filter(note => Boolean(note.commentObservation)).modify(note => {
        delete note.commentObservation;
      });
    });
  },

  async count() {
    const hidden = await hiddenAliases();
    return (await db.comments.count()) - hidden.size;
  },
});
