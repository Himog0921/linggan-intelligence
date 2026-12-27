export async function assertCompleteMp4(blob) {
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
}
