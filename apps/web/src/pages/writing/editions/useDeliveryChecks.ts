import { useEffect, useState } from 'react';
import type { Plan } from '../api';
import type { Library } from '../library/useLibrary';
import { draw } from './card';
import { missingPrompt } from './editions';
import { count, printable, type Art, type Deck } from './graphics';

export type WriteTarget = (anchor?: string, text?: string) => void;
type Props = { plan: Plan; library?: Library; onAdjust: () => void; onWrite: WriteTarget };
export type Check = { ok: boolean | null; text: string; adjust?: () => void };

function useLayoutCheck(pages: (Art | null)[]) {
  const [result, setResult] = useState<{ key: string; message: string }>();
  const key = JSON.stringify(pages);
  useEffect(() => {
    const controller = new AbortController();
    const canvas = document.createElement('canvas');
    async function inspect() {
      for (const page of JSON.parse(key) as (Art | null)[]) {
        if (!page || !page.title.trim() || (page.index && !page.body.trim())) return '请补全封面/内页文字，或精简超出画面的内容';
        await draw(canvas, page, controller.signal);
      }
      return '';
    }
    inspect().then(message => {
      if (!controller.signal.aborted) setResult({ key, message });
    }).catch(error => {
      if (!controller.signal.aborted) setResult({ key, message: error instanceof Error ? error.message : '未能检查排版，请重试。' });
    });
    return () => controller.abort();
  }, [key]);
  return result?.key === key ? result.message : null;
}

export function useDeliveryChecks({ plan, deck, pages, library, onAdjust, onWrite }: Props & {
  deck: Deck; pages: (Art | null)[];
}): Check[] {
  const layout = useLayoutCheck(pages);
  const size = count(plan.title);
  const authored = printable(plan).map(p => p.text).join('\n');
  const copy = [plan.title, authored, deck.tags, ...pages.flatMap(p => p ? [p.title, p.body] : [])].join('\n');
  const quotes = new Set([
    ...plan.sources.flatMap(row => row.state === 'available' && row.text ? [row.text] : []),
    ...(library?.items.flatMap(x => x.kind === 'reader' ? [x.text] : []) ?? []),
  ]);
  const raw = [...quotes].filter(q => q.trim().length >= 8 && copy.includes(q.trim()));
  const prompt = missingPrompt(copy);
  // Review every marked span, including repeats on the cover. The editor's
  // template utility still distinguishes a label from an unfilled template.
  const marked = copy.match(/【[^】\n]+】/gu) ?? [];
  const edited = !raw.length && !prompt && !marked.length;
  function locate() {
    const token = prompt || raw[0]?.trim() || marked[0];
    if (!token) return;
    const row = printable(plan).find(p => p.text.includes(token));
    if (row || plan.title.includes(token)) {
      onWrite(row?.id ?? 'title', token);
      return;
    }
    onAdjust();
    requestAnimationFrame(() => {
      const fields = document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('[data-graphic] input, [data-graphic] textarea');
      const field = Array.from(fields).find(item => item.value.includes(token));
      if (!field) return;
      const at = field.value.indexOf(token);
      field.focus();
      field.setSelectionRange(at, at + token.length);
      field.scrollIntoView?.({ block: 'center' });
    });
  }
  const chosen = !!library?.account;
  return [
    { ok: size > 0 && size <= 20, text: size > 0 && size <= 20 ? '笔记标题（' + size + '/20 字）' : '标题需控制在 20 字内（当前 ' + size + ' 字）', adjust: () => onWrite('title') },
    { ok: !!authored.trim(), text: authored.trim() ? '正文已填写' : '请写下自写正文内容', adjust: () => onWrite(printable(plan)[0]?.id) },
    { ok: layout === null ? null : !layout, text: layout === null ? '正在核对图页排版…' : layout || '封面与内页排版正常', adjust: onAdjust },
    { ok: edited, text: prompt ? '请补齐' + prompt : marked.length ? '检测到 ' + (marked.length + raw.length) + ' 处未改写原话或【空位】，点击定位修改' : raw.length ? '检测到 ' + raw.length + ' 处未改写原话' : '原话与模板检查通过', adjust: locate },
    { ok: chosen, text: chosen ? '已选定发布账号' : '请选择发布账号' },
  ];
}
