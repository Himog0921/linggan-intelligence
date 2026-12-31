import type { LocalVectors, Scores } from './useVectorQuery';
import type { Candidate } from '../RelatedMaterials';

export type EvidenceItem = {
  id: string;
  kind: 'reader' | 'personal' | 'work';
  label: string;
  text: string;
  title: string;
  context?: string;
  research?: string;
  candidate?: Candidate;
  images?: string[];
  saved?: boolean;
  historyKind?: 'draft' | 'published' | 'plan';
  referenceOnly?: boolean;
  href?: string;
};

// A delivered opening or ending is a saved passage, not a link to a live revision.
export const fromDraft = (item: EvidenceItem) => item.historyKind === 'plan' || item.historyKind === 'draft' ||
  (item.kind === 'personal' && item.label === '旧稿');

// Automatic recall should not send the just-delivered title or paragraph back to its author.
export function excludeDraftCopies<T extends EvidenceItem>(items: T[], lines: string[]) {
  const used = new Set(lines.map(line => line.trim()));
  return items.filter(item => !(item.kind === 'personal' && fromDraft(item) && used.has(item.text.trim())));
}

export type EvidenceLibrary = {
  vectors?: LocalVectors;
  items: EvidenceItem[];
  readerLoading: boolean;
  readerError?: string;
  personalLoading: boolean;
  personalError?: string;
  loading: boolean;
  error?: string;
};

export const commands = ['下一段', '现场', '反例', '边界', '追问', '做法', '数字', '相似', '积累', '旧稿', '已发布'] as const;
export type Command = typeof commands[number];

export function parseCommand(value: string, caret: number) {
  const match = /([/／@＠])([^\s/／@＠，。？！,?!]{0,32})$/u.exec(value.slice(0, caret));
  if (!match || /[a-z0-9.:/／@＠]/i.test(value.charAt(match.index - 1))) return null;
  const word = match[2]!;
  const personal = /[@＠]/.test(match[1]!);
  const label = personal ? '积累' : commands.find(k => word.includes(k));
  const command = label ?? (/瞬间|案例|细节/.test(word) ? '现场' : '相似');
  const query = word.replace(!personal && label ? label : '', '').replace(/给个|找个|具体|来个|帮我找|找一下|瞬间|案例|细节/g, '');
  return { start: match.index, end: caret, menu: !personal && !word, command, query };
}

const signals = {
  反例: /但|虽然|可是|反而|没用|仍然|还是|没做|不一定|没效果|却|并不|结果|相反|然而|反倒|不管用/,
  边界: /没法|没时间|不肯|下班|前提|做不到|条件|除非|如果|不适合|不能|没办法|来不及|不愿意/,
  追问: /请问|想问|[吗？?]|怎么[办样做教]|如何|为什么|想知道|能不能/,
  现场: /我|咱|自己|儿子|孩子|女儿|家里|昨天|今天|当时|那天|早上|晚上|刚才|上周|周[一二三四五六日天]|放学|门口|后来|一到|突然/,
  做法: /先(?!生)|试试|每天|再(?!.{0,2}也不)|坚持|建议|可以(?:先|把|试|让|用|在|做|从|给|跟|和|去|拿|问|列|写|找|换|按|分|看|记|设|改|教|请)|做法|方法|然后|步骤|改成|让他|让她|我会|我们会/,
  数字: /\d+|[一二三四五六七八九十百千万两]+[分次遍点年月周天小时个元分钟岁级页本]/,
};

export function matchesPurpose(text: string, purpose: keyof typeof signals | '全部') {
  if (purpose === '全部') return true;
  if (purpose === '追问' && /猜我为什么|不知道怎么|怎么也|怎么都|^怎么办呢[？?]?$/.test(text)) return false;
  return signals[purpose].test(text);
}

export function matchesRole(item: EvidenceItem, purpose: keyof typeof signals) {
  return item.kind === 'reader' && item.referenceOnly ? item.label === purpose : matchesPurpose(item.text, purpose);
}

export function intent(text: string): Command {
  if (/追问|提问|互动|反问|为什么|问问/.test(text)) return '追问';
  if (/反例|转折|反常识|但是|避坑|相反/.test(text)) return '反例';
  if (/边界|没时间|限制|条件/.test(text)) return '边界';
  if (/方法|步骤|怎么做|做法|清单/.test(text)) return '做法';
  if (/数字|数据|几次|时长/.test(text)) return '数字';
  return '现场';
}

function nextIntent(text: string) {
  if (signals.追问.test(text) || signals.边界.test(text)) return '做法';
  if (signals.做法.test(text) || /一定|只要|肯定|都能/.test(text)) return '反例';
  if (signals.反例.test(text)) return '追问';
  if (signals.现场.test(text)) return '边界';
  return '现场';
}

// Adjacent characters capture Chinese topic words without a dictionary or model call.
function phrases(text: string) {
  const terms = new Set<string>();
  for (const part of text.toLowerCase().match(/[\p{Script=Han}]+|[a-z0-9]+/gu) ?? []) {
    if (/^[a-z0-9]/.test(part)) terms.add(part);
    else for (let i = 1; i < part.length; i++) terms.add(part.slice(i - 1, i + 1));
  }
  return [...terms];
}

