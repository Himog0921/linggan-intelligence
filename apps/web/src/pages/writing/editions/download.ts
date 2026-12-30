import { pngBlob, RenderError } from '../../workbench/renderer';
import { draw } from './card';
import type { Art } from './graphics';

type Entry = [string, Uint8Array<ArrayBuffer>];
const encode = (text: string) => new TextEncoder().encode(text);
const le = (value: number, size = 2) => Array.from({ length: size }, (_, i) => value >>> (8 * i) & 255);

// Stored UTF-8 entries. The PNG streams already carry their own compression.
export function archive(files: Entry[]) {
  const chunks: BlobPart[] = [];
  const directory: BlobPart[] = [];
  let offset = 0, size = 0;
  for (const [name, bytes] of files) {
    const filename = encode(name);
    let crc = -1;
    for (const byte of bytes) {
      crc ^= byte;
      for (let j = 0; j < 8; j++) crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
    }
    const metadata = [20, 0, 0, 8, 0, 0, 0, 0, 33, 0, ...le(~crc, 4), ...le(bytes.length, 4),
      ...le(bytes.length, 4), ...le(filename.length), 0, 0];
    const local = new Uint8Array([80, 75, 3, 4, ...metadata, ...filename]);
    const entry = new Uint8Array([80, 75, 1, 2, 20, 0, ...metadata, ...new Array(10).fill(0), ...le(offset, 4), ...filename]);
    chunks.push(local, bytes);
    directory.push(entry);
    offset += local.length + bytes.length;
    size += entry.length;
  }
  const end = new Uint8Array([80, 75, 5, 6, 0, 0, 0, 0, ...le(files.length), ...le(files.length), ...le(size, 4), ...le(offset, 4), 0, 0]);
  return new Blob([...chunks, ...directory, end], { type: 'application/zip' });
}

export function textFiles(text: string, memo: string) {
  const files: Entry[] = [['文案.txt', encode(text)]];
  if (memo.trim()) files.push(['置顶评论备忘.txt', encode(memo)]);
  return files;
}

function download(blob: Blob, filename: string) {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(blob);
  link.download = filename;
  link.click();
  window.setTimeout(() => URL.revokeObjectURL(link.href), 20000);
}

export async function deliver(pages: (Art | null)[], title: string, text: string, memo: string, current?: number) {
  const canvas = document.createElement('canvas');
  const files = textFiles(text, memo);
  for (const [index, page] of pages.entries()) {
    if (current !== undefined && index !== current) continue;
    const label = index ? '内页 ' + index : '封面';
    if (!page) throw new Error(label + '的段落已不可用，请重新拆页。');
    if (!page.title.trim() || (index && !page.body.trim())) throw new Error('请补齐' + label + '的内容。');
    try { await draw(canvas, page); }
    catch (error) {
      throw new Error(label + (error instanceof RenderError ? error.message : '生成失败，请重试。'), { cause: error });
    }
    const image = await pngBlob(canvas);
    const name = String(index + 1).padStart(2, '0') + (index ? '-内页.png' : '-封面.png');
    if (current !== undefined) { download(image, name); return; }
    files.push([name, new Uint8Array(await image.arrayBuffer())]);
  }
  download(archive(files), (title.trim() || '图文交付包').slice(0, 35) + '.zip');
}
