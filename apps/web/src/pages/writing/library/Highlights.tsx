import { sharedMotifs } from './motifs';

const patterns = {
  情境: /作业|书包|学校/gu,
  动作转折: /但是|没想到|结果|直到|反而|后来|突然|原来|才发现|首先|最后|我发现|我意识到|以前|明明|其实|先发呆|开始找笔|不是.{1,10}而是/g,
  时间数字: /周[一二三四五六日末天]|[一二三四五六七八九\d]+年级|[一二三四五六七八九十百半两几\d]+(?:个?小时|分钟|天|次|分|遍|点半?|秒钟|页|个月)|\d{1,2}[:：]\d{2}|【[^】]+】/g,
  追问: /请问|想问|怎么[办样做教]|如何|为什么|想知道|能不能|[吗？?]/gu,
};
type Mark = keyof typeof patterns;

export function Highlights({ text, marks, words = [], context }: { context?: string; text: string; marks: readonly Mark[]; words?: string[] }) {
  const spans = marks.filter(kind=>kind !== '情境' || context === undefined).flatMap(kind => [...text.matchAll(patterns[kind])].map(m => ({ start: m.index, value: m[0], kind })));
  if (context && marks.includes('情境')) {
    for (const pattern of sharedMotifs(context)) {
      const found = pattern.exec(text);
      if (found && found[0].length < 9) spans.push({ start:found.index, value:found[0], kind:'情境' });
    }
  }
  for (const word of words.filter(Boolean)) {
    const start = text.indexOf(word);
    if (start !== -1) spans.push({ start, value: word, kind: '时间数字' });
  }
  let next = 0;
  const result = [];
  for (const { start, value, kind } of spans.sort((a,b) => a.start - b.start || b.value.length - a.value.length)) {
    if (start < next) continue;
    if (context !== undefined && result.length >= 2*(Math.ceil(text.length/32)+1)) break;
    const before = text.slice(next, start);
    next = start + value.length;
    result.push(before, <mark key={start} data-mark={kind}>{value}</mark>);
  }
  return <>{result}{text.slice(next)}</>;
}
