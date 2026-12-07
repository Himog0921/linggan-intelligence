// 机会卡 v2 演示数据：全部为示例，不是真实评论。复刻时由接口返回同形数据替换。
/* ---------- 词汇（全页唯一来源） ---------- */
export type Kind = 'none' | 'weak' | 'ext' | 'ours';
export type Status = 'todo' | 'writing' | 'published' | 'hit' | 'miss';
export type Tone = 'success' | 'danger' | 'warning' | 'unknown' | 'info' | undefined;
export const KIND: Record<Kind, string> = { none: '无人回答', weak: '回答不够好', ext: '外部爆款可改编', ours: '我方爆款可复用' };
export const STATUS: Record<Status, [string, Tone]> = {
  todo: ['待领取', 'unknown'], writing: ['写作中', 'info'], published: ['已发布', 'info'], hit: ['命中', 'success'], miss: ['未命中', undefined],
};
/** 每个原因都写明它会改什么，纠正者才知道后果。 */
export const REASONS: [string, string][] = [
  ['问题归并错了', '退回评论研究重新归并'],
  ['不是目标人群', '调整入选资格'],
  ['角度不合适', '只重新生成角度，问题保留在候补'],
  ['近期做过类似选题', '延长这个问题的冷却期'],
  ['其他', '记录说明，供下次调整规则时参考'],
];

/* ---------- 时间口径 ---------- */
export const WEEK = { label: '第 49 周', range: '11 月 30 日—12 月 6 日', picked: '11 月 30 日（周一）06:00', next: '12 月 7 日（周一）06:00' };
export const QUOTA = 8;
/** 数据截至时间（上海时间），示例值。 */
export const AS_OF = '2026/12/06 18:39';
/** 同期其他选题来源（外部爆款改写、我方复用）的命中率，示例值。 */
export const OTHER_SOURCE_RATE = 24;

export interface Voice { text: string | null; likes: number | null; work: string }
export interface ExtWork { title: string; author: string; likes: number; match: string; source: 'ai' | 'human'; quote: string }
export interface Opportunity {
  id: string; rank: number; problem: string; kind: Kind; total: number; recent: number; works: number;
  existing: string; why: string; status: Status; owner?: string; reads?: string; lastPicked: string;
  backfillFor?: string;
  voices: Voice[]; external: ExtWork[]; ours: { title: string; reads: string; week: string }[];
  angles: { title: string; why: string; cite: string }[]; history: [string, string, string][];
}

