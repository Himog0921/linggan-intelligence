const patterns = {
  情境: /放学后?|在家里?|门口|书桌前?|作业|学校|老师|上学|孩子|书包|课堂|睡前|妈妈|爸爸/gu,
  动作转折: /可是|但是|然后|突然|发现|开始|结果|原来|反而|终于|没想到|先把|拿起|放下|接着|直到|还是|却/gu,
  时间数字: /周[一二三四五六日天]|早上|晚上|每天|昨天|今天|当时|后来|[一二三四五六七八九十百千万两半\d]+(?:分钟|小时|年级|年|月|天|次|遍|点|分|岁|页|个|步|项|%)/gu,
  追问: /请问|想问|怎么[办样做教]|如何|为什么|想知道|能不能|[吗？?]/gu,
};
type Mark = keyof typeof patterns;

export function Highlights({ text, marks, words = [] }: { text: string; marks: readonly Mark[]; words?: string[] }) {
  const spans = marks.flatMap(kind => [...text.matchAll(patterns[kind])].map(m => ({ start: m.index, value: m[0], kind })));
  for (const word of words.filter(Boolean)) {
    const start = text.indexOf(word);
    if (start !== -1) spans.push({ start, value: word, kind: '时间数字' });
  }
  let next = 0;
  const result = [];
  for (const { start, value, kind } of spans.sort((a,b) => a.start - b.start || b.value.length - a.value.length)) {
    if (start < next) continue;
    const before = text.slice(next, start);
    next = start + value.length;
    result.push(before, <mark key={start} data-mark={kind}>{value}</mark>);
  }
  return <>{result}{text.slice(next)}</>;
}
