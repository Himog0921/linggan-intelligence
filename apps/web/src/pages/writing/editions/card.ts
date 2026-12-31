import { PAGE_HEIGHT, PAGE_WIDTH, resolveFont, wrapV3Text, RenderError } from '../../workbench/renderer';
import type { Art } from './graphics';

// Print artwork palettes and geometry from the approved V13 card layouts.
export const palettes = [
  ['纸上红笔', '#fff7e8', '#241d16', '#c53419'],
  ['松绿留白', '#edf2e9', '#173f35', '#2d7a5c'],
  ['夜蓝黑板', '#152c42', '#f9f3d9', '#ffbd65'],
  ['暖黄便签', '#ffe15c', '#1a1b19', '#b1311a'],
  ['极简白纸', '#ffffff', '#141a1d', '#c83718'],
  ['杂志暗金', '#181a1c', '#f6f2ea', '#d4a359'],
] as const;

export async function draw(canvas: HTMLCanvasElement, art: Art, signal?: AbortSignal) {
  const family = await resolveFont(signal);
  canvas.width = PAGE_WIDTH;
  canvas.height = PAGE_HEIGHT;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new RenderError('render_failure', '无法建立图页画布，请重新打开预览。');
  const [, paper, ink, accent] = palettes[art.theme] ?? palettes[0];
  const { title, body, index, total } = art;
  const font = (size: number, weight: number) => { ctx.font = weight + ' ' + size + 'px OPPO,"PingFang SC",-apple-system,"' + family + '",sans-serif'; };
  const rect = (color: string, x: number, y: number, w: number, h: number) => { ctx.fillStyle = color; ctx.fillRect(x, y, w, h); };
  rect(paper, 0, 0, PAGE_WIDTH, PAGE_HEIGHT);
  rect(accent, 82, 84, 28, 28);
  ctx.fillStyle = ink;
  font(32, 560);
  ctx.globalAlpha = 0.78;
  ctx.fillText(index ? '观察手记 · 内页' : '家庭教育手记', 132, 110);
  ctx.textAlign = 'right';
  ctx.fillText([index + 1, total].map(n => String(n).padStart(2, '0')).join(' / '), 996, 110);
  ctx.textAlign = 'left';
  ctx.globalAlpha = 0.16;
  rect(ink, 82, 154, 914, 2);
  rect(ink, 82, 1280, 914, 2);
  ctx.globalAlpha = 1;
  let size = index ? 96 : 142;
  let lines: string[];
  do {
    font(size, 700);
    lines = wrapV3Text(ctx, title, 876);
    // Short final lines on a cover often split the question across three lines.
    // Leave deliberate breaks alone and keep the headline larger than inside headings.
    const orphan = !index && size > 118 && !title.includes('\n') && lines.length > 1 &&
      Array.from(lines[lines.length - 1]!.trim()).length <= 2;
    if ((!orphan && lines.length * size * 1.28 < (index ? 420 : 690)) || size <= 68) break;
    size = Math.max(68, size - 4);
  } while (size);
  const top = index ? 370 : Math.max(380, 680 - (lines.length - 1) * size * 0.62);
  let overflow = lines.some(line => ctx.measureText(line).width > 876) || lines.length * size * 1.28 >= (index ? 420 : 690);
  lines.forEach((line, i) => {
    ctx.fillStyle = i && i === lines.length - 1 ? accent : ink;
    ctx.fillText(line, 98, top + i * size * 1.28);
  });
  let y = top + (lines.length - 1) * size * 1.28 + 86;
  rect(accent, 98, y, 110, 10);
  y += 98;
  font(index ? 52 : 46, 450);
  ctx.fillStyle = ink;
  ctx.globalAlpha = 0.86;
  for (const line of wrapV3Text(ctx, body, 872)) {
    if (y > 1245 || ctx.measureText(line).width > 872) overflow = true;
    ctx.fillText(line, 98, y);
    y += index ? 82 : 70;
  }
  if (art.account) {
    font(32, 520);
    ctx.globalAlpha = 0.78;
    ctx.fillText('@ ' + art.account, 82, 1352, Math.max(250, 866 - (total - 1) * 40));
  }
  const pitch = Math.min(40, 900 / total);
  for (let i = 0; i < total; i++) {
    ctx.globalAlpha = i === index ? 1 : 0.22;
    rect(accent, 972 - pitch * (total - i - 1), 1328, pitch * 0.6, 24);
  }
  ctx.globalAlpha = 1;
  if (overflow) throw new RenderError('overflow', '文字超出画幅，请缩短文案或拆分内页。');
}