export const PICKS: Opportunity[] = [
  { id: 'o1', rank: 1, problem: '孩子写作业一小时只写三行，家长怎么陪才不崩溃', kind: 'ext', total: 186, recent: 41, works: 23, existing: '外部 6 篇回答，最高 1,240 赞；我方没做过', why: '外部最高 1,240 赞的回答是老师视角，没有家长视角；近 30 天新增提及最多。', status: 'hit', owner: '小林', reads: '6,800', lastPicked: '从未入选',
    voices: [{ text: '每天晚上都是一场战争，他坐下五分钟就开始玩橡皮，我吼完他哭，我也哭。', likes: 892, work: '写作业到底该不该陪' }, { text: '试过番茄钟，他盯着钟看了二十分钟，一个字没写。', likes: 431, work: 'ADHD 孩子的专注力训练' }, { text: '老师说在学校还行，一到家就完全写不进去，是不是我的问题？', likes: 266, work: '家庭作业时间怎么安排' }],
    external: [{ title: 'ADHD 孩子写作业，我用了这 3 个办法', author: '小树妈妈的成长记', likes: 1240, match: '直接回答', source: 'ai', quote: '把作业拆成 10 分钟一块，每块结束让他自己打勾。' }, { title: '陪写作业不吼的秘诀', author: '陪读的周老师', likes: 388, match: '部分回答', source: 'ai', quote: '先约定好，写完一项就可以起来喝水。' }],
    ours: [], angles: [{ title: '别再陪写了：作业拆成 10 分钟一格之后，我家晚上安静了', why: '对应原声里“坐下五分钟就开始玩”', cite: '他坐下五分钟就开始玩橡皮' }, { title: '不是孩子懒：写不进去的那一个小时，他在经历什么', why: '回应家长的自责', cite: '是不是我的问题？' }], history: [] },
  { id: 'o2', rank: 2, problem: '老师反映上课坐不住，要不要告诉老师孩子在做评估', kind: 'none', total: 94, recent: 28, works: 11, existing: '外部没有回答；我方没做过', why: '已采集作品里没人回答；提及集中在开学季，近 30 天新增第 2。', status: 'writing', owner: '阿青', lastPicked: '从未入选',
    voices: [{ text: '纠结了一个月要不要跟班主任说，怕孩子被贴标签。', likes: 512, work: '开学第一个月' }, { text: null, likes: null, work: '家校沟通' }, { text: '有没有人教教怎么开口，我每次打好的字都删掉。', likes: 147, work: '被老师约谈之后' }],
    external: [], ours: [], angles: [{ title: '要不要告诉老师？我把和班主任的那次谈话写下来了', why: '直接回答“怎么开口”', cite: '我每次打好的字都删掉' }, { title: '怕孩子被贴标签的家长，先看这三条', why: '回应“被贴标签”的顾虑', cite: '怕孩子被贴标签' }], history: [] },
  { id: 'o3', rank: 3, problem: '孩子总说没人跟他玩，被同学孤立了怎么办', kind: 'none', total: 77, recent: 22, works: 9, existing: '外部没有回答；我方没做过', why: '已采集作品里没人回答；单条原声 644 赞，共鸣强。', status: 'writing', owner: '小周', lastPicked: '从未入选',
    voices: [{ text: '放学接他，他说今天又是一个人吃饭。', likes: 644, work: '孩子的社交' }, { text: '他太急了，别人还没说完他就抢话，慢慢大家都不带他。', likes: 301, work: 'ADHD 与同伴关系' }],
    external: [], ours: [], angles: [{ title: '“今天又是一个人吃饭”：我陪孩子练了三周的轮流说话', why: '从一个具体场景切入', cite: '他说今天又是一个人吃饭' }], history: [] },
  { id: 'o4', rank: 4, problem: '情绪一上来就摔东西，事后又哭着道歉', kind: 'ours', total: 151, recent: 19, works: 17, existing: '外部 4 篇回答，最高 860 赞；我方第 44 周发过 1 篇，阅读 8,200', why: '我方第 44 周同题阅读 8,200，冷却期已过，换场景复用。', status: 'published', owner: '小林', reads: '2,100', lastPicked: '第 44 周',
    voices: [{ text: '摔完东西他自己也吓到了，抱着我说妈妈对不起。', likes: 733, work: '孩子发脾气怎么办' }, { text: '我分不清是叛逆还是控制不住。', likes: 289, work: '情绪调节' }],
    external: [{ title: '孩子发脾气的 4 个阶段', author: '儿童心理科普小站', likes: 860, match: '直接回答', source: 'human', quote: '先等情绪过去，再谈规则。' }],
    ours: [{ title: '他不是故意摔的：情绪刹车这件事', reads: '阅读 8,200', week: '第 44 周' }], angles: [{ title: '他摔完东西哭着道歉的那一刻，我做对了一件事', why: '复用第 44 周的核心，换一个场景', cite: '抱着我说妈妈对不起' }], history: [['第 44 周', '他不是故意摔的：情绪刹车这件事', '命中 · 阅读 8,200']] },
  { id: 'o5', rank: 5, problem: '早上出门磨蹭，每天为穿衣洗漱吵一架', kind: 'weak', total: 63, recent: 15, works: 8, existing: '外部 3 篇回答，最高 140 赞；我方没做过', why: '已有回答都没过 200 赞，原声里“流程图不管用”没人回应。', status: 'published', owner: '阿青', reads: '1,350', lastPicked: '从未入选',
    voices: [{ text: '七点起床，七点五十还穿着一只袜子。', likes: 418, work: '早上出门' }, { text: '贴了流程图，他看都不看。', likes: 175, work: '时间管理' }],
    external: [{ title: '晨间流程表免费下载', author: '规划控妈妈', likes: 140, match: '部分回答', source: 'ai', quote: '把每一步画成图贴在门上。' }], ours: [], angles: [{ title: '流程图没用？我们家把早上改成了“三个闹钟”', why: '回应“流程图不看”', cite: '他看都不看' }], history: [] },
  { id: 'o6', rank: 6, problem: '二胎家庭，老大是 ADHD，老二觉得不公平', kind: 'none', total: 41, recent: 12, works: 6, existing: '外部没有回答；我方没做过', why: '已采集作品里没人回答；提及人数不多但持续出现。', status: 'todo', lastPicked: '从未入选',
    voices: [{ text: '老二说你们只管哥哥，我听了很难受。', likes: 356, work: '二胎家庭' }, { text: '精力全在老大身上，老二懂事得让人心疼。', likes: 198, work: '兄弟姐妹' }],
    external: [], ours: [], angles: [{ title: '“你们只管哥哥”：我给老二留了每天 15 分钟', why: '给出可执行的做法', cite: '你们只管哥哥' }], history: [] },
  { id: 'o8', rank: 8, problem: '考试前一晚复习不进去，越催越坐不住', kind: 'ext', total: 57, recent: 14, works: 7, existing: '外部 5 篇回答，最高 2,030 赞；我方没做过', why: '外部 2,030 赞的爆款是学生视角，改成家长视角试新。', status: 'published', owner: '小周', reads: '980', lastPicked: '从未入选',
    voices: [{ text: '明天就考试了，他在桌前转了一晚上笔。', likes: 401, work: '考前复习' }, { text: '我越着急他越烦，最后两个人都崩了。', likes: 230, work: '考试焦虑' }],
    external: [{ title: '考前一晚这样复习，效率翻倍', author: '学霸学姐笔记', likes: 2030, match: '部分回答', source: 'ai', quote: '只复习错题本里的前十题。' }], ours: [], angles: [{ title: '考前一晚，我收起了所有试卷，只留了十道错题', why: '把外部爆款改成家长视角', cite: '他在桌前转了一晚上笔' }], history: [] },
  { id: 'o9', rank: 9, backfillFor: '补习班要不要报', problem: '周末带出去玩也会失控，怎么提前约定规则', kind: 'weak', total: 38, recent: 9, works: 5, existing: '外部 2 篇回答，最高 96 赞；我方没做过', why: '递补：第 7 名「补习班要不要报」的草稿被内容护栏拦下。已有回答都没过 200 赞。', status: 'todo', lastPicked: '从未入选',
    voices: [{ text: '商场里一转眼就跑没了，吓出一身汗。', likes: 287, work: '带娃出门' }, { text: '出门前说好的规则，到了门口就忘。', likes: 122, work: '规则感' }],
    external: [{ title: '出门前的 3 个约定', author: '小羊爸爸育儿', likes: 96, match: '部分回答', source: 'ai', quote: '约定好集合点和暗号。' }], ours: [], angles: [{ title: '出门前说好的规则为什么到门口就忘？试试“手掌约定”', why: '把约定做成随身可见', cite: '到了门口就忘' }], history: [] },
];
/** 候补：配额外按排名排队，可被自动递补。 */
export const QUEUE: Opportunity[] = [
  { id: 'o10', rank: 10, problem: '被诊断后，要不要告诉孩子本人', kind: 'none', total: 49, recent: 8, works: 6, existing: '外部没有回答；我方没做过', why: '', status: 'todo', lastPicked: '从未入选',
    voices: [{ text: '他问我为什么要去医院，我不知道怎么回答。', likes: 233, work: '确诊之后' }], external: [], ours: [], angles: [{ title: '我怎么跟 8 岁的儿子解释“你的大脑有点不一样”', why: '直接回答“怎么开口”', cite: '我不知道怎么回答' }], history: [] },
  { id: 'o11', rank: 11, problem: '睡前磨蹭到十一点，第二天起不来', kind: 'weak', total: 47, recent: 7, works: 5, existing: '外部 2 篇回答，最高 120 赞；我方没做过', why: '', status: 'todo', lastPicked: '从未入选',
    voices: [{ text: '洗个澡能洗一个小时，催一次磨蹭十分钟。', likes: 198, work: '睡前流程' }], external: [{ title: '睡前流程表', author: '早睡妈妈', likes: 120, match: '部分回答', source: 'ai', quote: '九点之后只做三件事。' }], ours: [], angles: [{ title: '睡前一小时，我把“催”换成了一个沙漏', why: '回应“催一次磨蹭十分钟”', cite: '催一次磨蹭十分钟' }], history: [] },
];
export const NOT_ELIGIBLE: [string, string, number][] = [
  ['补习班要不要报', '内容护栏拦截：草稿逐字引用了评论原文', 55],
  ['孩子沉迷平板，一收就发脾气', '冷却中：第 47 周已发布', 212],
  ['吃饭要喊十遍才上桌', '没有通过引文校验的角度', 58],
];

