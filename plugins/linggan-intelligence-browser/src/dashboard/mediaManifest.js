import { mediaAssetStore } from '../db/mediaAssetStore.js';
import { fetchMediaCandidate } from '../linggan/mediaTransferRuntime.js';
import { submitMedia } from '../content/mediaValidation.js';

export async function assetsFor(note) {
  const rows = await mediaAssetStore.getByContentId(note.contentId || note.noteId);
  return rows.sort((a,b) => (a.sequence ?? 0) - (b.sequence ?? 0)
    || String(a.assetId).localeCompare(String(b.assetId), 'en', { numeric: true }));
}

// Exports never include signed CDN links or site session parameters.
export function manifestRow(asset) {
  const { contentId, commentId, rootCommentId, sequence, role, assetType, filename, archive,
    byteLength, mimeType, validation, downloadStatus, lastResolvedAt } = asset;
  return { contentId, commentId, rootCommentId, sequence, role, assetType, filename, archive,
    byteLength, mimeType, validation, downloadStatus, lastResolvedAt,
    failureReason: asset.failureReason?.replace(/https?:\/\/\S+/g, '[链接]') };
}

export async function retryCommentImage(asset) {
  try {
    const { bytes, candidateIndex, candidate } = await fetchMediaCandidate(asset.candidateUrls, fetch);
    const result = await submitMedia(bytes, { type: 'image', filename: asset.filename ||
      '评论图片_' + asset.contentId + '_' + asset.sequence + '.jpg' }, candidateIndex, candidate);
    await mediaAssetStore.upsert({ ...asset, ...result, downloadStatus: '已提交', archive: undefined,
      lastResolvedAt: Date.now(), failureReason: undefined });
    return true;
  } catch (error) {
    await mediaAssetStore.upsert({ ...asset, failureReason: error.message, lastResolvedAt: Date.now() });
    return false;
  }
}
