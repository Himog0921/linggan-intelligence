import { supportsQuote, type ReaderMaterial } from './materialsApi';

// Uses describe a topic, not a single commenter or the author of the work.
export function ReaderUses({ items, profile }: { items: ReaderMaterial[]; profile: string }) {
  type Use = ReaderMaterial['uses'][number];
  const groups = new Map<string, { use: Use; quotes: Map<string, string> }>();
  for (const item of items) {
    if (item.profile !== profile || item.counter) continue;
    for (const use of item.uses) {
      if (!use.topic || !use.editorialUse?.trim() || !use.decision.trim()) continue;
      const quotes = item.quotes.filter(q => supportsQuote(use, q.ref) &&
        q.citation?.ref === q.ref && q.citation.profile === profile && q.citation.quote === q.text &&
        q.citation.role === 'support');
      if (!quotes.length) continue;
      const key = JSON.stringify([use.topic, use.decision, use.editorialUse, use.limits]);
      const group = groups.get(key) ?? { use, quotes: new Map<string, string>() };
      for (const quote of quotes) group.quotes.set(quote.ref, quote.text);
      groups.set(key, group);
    }
  }
  return <>{Array.from(groups, ([key, { use, quotes }]) => <details key={key}>
    <summary>读者材料用法 · {use.decision}</summary>
    <p>{use.editorialUse}</p>
    {use.limits && <p><strong>使用边界</strong> · {use.limits}</p>}
    <strong>这篇作品中被引用的原话</strong>
    {Array.from(quotes, ([ref, text]) => <blockquote key={ref}>{text}</blockquote>)}
  </details>)}</>;
}