export function rankEvidence(items: EvidenceItem[], command: Command, text: string, query = '', scores?: Scores) {
  const words = phrases(text.slice(-220)).filter(term => !['如果', '可以', '就是', '自己', '这个', '一个', '什么', '时候', '孩子', '家长', '有人', '有一', '还有', '已经', '只是', '最后', '开始', '我们', '他们', '突然', '之前', '之后', '怎么', '这样', '那个', '可能'].includes(term));
  const search = query.toLowerCase();
  const keywords = phrases(query);
  const next = nextIntent(text);
  const archive = command === '旧稿' || command === '已发布';
  const schoolwork = !search && !archive && command !== '积累' && command !== '相似' && /作业|上学|放学|书包|练习纸/.test(text);
  const seen = new Set<string>();
  const ranked: { item: EvidenceItem; score: number }[] = [];
  for (const item of items) {
    if (!item.text.trim()) continue;
    if (command === '旧稿' && !fromDraft(item)) continue;
    if (command === '已发布' && item.historyKind !== 'published') continue;
    if (command === '积累' && !item.saved && (item.kind !== 'personal' || item.historyKind)) continue;
    if (!archive && command !== '积累' && command !== '相似' && item.kind !== 'reader') continue;
    const body = item.text.toLowerCase();
    // A parent thread can also contain adults discussing their own work.
    // Keep these discoverable in similarity search, not as how-to evidence for children.
    if (schoolwork && /工作|上班|下班|加班|上司|老板|同事|职场|打工/.test(body) &&
      !/孩子|娃|作业|上学|放学|书包|家长|儿子|女儿|陪写|学习|学校|老师|辅导/.test(body)) continue;
    if (command === '下一段' && text.includes(item.text.trim())) continue;
    const title = item.title.toLowerCase();
    const match = search && (body.includes(search) || title.includes(search) || item.label.includes(search) ||
      (command === '积累' && item.context?.toLowerCase().includes(search)));
    const partial = keywords.filter(word => body.includes(word) || title.includes(word)).length;
    const similarity = scores?.get(item.id);
    // V13 admits semantically close passages even with no shared Chinese bigram.
    const threshold = command === '相似' || archive || command === '积累' ? .48 : .63;
    const semantic = similarity !== undefined && similarity >= threshold;
    if (search && !match && !partial && !semantic) continue;
    if (command in signals && !matchesRole(item, command as keyof typeof signals)) continue;
    const research = [item.context, item.research].filter(Boolean).join(' ').toLowerCase();
    const related = words.reduce((sum, word) =>
      sum + (body.includes(word) ? 4 : research.includes(word) ? 2 : title.includes(word) ? 1 : 0), 0);
    if (!semantic && !search && words.length && !related && !archive && command !== '积累') continue;
    if (!semantic && command === '下一段' && !search && words.length && !words.some(word => body.includes(word) || title.includes(word))) continue;
    const topic = command === '下一段' ? Math.min(related, 12) : related;
    const lexical = partial * 10 + topic;
    const relevance = similarity === undefined ? lexical :
      100 * similarity + Math.min(10, lexical) + (research && semantic ? 2 : 0);
    const score = (item.saved && (related || semantic) ? 3 : 0) + (match ? 100 : 0) + relevance +
      (command === '下一段' && matchesRole(item, next) ? 12 : 0);
    ranked.push({ item, score });
  }
  const sorted = ranked.sort((a, b) => b.score - a.score).flatMap(({ item }) => {
    const key = command === '积累' ? item.id : item.text.trim();
    if (seen.has(key)) return [];
    seen.add(key);
    return [item];
  });
  if (command !== '下一段') return sorted;

  // Reserve different narrative roles and works before filling the rest of the list.
  const lead: EvidenceItem[] = [];
  const different = (item: EvidenceItem) => !lead.some(row => row.title === item.title ||
    row.text.includes(item.text) || item.text.includes(row.text));
  const roles = [next, '反例', '边界', '做法', '追问', '现场'] as const;
  for (const role of new Set(roles)) {
    const item = sorted.find(row => matchesRole(row, role) && different(row));
    if (item) lead.push(item);
    if (lead.length === 3) break;
  }
  for (const item of sorted) {
    if (lead.length === 3) break;
    if (different(item)) lead.push(item);
  }
  return [...lead, ...sorted.filter(item => !lead.some(row => row.text.includes(item.text) || item.text.includes(row.text)))];
}

export type Note = { no: number; paragraphId: string | null; sourceId: string };
export type Binding = { paragraphId: string; sourceId: string };

export function appendNotes(notes: Note[], bindings: Binding[]) {
  const result = [...notes];
  let no = notes.reduce((n, note) => Math.max(n, note.no), 0);
  for (const binding of bindings) {
    if (!result.some(note => note.paragraphId === binding.paragraphId && note.sourceId === binding.sourceId)) {
      result.push({ no: ++no, ...binding });
    }
  }
  return result;
}
