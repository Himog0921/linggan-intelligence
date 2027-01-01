import { borrowPreview } from '../insights/model';
import { matchAngle, titleIntent } from './titleIntent';
import { checkScene } from './titleScenes';
import type { Note } from '../insights/api';
import type { TopicDetail } from '../insights/topicsApi';
import type { Plan } from './api';
import type { Scores } from './evidence/useVectorQuery';
import { fromWork } from './library/candidate';
import { sceneTerms } from './library/model';
import { sharedMotifs } from './library/motifs';
import { readableParagraphs } from './presentation';

const key = (value: string) => value.normalize('NFKC').toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');

const generic = /^(验收稿?|标题|稿件|草稿|未命名|空白|周[一二三四五六日天末]|昨天|时间|时候|一句|突然|好了|一下|早上|晚上|早晨|出门|里面|放进|门前|这一步|一步|容易|家出|办法|试试|孩子|家长|为什么|怎么|方法|分钟|之前|每天|[零一二三四五六七八九十百千万两几\d]+(?:次|遍|步|点|分|分钟|小时|天|周|个|件|句|种)?)$/;
const filler = new Set('儿子 女儿 妈妈 爸爸 父母 老师 调查 一家 建议 一定 分享 感谢 总是 前后 都是 做了 所以 家庭 问题 有效 障碍 困难 坚持 改善 目前 检查 整理 清单 主动 一段 采用 adhd a娃 家有 终于 因为 觉得 坐标 除了 不能 有点 我家 最近 这个 真的是 聊聊 做到 学会 不过 然后 大家 难道 为啥 只是 到底 然而'.split(' '));
const useful = (t:string) => !generic.test(t) && !filler.has(t);

// Existing scene groups connect adjacent expressions, e.g. packing a bag and forgetting things.
// Only use a related lookup when the manuscript actually includes this motif.
const relatedSearches = [
  '丢三落四','忘带','漏题','错别字','写反','识字','阅读障碍','听写','拼音','作文','口算',
  '分心','注意力','拖拉','启动','作业','厌学','社交','情绪','睡眠','用药','诊断','双职工',
];

// A shared motif is a recall hint. For example, "游戏清单" and "作业单" share
// a list motif but describe different actions. Prefer the actual task over the parent topic.
const actions = [
  { specific:/书包|漏项|漏做|忘带|丢三落四|忘交|没交|忘拿|忘了带|忘记带|交作业|补作业|检查作业|作业单|作业清单|回执|漏写|漏掉|核对作业/,
    terms:['书包','忘带','丢三落四','检查作业','交作业','习惯','执行功能','自理能力'],
    adjacent:/提醒孩子|自理能力|自主管理|学习习惯|作业(?:的|自我|自主|学习)?好习惯|执行功能|健忘/, hint:/带齐|收好|清点|物品|自己准备|打包|备齐|上学前|课本/ },
  { specific:/漏字|跳行|漏行|串行|错行|跳字|漏读|读漏|指读|看串/,
    terms:['漏字','跳行','指读','读课文','阅读困难','阅读障碍'], adjacent:/朗读|读课文|阅读困难|阅读障碍|识字/, hint:/跟读|手指|逐行|跟着念|一行/ },
  { specific:/写反|反写|镜像|镜面书写|左右不分/,
    terms:['写反','镜面书写','镜像','书写障碍'], adjacent:/书写|写字|字母|拼音/, hint:/方向|分不清|颠倒/ },
  { specific:/听写|默写|抄写|抄生字/,
    terms:['听写','默写','抄写','抄生字','生字','识字'], adjacent:/生字|识字|汉字|记字/, hint:/记不住|会认|组词|形近/ },
  { specific:/生字|认字|识字|字卡|认读/,
    terms:['生字','听写','默写','识字','认字','抄写'], adjacent:/读写|阅读障碍|写字|汉字|抄写|默写|听写/, hint:/记不住|会认|组词|形近/ },
  { specific:/字(?:写得?|迹)?(?:太|很|特别)?(?:丑|差|乱|难看|潦草)|书写潦草/,
    terms:['字丑','字太丑','字乱','潦草','字难看','写字','练字'], adjacent:/练字|笔画|执笔|握笔|书写训练/, hint:/字帖|比例失衡|出格/ },
  { specific:/磨蹭|启动|拖拉|拖延|动笔|没开始写|不肯写|不愿意写|写得慢|赶作业|才(?:开始)?(?:写|做)作业|作业.{0,12}(?:动不了|拖到最后|赶不完)/,
    terms:['启动','动笔','磨蹭','拖拉','拖延','时间管理','执行功能'], adjacent:/时间管理|执行功能|不催|不用催|主动学习/, hint:/卡住|开工|第一步|开始写|作业本/ },
  { specific:/练字|写字|书写/, terms:['写字','练字','书写'], adjacent:/汉字|握笔|笔画/, hint:/潦草|练习本|字帖|执笔/ },
  { specific:/霸凌|欺负|排挤|被孤立|欺凌/, terms:['霸凌','欺负','孤立','排挤','社交'], adjacent:/社交|人际|同学关系/, hint:/同桌|被打|校内|被骂|被嘲笑/ },
];

