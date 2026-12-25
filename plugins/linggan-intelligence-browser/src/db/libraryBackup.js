import db from './index.js';
import { mergeComment } from './commentStore.js';
import { normalizeXhsCommentId } from './recordNormalization.js';

// Portable library records only. Do not transfer browser state, remote receipts,
// page payloads, signed media URLs or the producer's delivery and resume queues.
const format = 'linggan.library.v1';
const common = 'platform createdAt collectedAt updatedAt sourceTier dataQuality qualityReason collectorVersion triggerSource';
const fields = {
  notes: common + ' noteId contentId platformContentId title bodyText content description desc type batchRank batchLikesSnapshot dataSource observedAt authorEntityId authorPlatformId ipLocation shareRestricted authorId authorName handle likes collects comments shares publicCommentCount publicCommentCountKnown playCount shareCount releaseDate publishedAt publishedAtText publishedAtPrecision searchKeyword rank batchSelectionMode mediaDownloadStatus mediaDownloadedAt',
  authors: common + ' userId platformAuthorId authorEntityId name signature description handle redId douyinId secUserId fans follows interactions postCount gender location ipLocation',
  comments: common + ' noteId contentId commentId commentEntityId platformCommentId text author authorName authorId authorEntityId location ipLocation likes likeText reportedReplyCount parentCommentId rootCommentId level replyToCommentId replyTargetSource replyToUserName replyToNickname replyCount replyCountText time publishedAt publishedAtText publishedAtTextObservedAt sortMode positionIndex',
  mediaAssets: 'origin collectorVersion assetId contentId taskId platform noteId commentId rootCommentId sequence assetType role filename archive byteLength mimeType validation quality downloadStatus lastResolvedAt createdAt',
  observations: 'kind platform noteId origin scope observedAt previousAt baseline usable parents replies unknown duplicates observed added updated unchanged unseen limit depth sort incremental stopReason partial pageCount collectorVersion libraryCoverageChanged',
  observationHeads: 'kind platform noteId origin scope observedAt',
  projects: 'projectId name color createdAt',
  noteMeta: 'noteId projectId memo updatedAt',
};
const names = Object.keys(fields);
const optionalBackupTables = new Set(['projects', 'noteMeta']);
const lists = { notes:['hashtags','topicIds','keywords'], authors:['keywords'], observations:['depth','addedIds','updatedIds','unseenIds'], noteMeta:['tags'] };
const scalar = v => v === null || ['number','string','boolean'].includes(typeof v);
const pick = (row, keys) => Object.fromEntries(keys.split(' ').filter(k => scalar(row?.[k])).map(k => [k,row[k]]));
const portableCommentReceipt = receipt => pick(receipt,
  'scope requestedLimit pageCommentCount expectedCount uniqueCollectedCount state stopReason targetIdentity');
const required = (ok) => { if (!ok) throw new Error('备份内容不完整或格式不支持，未写入本机。'); };
const id = v => typeof v === 'string' && v.trim().length > 0;
const commentKey = r => JSON.stringify([r.platform || 'xhs', r.noteId,
  (r.platform || 'xhs') === 'xhs' ? normalizeXhsCommentId(r.commentId) : r.commentId]);
const identity = {
  notes:r=>r.noteId, authors:r=>r.userId, mediaAssets:r=>r.assetId, comments:commentKey,
  observations:r=>JSON.stringify([r.key,r.observedAt]), observationHeads:r=>r.key,
  projects:r=>r.projectId, noteMeta:r=>r.noteId,
};