/* ---------- 往期（近 4 周）---------- */
export type Past = [string, Kind, string, 'hit' | 'miss' | 'void', string];
export const PAST: Record<string, { range: string; rows: Past[] }> = {
  w48: { range: '11 月 23 日—29 日', rows: [['孩子撒谎越来越熟练怎么办', 'none', '小林', 'hit', '7,400'], ['写完作业不检查，错一片', 'weak', '阿青', 'miss', '2,300'], ['药物以外还能做什么', 'ext', '小周', 'miss', '3,900'], ['和爷爷奶奶的教育分歧', 'none', '小林', 'hit', '5,600'], ['孩子说“我就是笨”', 'ours', '阿青', 'miss', '4,100'], ['开家长会被点名', 'none', '小周', 'miss', '1,800'], ['兴趣班坚持不下来', 'weak', '小林', 'miss', '2,700'], ['寒假作业怎么规划', 'ext', '—', 'void', '—']] },
  w47: { range: '11 月 16 日—22 日', rows: [['孩子沉迷平板，一收就发脾气', 'ext', '阿青', 'hit', '9,100'], ['丢三落四，文具一周丢一套', 'weak', '小林', 'miss', '3,200'], ['被老师约谈怎么应对', 'none', '小周', 'hit', '5,300'], ['孩子在外面乖、在家闹', 'none', '阿青', 'miss', '2,900'], ['怎么判断是不是 ADHD', 'ext', '小林', 'hit', '12,600'], ['兄弟俩天天打架', 'weak', '小周', 'miss', '1,400'], ['做事三分钟热度', 'ours', '阿青', 'miss', '4,700'], ['周末作息全乱', 'weak', '小林', 'miss', '2,000']] },
  w46: { range: '11 月 9 日—15 日', rows: [['上课总被点名批评', 'none', '小周', 'hit', '6,200'], ['写字慢、字又丑', 'weak', '阿青', 'miss', '3,300'], ['孩子总打断别人说话', 'ext', '小林', 'miss', '4,400'], ['确诊后要不要吃药', 'ext', '—', 'void', '—'], ['父母一个严一个松', 'none', '小周', 'hit', '5,900'], ['玩游戏输了就崩溃', 'weak', '阿青', 'miss', '2,600'], ['作业拖到半夜', 'ours', '小林', 'miss', '4,800'], ['孩子说没人喜欢他', 'none', '小周', 'miss', '3,100']] },
  w45: { range: '11 月 2 日—8 日', rows: [['孩子一被批评就大哭', 'none', '阿青', 'hit', '8,300'], ['做题粗心漏看条件', 'weak', '小林', 'miss', '2,200'], ['课外班越报越多', 'ext', '小周', 'miss', '3,600'], ['孩子总忘带作业本', 'weak', '阿青', 'hit', '5,100'], ['老师建议去医院看看', 'none', '小林', 'hit', '7,700'], ['早上叫不醒', 'ours', '小周', 'miss', '4,200'], ['不愿意去学校', 'none', '阿青', 'miss', '3,900'], ['买东西一定要立刻买', 'weak', '小林', 'miss', '1,600']] },
};
export const WEEKS = (['w45', 'w46', 'w47', 'w48'] as const).map(key => {
  const rows = PAST[key].rows;
  return { key, label: `第 ${key.slice(1)} 周`, picked: rows.length, published: rows.filter(r => r[3] !== 'void').length, hit: rows.filter(r => r[3] === 'hit').length };
});


