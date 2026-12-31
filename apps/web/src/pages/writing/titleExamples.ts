import type { Note } from '../insights/api';
import type { TopicDetail } from '../insights/topicsApi';
import type { Plan } from './api';
import type { Scores } from './evidence/useVectorQuery';
import { fromWork } from './library/candidate';
import { sceneTerms } from './library/model';
import { sharedMotifs } from './library/motifs';
import { readableParagraphs } from './presentation';

const key = (value: string) => value.normalize('NFKC').toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');

const generic = /^(验收|标题|稿件|草稿|未命名|空白|周[一二三四五六日天末]|昨天|时间|时候|一句|突然|好了|一下|早上|晚上|早晨|出门|里面|放进|门前|这一步|一步|容易|家出|办法|试试|孩子|家长|为什么|怎么|方法|分钟|之前|每天|[零一二三四五六七八九十百千万两几\d]+(?:次|遍|步|点|分|分钟|小时|天|周|个|件|句|种)?)$/;

// Existing scene groups connect adjacent expressions, e.g. packing a bag and forgetting things.
// Only use a related lookup when the manuscript actually includes this motif.
const relatedSearches = [
  '丢三落四','忘带','漏题','错别字','写反','识字','阅读障碍','听写','拼音','作文','口算',
  '分心','注意力','拖拉','启动','作业','厌学','社交','情绪','睡眠','用药','诊断','双职工',
];

export function titleContext(draft: Plan, topic?: TopicDetail) {
  const body = readableParagraphs(draft).map(p => p.text).join('。').slice(0,360);
  const subject = [topic?.decision,topic?.scene,...(topic?.themes ?? []).map(t => t.name)].filter(Boolean).join(' ');
  const text = [subject,draft.title,body].filter(Boolean).join('。').toLowerCase();
  const motifs = sharedMotifs(text).filter(pattern => !generic.test(pattern.exec(text)![0]!));
  const anchors = motifs.map(pattern => pattern.exec(text)![0]!).filter(t => t.length >= 2 && t.length <= 7);
  // Use all sentences, not just the first five tokens returned for a long paragraph.
  const terms = (value:string) => value.toLowerCase().replace(/[写做交补赶]作业/g,' 作业').split(/[，。？！,\n]/)
    .flatMap(sceneTerms).filter(t => !generic.test(t));
  const writing = terms(body);
  const repeated = writing.filter(t => body.split(t).length > 2);
  const words = [...new Set([...anchors,...repeated,...terms(subject),...terms(draft.title),...writing])];
  const nearby = relatedSearches.filter(t=>!words.includes(t) && motifs.some(pattern=>pattern.test(t)));
  // Expand a sparse scene into adjacent skills, without giving them direct-match weight.
  const skills = [
    { when:/书包|漏项|漏做|忘带|丢三落四|检查作业|忘交|收拾|忘了带/, terms:['执行功能','习惯'], match:/执行功能|生活自理|自理能力|整理|自主管理|时间管理|好习惯|学习习惯|养成.{0,5}习惯|习惯.{0,5}养成|不催|少催|别催|不用催|粗心|健忘/ },
    { when:/漏字|跳行|漏行|串行|漏读/, terms:['阅读','识字'], match:/阅读|朗读|指读|识字|认字/ },
    { when:/磨蹭|启动困难|拖拉|拖延/, terms:['时间管理','执行功能'], match:/时间管理|执行功能|不催|不用催|主动学习/ },
  ].find(skill => skill.when.test(text));
  const searches = [...new Set([...words.slice(0,1),...nearby.slice(0,2),...(skills?.terms ?? []),...words])].slice(0,5);
  return { words, searches, motifs, adjacent:skills?.match, query: [subject.slice(0,50),draft.title.slice(0,25),body.slice(0,72)].filter(Boolean).join('。') };
}

export type TitleNote = Note & { title:string };

