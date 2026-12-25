import { mediaFilename, downloadBlob, basenameFromPath } from './mediaDownloadUtils.js';

// A valid content type alone doesn't distinguish a slideshow soundtrack, an
// error body, or the beginning of a range response from an entire video.
export async function validateMedia(blob, kind) {
  const video = ['video', 'live_photo'].includes(kind);
  const audio = kind === 'audio';
  const type = blob?.type?.split(';')[0]?.toLowerCase();
  if (audio) {
    if (!blob?.size || (!type?.startsWith('audio/') && type !== 'application/octet-stream' && type !== 'video/mp4')) {
      throw new Error('音频资源类型不符或文件为空');
    }
    return '音频可读';
  }
  if (!blob?.size || !type?.startsWith(video ? 'video/' : 'image/')) throw new Error('资源类型不符或文件为空');
  if (!video) {
    const decoded = await createImageBitmap(blob);
    decoded.close();
    return '图片可解码';
  }
  if (type === 'video/mp4') {
    let offset = 0;
    const boxes = new Set();
    while (offset + 8 <= blob.size) {
      const data = new DataView(await blob.slice(offset, offset + 16).arrayBuffer());
      const name = String.fromCharCode(...new Uint8Array(data.buffer, 4, 4));
      let size = data.getUint32(0);
      if (size === 1 && data.byteLength === 16) size = Number(data.getBigUint64(8));
      if (size === 0) size = blob.size - offset;
      if (size < 8 || offset + size > blob.size) throw new Error('MP4 数据不完整');
      if (size > 8) boxes.add(name);
      offset += size;
    }
    if (offset !== blob.size || !['ftyp', 'moov', 'mdat'].every(name => boxes.has(name))) {
      throw new Error('MP4 缺少完整的媒体数据');
    }
  } else if (type !== 'video/webm') throw new Error('视频格式暂不支持');
  const url = URL.createObjectURL(blob);
  try {
    const player = document.createElement('video');
    player.preload = 'metadata';
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('视频信息读取超时')), 10000);
      player.onerror = () => { clearTimeout(timer); reject(new Error('视频无法读取')); };
      player.onloadedmetadata = () => { clearTimeout(timer); resolve(); };
      player.src = url;
    });
    if (!(player.videoWidth && player.videoHeight && player.duration > 0 && Number.isFinite(player.duration))) {
      throw new Error('未读到视频画面或时长');
    }
    return '视频元数据可读';
  } finally {
    URL.revokeObjectURL(url);
  }
}

export async function submitMedia(bytes, task, candidateIndex, candidate) {
  const validation = await validateMedia(bytes, task.type);
  const filename = mediaFilename(task.filename, bytes.type);
  downloadBlob(bytes, basenameFromPath(filename));
  return { success: true, validation, filename, byteLength: bytes.size, mimeType: bytes.type,
    quality: candidateIndex === 0 ? 'HD' : 'SD', sourceUrl: candidate, candidateIndex };
}

export function downloadMessage(summary) {
  const skipped = summary.total - summary.success - summary.failed;
  if (!summary.total) return '没有可用的下载链接，请打开原作品重新采集。';
  return [summary.zipped ? '已提交 ZIP' : '已提交下载', summary.success + '/' + summary.total + ' 个文件',
    summary.failed ? '失败 ' + summary.failed + ' 个，请在面板查看清单' : '',
    skipped ? '未执行 ' + skipped + ' 个' : '', '请在浏览器下载记录核对'].filter(Boolean).join(' · ');
}