export const ALL: readonly Opportunity[] = [...PICKS, ...QUEUE];
export const byId = new Map(ALL.map(o => [o.id, o]));

/** 被内容护栏拦下的原入选（已撤回，不在列表里）。 */
export const BLOCKED = { problem: '补习班要不要报', recent: 10, total: 55 };
/**
 * 统一排序规则（唯一来源）：近 30 天新增提及人数降序，相同时按累计提及人数降序。
 * 机会类型不参与排序。排名在全部合格问题里计算，前 QUOTA 名入选，其余进入候补。
 */
export const RANK_RULE = '按近 30 天新增提及人数排序，相同时比累计提及人数';
const ranked = [...ALL.map(o => ({ key: o.id, recent: o.recent, total: o.total })), { key: 'blocked', ...BLOCKED }]
  .sort((a, b) => b.recent - a.recent || b.total - a.total);
ranked.forEach((r, i) => { const o = byId.get(r.key); if (o) o.rank = i + 1; });
export const BLOCKED_RANK = ranked.findIndex(r => r.key === 'blocked') + 1;

/** 已有内容的结构化事实，「为什么选它」与卡片摘要都从这里取。 */
export function supplyOf(o: Opportunity) {
  const ext = /外部 (\d+) 篇回答，最高 ([\d,]+) 赞/.exec(o.existing);
  return { extCount: ext ? Number(ext[1]) : 0, extTop: ext ? Number(ext[2].replace(/,/g, '')) : null,
    oursCount: o.ours.length, oursTop: o.ours[0]?.reads ?? null };
}