const reminder = /(?:不|被|少|别|不用|急着|忍不住|越)催(?!生|眠|化|乳)|催促|催孩子|催了.{0,5}遍/;
const anchors = (text:string) => sharedMotifs(text).map(pattern=>pattern.exec(text)![0]!)
  .filter(t=>t.length >= 2 && t.length <= 7 && useful(t));

export function titleContext(draft: Plan, topic?: TopicDetail) {
  const body = readableParagraphs(draft).map(p => p.text).join('。').slice(0,360);
  const subject = [topic?.decision,topic?.scene,...(topic?.themes ?? []).map(t => t.name)].filter(Boolean).join(' ');
  const focus = [subject,draft.title].filter(Boolean).join('。').toLowerCase();
  const text = [focus,body.toLowerCase()].filter(Boolean).join('。');
  const motifs = sharedMotifs(text).filter(pattern => useful(pattern.exec(text)![0]!));
  const terms = (value:string) => value.toLowerCase().replace(/[写做交补赶]作业/g,' 作业').split(/[，。？！,、｜：\n]/)
    .flatMap(sceneTerms).filter(useful);
  const writing = terms(body);
  const repeated = writing.filter(t => body.split(t).length > 2);
  const main = anchors(focus);
  const intent = titleIntent(focus,body,draft,topic);
  // Do not let an incidental example in the body replace an already identified topic.
  const action = actions.find(a=>a.specific.test(subject)) ?? actions.find(a=>a.specific.test(focus)) ??
    (!main.length && !intent.explicit ? actions.find(a=>a.specific.test(text)) : undefined);
  const reminders = reminder.test(text);
  const focused = new Set([...main,...terms(focus)]);
  const exact = action ? text.match(new RegExp(action.specific,'g')) ?? [] : [];
  const words = [...new Set([...exact,...focused,...anchors(text),...repeated,...writing])];
  const nearby = relatedSearches.filter(t => motifs.some(pattern=>pattern.test(t)));
  const searches = [...new Set([
    ...(action?.terms.slice(0,4) ?? []), ...intent.scene.searches.slice(0,4),
    ...(reminders ? ['催'] : []), ...intent.searches.slice(0,8), ...main,
    ...(action?.terms ?? []), ...intent.scene.searches,...intent.searches,...words.slice(0,4),...nearby,...words,
  ])].slice(0,12);
  return { words, searches, motifs, adjacent:{action,reminders,focused,intent},
    query: [subject.slice(0,50),draft.title.slice(0,25),body.slice(0,72)].filter(Boolean).join('。') };
}

export type TitleNote = Note & { title:string };