function portable(name, raw) {
  const row = pick(raw,fields[name]);
  for (const k of lists[name] || []) {
    if (Array.isArray(raw[k])) row[k] = raw[k].filter(scalar);
  }
  if (name === 'notes' || name === 'comments' || name === 'authors') {
    required(['douyin','xhs'].includes(row.platform) && Number.isFinite(row.createdAt));
    for (const k of ['url','profileUrl','noteUrl','canonicalUrl','authorProfileUrl']) {
      if (typeof raw[k] !== 'string' || !raw[k]) continue;
      try {
        const url = new URL(raw[k]);
        if (url.protocol === 'https:' && /(^|\.)(douyin\.com|xiaohongshu\.com)$/.test(url.hostname))
          row[k] = url.origin + url.pathname;
      } catch { /* Cached links are optional. */ }
    }
  }
  if (name === 'notes') {
    const observation = raw.commentObservation;
    if (observation) {
      row.commentObservation = pick(observation,
        'observedAt requestedLimit pageCommentCount unknownReplyCounts uniqueCollectedCount parentCount replyCount stopReason partial duplicates libraryCoverageChanged');
      if (Object.hasOwn(observation, 'replyGaps')) {
        required(Array.isArray(observation.replyGaps));
        row.commentObservation.replyGaps = observation.replyGaps.map(g=>pick(g,'rootCommentId expected observed'));
      }
      if (observation.collectionReceipt) row.commentObservation.collectionReceipt = portableCommentReceipt(observation.collectionReceipt);
    }
    if (raw.likesObservation) row.likesObservation = pick(raw.likesObservation,'observedAt source');
    if (raw.mediaDownloadSummary) row.mediaDownloadSummary = pick(raw.mediaDownloadSummary,
      'total success failed hdCount sdCount refreshed updatedAt zipName zipped');
  }
  if (name === 'comments') {
    if (Array.isArray(raw.repairHistory)) row.repairHistory = raw.repairHistory.map(event=>{
      const result = pick(event,'state observedAt');
      for (const k of ['before','after']) if (event?.[k]) result[k] = pick(event[k],'rootCommentId expected observed missing');
      return result;
    });
    required(id(row.noteId) && id(row.commentId));
    if (row.platform === 'xhs') {
      for (const k of ['commentId','rootCommentId','parentCommentId','replyToCommentId','platformCommentId'])
        if (row[k]) row[k] = normalizeXhsCommentId(row[k]);
      if (row.sourceTier === 'dom' && row.likeText === '赞' && row.likes === 0) row.likes = null;
    }
  }
  if (name === 'observations' || name === 'observationHeads') {
    required(['comments','metrics'].includes(row.kind) && ['xhs','douyin'].includes(row.platform)
      && ['manual','scheduled'].includes(row.origin) && id(row.noteId) && id(row.scope) && Number.isFinite(row.observedAt));
    row.key = JSON.stringify([row.kind,row.platform,row.noteId,row.origin,row.scope]);
    for (const k of ['values','delta']) if (raw[k]) row[k] = pick(raw[k],'likes collects comments shares');
    if (name === 'observations' && row.kind === 'comments' && raw.collectionReceipt) {
      row.collectionReceipt = portableCommentReceipt(raw.collectionReceipt);
    }
    if (name === 'observationHeads' && row.kind === 'comments') {
      required(Array.isArray(raw.known) && Array.isArray(raw.seen));
      row.known = raw.known.map(pair=>{
        required(Array.isArray(pair) && id(pair[0]) && pair[1]);
        return [pair[0],pick(pair[1],'text likes replies root level')];
      });
      row.seen = raw.seen.filter(id);
    }
  }
  required(id(identity[name](row)));
  return row;
}

export async function createBackup() {
  const tables = await db.transaction('r',names,async()=>{
    const result = {};
    for (const name of names) {
      result[name] = [];
      await db.table(name).each(row=>{result[name].push(portable(name,row));});
    }
    return result;
  });
  return { format, exportedAt:Date.now(), ...tables };
}

export function parseBackup(data) {
  const quick = data && data.format == null;
  required(data && (quick || data.format === format));
  const tables = {};
  for (const name of names) {
    const isOptional = optionalBackupTables.has(name) || (quick && ['mediaAssets','observationHeads','observations'].includes(name));
    const rows = isOptional ? data[name] ?? [] : data[name];
    required(Array.isArray(rows));
    tables[name] = rows.map(r=>{required(r && typeof r==='object');return portable(name,r);});
  }
  return { quick,tables };
}

// Recompute the preview in the write transaction. Existing rows always win.
// Keep imported comparison baselines separate from newer local history.
export async function restoreLibrary({ tables }, commit = false) {
  return db.transaction(commit ? 'rw' : 'r', names, async()=>{
    const summary = {};
    for (const name of names) {
      const table = db.table(name);
      const seen = new Set();
      if (tables[name].length) await table.each(row=>{seen.add(identity[name](row));});
      const additions = new Map();
      for (const row of tables[name]) {
        const key = identity[name](row);
        if (seen.has(key)) continue;
        // Legacy DOM and API forms may both be present in a single backup.
        if (name === 'comments') additions.set(key, mergeComment(additions.get(key), row));
        else if (!additions.has(key)) additions.set(key,row);
      }
      const fresh = Array.from(additions.values());
      summary[name] = { added:fresh.length, skipped:tables[name].length-fresh.length };
      if (commit && fresh.length) await table.bulkAdd(fresh);
    }
    return summary;
  });
}