export function titleCandidates(notes: Note[], draft: Plan, related = new Set<string>()): TitleNote[] {
  const seen = new Set<string>();
  const current = key(draft.title);
  return notes.flatMap(note => {
    const title = note.title?.trim();
    if (!title || !note.ref || seen.has(note.ref) || note.own || !fromWork(note,draft.domain_ref) ||
        note.tier === 'hook_induced' || note.hook === 'CHECKED_HOOK_INDUCED') return [];
    if (!related.has(note.ref) && note.likes != null && note.saves != null &&
        Number(note.likes) < 30 && Number(note.saves) < 20) return [];
    const clean = key(title);
    // Reject scraped counters, placeholders, ad calls to action and emoji-only captions.
    if (clean === current || clean.length < 3 || (clean.match(/\p{L}/gu)?.length ?? 0) < 2 ||
        /^(?:赞|获赞|点赞|评论|收藏|浏览量|阅读量|播放量)?\d+[万亿千wk]?(?:次|赞|点赞|人赞|收藏|评论|浏览|播放|阅读|次播放|次浏览)?$/.test(clean) ||
        /^(?:广告|推广|商务合作|招募代理|直播预告)|私信(?:领|咨询|购买)|点击(?:购买|下单|领券)|加(?:微信|vx)领|限时抢购/.test(clean) ||
        /^(?:暂无|无标题|暂无标题|标题待补|未命名(?:稿件|笔记)?|默认标题|小红书(?:笔记)?|标题未迁入|undefined|null|untitled)[0-9a-f]*$/.test(clean) ||
        /神器|好物|带它|有它|靠它|入手|同款|种草|开箱|团购|优惠券|下单|回购|橱窗|链接|首发价|限时优惠|闭眼入|性价比|必入|测评合集|专属折扣|工厂直销|包邮|直播间|购入|购买攻略|薅羊毛|带货|购物车|领福利|省钱攻略|好用到|必备清单/.test(clean) ||
        /^(adhd|adhdlifehack|多动症|注意力|专注力|家长必看|必看|分享|干货|日常|今日分享|收藏|收藏备用|未完待续|第\d+[期集篇])$/.test(clean) ||
        /^(?:https?:\/\/|www\.|@|(?:#[^#\s]+\s*)+$)/i.test(title)) return [];
    seen.add(note.ref);
    return [{ ...note, title }];
  });
}

// Only observed engagement contributes. Log scales keep viral outliers from drowning out the topic.
function engagement(note: Note) {
  return [note.likes,note.saves,note.comments].reduce<number>((score,value) =>
    value == null ? score : score + Math.log10(1 + Number(value)), 0);
}

export function rankTitles(notes: TitleNote[], related: Set<string>, words: string[], scores?: Scores, motifs: RegExp[] = [], adjacent?: RegExp, shortlist?: number) {
  const ranked = notes.map(note => {
    const normalized = key(note.title);
    const hits = words.filter(term => normalized.includes(term)).length;
    const scene = motifs.filter(pattern => pattern.test(normalized)).length;
    const similarity = scores?.get(note.ref);
    return { note, normalized, linked:related.has(note.ref), hits:hits + scene, similarity, adjacent:adjacent?.test(normalized),
      quality:engagement(note) + (similarity == null ? 0 : 30 * similarity) };
  }).filter(row => shortlist || row.linked || !words.length || row.hits > 0 || row.adjacent || (row.similarity != null && row.similarity >= .60))
    .sort((a,b) => Number(b.linked) - Number(a.linked) || b.hits - a.hits || Number(!!b.adjacent) - Number(!!a.adjacent) || b.quality - a.quality);
  const titles = new Set<string>();
  const unique = ranked.filter(({normalized}) => {
    if (titles.has(normalized)) return false;
    titles.add(normalized);
    return true;
  });
  // V13 adds four references to attached originals, up to six rows altogether.
  return unique.slice(0, shortlist ?? Math.min(6,4 + unique.filter(row => row.linked).length)).map(row => row.note);
}
