import Dexie from 'dexie';

// Browser-local convenience cache only. It deliberately has no Workbench
// schema, remote task identity, cookie, outbox, or fallback-delivery table.
// Durable Linggan delivery has its own bounded stores under src/linggan/.
const db = new Dexie('LingganIntelligenceBrowserLocalCacheV2');

db.version(1).stores({
  notes: 'noteId, platform, url, title, type, authorId, authorName, likes, collects, comments, releaseDate, createdAt, syncStatus',
  comments: '++id, commentId, platform, noteId, noteUrl, text, author, authorId, profileUrl, location, likes, parentCommentId, createdAt, syncStatus',
  authors: 'userId, platform, redId, name, profileUrl, fans, follows, interactions, createdAt, syncStatus',
  collectionRuns: 'collectionRunId, platform, taskType, pageType, triggerSource, status, startedAt, finishedAt, createdAt',
  mediaAssets: 'assetId, contentId, collectionRunId, assetType, role, quality, downloadStatus, lastResolvedAt, createdAt',
});

// Additive only. Old rows have no historical observation until a new reading.
db.version(2).stores({
  observations: '++id, noteId, kind, observedAt',
  observationHeads: 'key, noteId, kind',
});

// Additive only. Local workspace folders & note tags for quick organization.
db.version(3).stores({
  projects: 'projectId, name, createdAt',
  noteMeta: 'noteId, projectId, *tags, updatedAt',
});

export default db;