export function titleCandidates(notes: Note[], draft: Plan): TitleNote[] {
  const seen = new Set<string>();
  const current = key(draft.title);
  return notes.flatMap(note => {
    const title = note.title?.trim();
    if (!title || !note.ref || seen.has(note.ref) || note.own || !fromWork(note,draft.domain_ref) ||
        note.tier === 'hook_induced' || note.hook === 'CHECKED_HOOK_INDUCED') return [];
    if (!note.workSummary?.evaluation?.featured &&
        !(note.likes != null && Number(note.likes) >= 30 || note.saves != null && Number(note.saves) >= 20)) return [];
    const clean = key(title);
    // Reject scraped counters, placeholders, ad calls to action and emoji-only captions.
    if (/(?:适度使|障碍完|的进)$/.test(title) || /[（(][^()（）]*$/.test(title) ||
        /世界公认|门诊.{0,6}开诊/.test(clean) || ([...title].length >= 19 && /[跟也而却他她又大小学配和的追件]$/.test(title)) ||
        /(?:[，、：]|但是|藏着|而是|却|才不会|(?:，|：).{0,3}[他她大小学跟追配和又]|(?:一次|一直)都在)$/.test(title) ||
        /(?:天才|专治|智商税|永久提升|公认的|百分百|[0-9]+倍|泄露|疗效|领取|宣传手册|活动报名)/.test(clean) ||
        clean === current || clean.length < 3 || (clean.match(/\p{L}/gu)?.length ?? 0) < 2 ||
        /^(?:赞|获赞|点赞|评论|收藏|浏览量|阅读量|播放量)?\d+[万亿千wk]?(?:次|赞|点赞|人赞|收藏|评论|浏览|播放|阅读|次播放|次浏览)?$/.test(clean) ||
        /^(?:广告|推广|商务合作|招募代理|直播预告)|私信(?:领|咨询|购买)|点击(?:购买|下单|领券)|加(?:微信|vx)领|限时抢购/.test(clean) ||
        /^(?:暂无|无标题|暂无标题|标题待补|未命名(?:稿件|笔记)?|默认标题|小红书(?:笔记)?|标题未迁入|undefined|null|untitled)[0-9a-f]*$/.test(clean) ||
        /招募|补剂清单|截止报名|限时免费|神器|好物|带它|有它|靠它|入手|同款|种草|开箱|团购|优惠券|下单|回购|橱窗|链接|首发价|限时优惠|闭眼入|性价比|必入|测评合集|专属折扣|工厂直销|包邮|直播间|购入|购买攻略|薅羊毛|带货|购物车|领福利|省钱攻略|好用到|必备清单/.test(clean) ||
        /^(adhd|adhdlifehack|多动症|注意力|专注力|家长必看|必看|分享|干货|日常|今日分享|收藏|收藏备用|未完待续|第\d+[期集篇])$/.test(clean) ||
        /^(?:https?:\/\/|www\.|@|(?:#[^#\s]+\s*)+$)/i.test(title)) return [];
    seen.add(note.ref);
    return [{ ...note, title }];
  });
}

// Only observed engagement contributes. Log scales keep viral outliers from drowning out the topic.
function engagement(note: Note) {
  const check = note.workSummary?.commentCheck;
  // A verified discussion breaks ties only after the subject and task match.
  const discussion = check?.verifiedRevision && Number(check.verifiedEffective) > 0 ? 1 : 0;
  return [note.likes,note.saves,note.comments].reduce<number>((score,value) =>
    value == null ? score : score + Math.log10(1 + Number(value)), discussion);
}

const broad = /^(?:读写(?:障碍|困难)?|阅读障碍|语文|年级|家长|孩子|a娃|学习|老师|原来|教育|真的|最近|上海|北京|武汉|深圳|之前|怎么|到底|小学|高知|博士|父母|阅读|家庭|小时|成绩|智商|智力|朋友|一个|就是|一直|以前|分享|已经|为什么|自己|可能|现在|当时|时候|明白|好像|这次|只有|[一二三四五六]年级)$/;
const concrete = /作业|试卷|办法|孩子.*(?:不是|练习|家长)|娃.*(?:练习|变化|和解)|改善|进步|不是懒|不是笨|亲子|评估|干预/;

export function rankTitles(notes: TitleNote[], related: Set<string>, words: string[], scores?: Scores, motifs: RegExp[] = [], adjacent?: ReturnType<typeof titleContext>['adjacent'], shortlist?: number) {
  const action = adjacent ? adjacent.action : actions.find(a => words.some(w => a.specific.test(w)));
  const ranked = notes.map(note => {
    const normalized = key(note.title);
    const linked = related.has(note.ref);
    const terms = words.filter(term => normalized.includes(term));
    const scene = motifs.filter(pattern => pattern.test(normalized)).length;
    const similarity = scores?.get(note.ref);
    const focus = terms.filter(t=>adjacent?.focused.has(t)).length;
    // 检查作业的内容和出门核对物品是不同任务。
    const packing = /书包|忘带|忘了带|忘记带|忘拿|丢三落四/;
    const differentTask = packing.test(adjacent?.intent.focus ?? '') && !packing.test(normalized)
      && /检查作业|核对作业/.test(normalized);
    const sameAction = !differentTask && action?.specific.test(normalized);
    const specific = action ? sameAction : (adjacent?.focused.size ? focus > 0 : terms.length > 0);

    const reminds = adjacent?.reminders && reminder.test(normalized);
    const incompatible = /游戏清单|补剂|药物|催眠|催生/.test(normalized);
    const near = !incompatible && action?.adjacent.test(normalized);
    // A high cosine on the parent topic alone must not reintroduce a different task.
    const compatible = !incompatible && action?.hint.test(normalized);
    const semantic = compatible && (shortlist || (similarity != null && similarity >= .66));
    const intent = adjacent?.intent;
    const angle = intent && matchAngle(intent,normalized,borrowPreview(note.workSummary)?.shortAction);
    const detail = intent && checkScene(intent.scene,normalized);
    const targeted = !!intent?.primary.length;
    const linkOnly = linked && !adjacent;
    const relatedAngle = !!angle?.label && (!action || !!sameAction || !!near);
    const offTopic = intent && [
      /采访|新书|海报|学术|读文献|资料推荐|老年人/,
      /高考/,/初中/,/研究生/,/成人|成年|女性/,/英语/,/数学/,/阿斯伯格|自闭|asd/,/治疗|用药/,/游戏/,
    ].some(pattern=>pattern.test(normalized) && !pattern.test(intent.focus));
    // A quote may be an excellent example but its parent title can concern
    // another reader entirely. Never let that link overrule the current task.
    const anchor = terms.some(t=>t.length >= 2 && !broad.test(t) && adjacent?.focused.has(t));
    const fallback = anchor || (specific && !adjacent) || (linked && scene > 0) ||
      (!words.length && !adjacent?.reminders) || (scene > 0 && concrete.test(normalized));
    const relevant = linkOnly || reminds || near || semantic || (action ? sameAction :
      (!offTopic && detail?.task) || (targeted ? !offTopic && relatedAngle : fallback));
    // The attached article may provide a good quote, but the title itself
    // must carry the task and any essential role or setting before promotion.
    const confirms = intent?.scene.task ? detail?.task : targeted ? angle?.direct : anchor && scene > 0;
    const sameTopic = !!(adjacent && !offTopic && !detail?.mismatch && (action ? sameAction : confirms));
    const reason = sameTopic && detail?.label ? detail.label : relatedAngle ? angle.label : undefined;
    const matchKind:'linked'|'specific'|'adjacent' = linked ? 'linked' :
      (sameAction || (!action && (targeted ? anchor && relatedAngle : specific))) ? 'specific' : 'adjacent';
    const priority = linkOnly ? 12 : sameAction ? 10 : relatedAngle ? angle.score :
      reminds ? 3 : near || anchor ? 2 : 0;
    const overlap = action && !adjacent ? terms.length + scene : (anchor ? 2 : 0) + Math.min(2,focus) + Number(linked) +
      Number(concrete.test(normalized)) + (similarity == null ? 0 : 2 * similarity);
    return { note, normalized, linked, priority, overlap, relevant, reason, matchKind, sameTopic,
      quality:engagement(note) + (action && similarity != null ? 30 * similarity : 0) };
  }).filter(row => row.relevant)
    .sort((a,b) => Number(b.sameTopic)-Number(a.sameTopic) || b.priority - a.priority || b.overlap - a.overlap || b.quality - a.quality);
  const titles = new Set<string>();
  const unique = ranked.filter(({normalized}) => {
    const signature = normalized.replace(/系统性/g,'系统').replace(/(?:adhd|a娃)(?=最)/g,'').replace(/最(?:严重|难)的?/g,'最');
    if (titles.has(signature)) return false;
    titles.add(signature);
    return true;
  });
  // Show a different route before a fourth variation of the same idea.
  const angles = new Set<string>();
  const first = unique.filter(row => {
    if (!row.reason || row.priority < 4 || angles.has(row.reason)) return false;
    angles.add(row.reason);
    return true;
  });
  const diverse = action || !first.length ? unique : [...first,...unique.filter(row=>!first.includes(row))];
  diverse.sort((a,b)=>Number(b.sameTopic)-Number(a.sameTopic));
  const counts = new Map<string,number>();
  const selected = diverse.filter(row=>{
    if (shortlist || action || !row.reason || row.linked) return true;
    const count = counts.get(row.reason) ?? 0;
    counts.set(row.reason,count+1);
    return count < 3 || row.matchKind === 'specific';
  });
  const limit = shortlist ?? Math.min(6,4 + unique.filter(row => row.linked).length);
  return selected.slice(0,limit).map(({note,matchKind,reason,sameTopic}) => ({...note,matchKind,reason,sameTopic}));
}
