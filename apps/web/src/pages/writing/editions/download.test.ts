// @vitest-environment node
import { crc32 } from 'node:zlib';
import { expect, it, vi } from 'vitest';
import { archive, textFiles } from './download';
import { draw } from './card';
import type { Art } from './graphics';

vi.mock('../../workbench/renderer', async original => ({
  ...await original<typeof import('../../workbench/renderer')>(), resolveFont: async () => '测试字体',
}));

it('压缩包中文文件名和内容逐项对应，中央目录和校验值可读', async () => {
  const entries = textFiles('标题\n\n正文', '这句只留在备忘');
  entries.push(['01-封面.png', new Uint8Array([137, 80, 78, 71])]);
  const bytes = Buffer.from(await archive(entries).arrayBuffer());
  const end = bytes.length - 22;
  expect(bytes.readUInt32LE(end)).toBe(0x06054b50);
  expect(bytes.readUInt16LE(end + 10)).toBe(entries.length);
  let offset = bytes.readUInt32LE(end + 16);
  for (const [name, data] of entries) {
    expect(bytes.readUInt32LE(offset)).toBe(0x02014b50);
    expect(bytes.readUInt16LE(offset + 8)).toBe(0x800);
    const length = bytes.readUInt16LE(offset + 28);
    const local = bytes.readUInt32LE(offset + 42);
    expect(bytes.readUInt32LE(local)).toBe(0x04034b50);
    expect(bytes.subarray(offset + 46, offset + 46 + length).toString()).toBe(name);
    expect(bytes.readUInt32LE(local + 14)).toBe(crc32(data));
    expect(bytes.subarray(local + 30 + length, local + 30 + length + data.length)).toEqual(Buffer.from(data));
    offset += 46 + length;
  }
  expect(offset).toBe(end);
});

it('成图输出尺寸、页码与预览一致，超出画幅不静默截断', async () => {
  const fillText = vi.fn();
  const canvas = { getContext: () => ({
    fillText, fillRect: vi.fn(), measureText: (text: string) => ({ width: Array.from(text).length * 50 }),
  }) } as unknown as HTMLCanvasElement;
  const art: Art = { title: '先核对', body: '再出门', theme: 1, index: 1, total: 3 };
  await draw(canvas, art);
  expect(canvas).toMatchObject({ width: 1080, height: 1440 });
  expect(fillText.mock.calls.map(line => line[0])).toEqual(['观察手记 · 内页', '02 / 03', '先核对', '再出门']);
  await expect(draw(canvas, { ...art, body: '太长'.repeat(100) })).rejects.toThrow('超出画幅');
});

it('封面避免把短问句的最后一个字单独留在一行，手工换行优先', async () => {
  const fillText = vi.fn();
  const ctx = {
    font: '', fillText, fillRect: vi.fn(),
    measureText: (text: string) => ({ width: Array.from(text).length * Number(ctx.font.split(' ')[1]!.replace('px', '')) }),
  };
  const canvas = { getContext: () => ctx } as unknown as HTMLCanvasElement;
  const art: Art = { title: '周一才补作业，卡在哪一步？', body: '副标题', theme: 0, index: 0, total: 4 };
  await draw(canvas, art);
  expect(fillText.mock.calls.slice(2).map(line => line[0])).toEqual(['周一才补作业，', '卡在哪一步？', '副标题']);
  fillText.mockClear();
  await draw(canvas, { ...art, title: '提前一步\n吗？' });
  expect(fillText.mock.calls.slice(2).map(line => line[0])).toEqual(['提前一步', '吗？', '副标题']);
});