/* ---------- 详情列表的示例数据（评论、涉及作品）---------- */
export interface CommentRow { text: string | null; likes: number | null; work: string; date: string }
export interface WorkRow { title: string; author: string; likes: number | null; mentioners: number; answer: '直接回答' | '部分回答' | '没有回答' | '尚未判断' }
/** 近 30 天的起点（含）：数据截至 2026-12-06。 */
export const RECENT_FROM = '2026-11-07';

const EXTRA_COMMENTS: Record<string, CommentRow[]> = {
  o1: [
    { text: '我家也是，写一个字擦三遍，一晚上就耗在橡皮上。', likes: 214, work: '写作业到底该不该陪', date: '2026-11-28' },
    { text: '陪写我会忍不住吼，不陪他就完全不动，太难了。', likes: 188, work: '陪写作业不吼的秘诀', date: '2026-11-25' },
    { text: '老师让家长签字，可我签的时候作业才写了一半。', likes: 120, work: '家庭作业时间怎么安排', date: '2026-11-19' },
    { text: '试了拆小块，前两天有用，第三天又不行了。', likes: 97, work: 'ADHD 孩子写作业，我用了这 3 个办法', date: '2026-11-30' },
    { text: '每天写到十点，第二天早上又起不来，恶性循环。', likes: 85, work: '写作业到底该不该陪', date: '2026-10-21' },
    { text: '他说一看到一整页题就头大，根本不知道从哪开始。', likes: 66, work: 'ADHD 孩子的专注力训练', date: '2026-12-02' },
    { text: null, likes: null, work: '家庭作业时间怎么安排', date: '2026-10-30' },
    { text: '有没有人试过让孩子站着写？我家这样反而快一点。', likes: 41, work: '陪写作业不吼的秘诀', date: '2026-11-12' },
    { text: '奶奶陪的时候就写得快，我陪就磨蹭，不知道为什么。', likes: 37, work: '写作业到底该不该陪', date: '2026-10-15' },
  ],
};
const DATES = ['2026-12-01', '2026-11-26', '2026-11-18', '2026-11-03', '2026-10-27'];
export function commentsOf(o: Opportunity): CommentRow[] {
  const base = o.voices.map((v, i) => ({ text: v.text, likes: v.likes, work: v.work, date: DATES[i % DATES.length] }));
  return [...base, ...(EXTRA_COMMENTS[o.id] ?? [])];
}

const EXTRA_WORKS: Record<string, WorkRow[]> = {
  o1: [
    { title: '写作业到底该不该陪', author: '陪娃成长日记', likes: 3200, mentioners: 61, answer: '没有回答' },
    { title: 'ADHD 孩子写作业，我用了这 3 个办法', author: '小树妈妈的成长记', likes: 1240, mentioners: 38, answer: '直接回答' },
    { title: '家庭作业时间怎么安排', author: '学习规划师 Amy', likes: 860, mentioners: 27, answer: '部分回答' },
    { title: 'ADHD 孩子的专注力训练', author: '儿童发展研究所', likes: 540, mentioners: 22, answer: '部分回答' },
    { title: '陪写作业不吼的秘诀', author: '陪读的周老师', likes: 388, mentioners: 19, answer: '部分回答' },
    { title: '一年级家长的崩溃瞬间', author: '新手妈妈小雨', likes: null, mentioners: 9, answer: '尚未判断' },
  ],
};
export function worksOf(o: Opportunity): WorkRow[] {
  if (EXTRA_WORKS[o.id]) return EXTRA_WORKS[o.id];
  const titles = [...new Set(o.voices.map(v => v.work))];
  return titles.map((title, i) => ({ title, author: '示例作者', likes: 300 - i * 80, mentioners: Math.max(2, Math.round(o.total / (titles.length + 1)) - i * 3), answer: '没有回答' as const }));
}
