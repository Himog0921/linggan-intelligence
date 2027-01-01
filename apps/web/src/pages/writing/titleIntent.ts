import type { TopicDetail } from '../insights/topicsApi';
import type { Plan } from './api';
import { titleScenes } from './titleScenes';

// A question a parent is trying to answer, and the neighbouring angle it is
// reasonable to borrow when a peer hasn't covered that exact question.
type Angle = [label:string, query:RegExp, search:string, direct:RegExp, neighbour?:RegExp];
const copying:Angle = ['认字与抄写', /抄|生字|默写|听写|识字|认字|认写|记字|写错/, '生字 抄写 默写 识字 不认识字',
  /生字|听写|抄写|默写|不认识字/, /字卡|记字|写反/];
const angles:Angle[] = [
  ['老师建议检查', /幼儿园.*(?:暗示|检查|医院)|老师.*(?:暗示|检查|评估|门诊|医院)/, '幼儿园 老师建议 班主任 检查 评估',
    /(?:老师|班主任).*(?:检查|评估|门诊|医院)/, /老师.*沟通/],
  ['家校协商', /学校.*支持|老师|家校|减免作业|被叫家长|约谈/, '老师 沟通 学校 班主任 劝退',
    /老师.*(?:支持|管不了|关照|沟通|劝退|小作文|照顾|理解|对话)|家校|学校.*(?:支持|安排)|班主任.*建议/, /确诊.*老师|老师.*(?:管教|检查|休学|投诉)|课堂安排/],
  ['陪写冲突', /辅导|陪.{0,8}(?:学|写作业)|陪读(?!写)|陪娃|教不|破防|费妈|折磨|痛哭|吵架|鸡飞狗跳|操碎|吼娃/, '辅导作业 陪写 陪伴写作业 双职工 和解',
    /陪写|辅导作业|陪伴写作业|陪读生活|作业.*(?:吼|崩溃|生气|焦虑)/, /和解(?!决|释|析|读|答|题)|家长.*心态|娃.*逼成/],
  ['伴侣关系', /夫妻|亲密关系|婚姻/, '夫妻 亲密关系 婚姻', /夫妻|亲密关系|婚姻/],
  ['奖励机制', /多巴胺|即时奖[励赏]|做完.*奖励/, '奖励 多巴胺', /奖励.*(?:用|效果)|多巴胺.*(?:快乐|奖励)/],
  ['父母示范', /见识|生活半径|父母.*榜样|模仿大人/, '模仿 榜样', /模仿|榜样/],
  ['年龄变化', /随.*年龄|长大.*(?:会|好)|年龄.*逆转/, '年龄 长大了', /分年龄段|长大.*好|随.*年龄/],
  ['家庭分工', /夫妻|老公|婚姻|双职工|下班|除了工作/, '双职工 爸爸 夫妻 老公', /双职工|夫妻|老公|分工/, /爸爸.*孩子|娃.*爸爸|陪写作业/],
  ['父母经历', /高知(?!妈妈.*(?:聊|一番话))|博士(?!朋友)|985|本硕|名校|[大旦]毕业|学历|学霸父母/, '高知 博士 清华 学霸父母 学历',
    /高知家庭|(?:博士后?|清华|北大|名校|硕士|学霸).{0,4}(?:爸|妈|父母|家长)|父母.*学历/, /清华老a|爸.*思维|妈妈.*送入|家庭.*托举/],
  ['对话转折', /聊天|聊[完到过]|朋友|一番话|点醒|去.{0,8}(?:家|拜访)|见识/, '聊了 对话 点醒 导师 有话说',
    /(?:和|跟).*(?:聊|谈)|医生.*点醒|一场对话/, /点醒.*父母|(?:爸|妈).*有话说|真心话.*小时候/],
  ['家庭资源', /铺路|托举|社交.*(?:养|资源)|培养|生活半径|见识|家庭.*资源/, '托举 普通家庭 陪跑 家庭 资源',
    /托举|家庭.*(?:规划|教育|支持)|学习资源/, /陪跑.*抓什么|妈妈.*送入|爸爸.*治疗之路/],
  ['学习取舍', /低配|周末|教辅|抓什么|主次|低年级|一二年级|三上|三年级前|关键期|十岁之?前|教育压力|逃离.*教育|除了玩|晚间安排/, '周末 抓什么 放学后 补课 放什么 小学阶段',
    /周末.*(?:安排|计划|陪|课|遛娃|减负)|抓什么|放什么|补课|放学后.*作业|课余安排/, /家长.*做到|小学.*(?:建议|经验)|双职工.*陪写/],
  ['试卷与成绩', /分数|语文.*(?:差|考|跟不上|不及格|释怀|学不好)|[0-9]多?分|试卷|成绩|卷子/, '语文 试卷 成绩差 卷子 释怀',
    /语文.*(?:试卷|成绩|分数|不及格)|卷子|考试.*写不完|成绩.*(?:落后|笨)/, /成绩差.*(?:笨|书写)|(?:数学|语文).*释怀|在意.*成绩|阅读理解.*困难/],
  copying,
  ['书写变化', /练字|书写|字迹|字丑|写字/, '练字 书写 进步 字丑 写字',
    /练字|字迹|字丑|书写.*(?:进步|逆袭|练习|训练)|写字.*不好/, /愿意动笔|写字.*慢/],
  ['课程选择', /课程|换.*(?:学习|老师)|网红|网课|家教|补习|一对一|线上|1v1|刷题|补少了/, '一对一 补课 刷题 网课 线上',
    /一对一|刷题|补课|补习|网课/, /抓什么|练字.*没用|别抄写/],
  ['识别误解', /笨|智障|不努力|不认真|错怪|聪明|智力|(?<!高)智商|误解|懒惰/, '不是笨 不是懒 努力 笨小孩 不一定是 智力测试',
    /不是笨|不是懒|不一定是笨|真的尽力|不笨|智力测试/, /解释读写|我以为.*阅读障碍|学习困难.*原因/],
  ['发现长处', /只看到|优势|长处/, '优势 我以为 阅读障碍', /读写.*优势|我以为.*阅读障碍/, /别人没有的优势|不是笨|不是懒/],
  ['能力与补偿', /掩护|掩盖|代偿|高智/, '代偿 优势 我以为 高智商',
    /智[力商]代偿|读写.*优势|我以为.*阅读障碍/, /高智商.*迹象|别人没有的优势/],
  ['代际经历', /[八九]零后|八零|[89]0后|小时候|代际|遗传/, '小时候 遗传 老A 长大',
    /遗传|小时候.*(?:孩子|家长|自己)|老a.*小a/, /长大的a娃|小时候没干预/],
  ['放下比较', /放弃|不卷|攀比|跟别人比/, '放弃 不卷 攀比', /放弃|不卷|攀比/],
  ['调整期待', /放弃|托举|和解(?!决|释|析|读|答|题)|心态|期待|慢慢来|理念|接纳|释怀|悟了(?!.*开窍)|焦虑|破防|培养|比较/, '和解 心态 陪跑 接纳 成绩 托举',
    /和解(?!决|释|析|读|答|题)|家长.*心态|接纳|不要在意.*成绩|陪跑.*抓什么/, /普通家庭.*托举|家长.*说|辅导作业.*生气/],
  ['干预复盘', /干预|训练|开窍|上岸|破局|怎么破|逆转|突破|硬.*破|跟不上|进步|找对|怎么学/, '开窍 上岸 进步 改善 复盘 干预 心得',
    /开窍|书写障碍.*上岸|进步.*复盘|(?:阅读|读写|干预).*心得|阅读障碍.*改善/, /书写.*进步|阅读障碍.*学习办法|小时候没干预/],
  ['学习动力', /内驱|自驱|自主学习|不爱看书|不愿意读|爱上阅读/, '自驱 内驱 不爱看书 主动学习 阅读理解',
    /自驱|内驱|不爱看书|爱上阅读/, /阅读理解.*困难|愿意动笔/],
  ['确诊经历', /确诊|诊断|天塌|怀疑.*障碍/, '确诊 评估 共患',
    /读写障碍确诊|确诊.*(?:书写|老师|阅读)|阅读障碍评估|共患阅读/, /确诊.*孩子|孩子确诊/],
  ['专注时长', /专注|注意力.*分钟/, '专注力 分钟 专注学习', /分钟.*专注|专注.*分钟|专注学习/, /写作业.*减半/],
];

function select(text:string) {
  return angles.filter(([,pattern]) => pattern.test(text.toLowerCase()));
}

export function titleIntent(focus:string, body:string, draft:Plan, topic?:TopicDetail) {
  const sources = draft.sources.filter(s=>s.state === 'available' && !s.expression_only);
  const evidence = [...(topic?.evidence ?? []),...sources.flatMap(s=>s.evidence ?? [])]
    .filter(e=>e.role !== 'expression');
  const research = [...(topic?.questions ?? []).map(q=>q.question),
    ...evidence.flatMap(e=>[e.quote,e.context?.parentQuote]),
    ...sources.flatMap(s=>[s.editorial_use,s.text,s.context])].filter(Boolean).join('。');
  const scene = titleScenes(topic?.decision?.trim() || focus,body);
  const explicit = select(focus);
  const detail = select(body);
  const supported = select(research);
  const primary = explicit.length ? explicit : detail.length ? detail : supported;
  const terms = new Set((focus || body).toLowerCase().match(/老师|幼儿园|班主任|检查|放弃|家长|家教|多巴胺|奖励|亲密关系|高知|博士|父母|周末|语文|卷子|成绩|学校|上岸|陪读|陪写|心态|托举|开窍|干预|对话|点醒|刷题|补课|练字|双职工|写字|低年级|放学后|自驱|一对一|生字|抄写|进步|误解|优势|接纳|识字|[一二三四五六]年级/g) ?? []);
  // Prefer a concrete action from the opening over a generic reflection.
  const exercise = /抄.{0,5}(?:遍|字)|生字.{0,5}抄/.test(body) && /破局|思路|聊完|聊过|方法|怎么办/.test(focus)
    ? [copying] : [];
  const secondary = [...new Set([...exercise,...supported,...detail])].filter(a=>!primary.includes(a)).slice(0,2);
  // Round robin keeps one broad angle from consuming every term in the lookup.
  const groups = primary.slice(0,3).concat(secondary.filter(a=>supported.includes(a) || exercise.includes(a)).slice(0,1)).map(a=>a[2].split(' '));
  const searches = Array.from({length:Math.max(0,...groups.map(g=>g.length))},(_,i)=>groups.flatMap(g=>g[i] ? [g[i]] : [] )).flat();
  return {primary,secondary,supported,exercise,searches,scene,terms,explicit:!!explicit.length,focus};
}

export function matchAngle(intent:ReturnType<typeof titleIntent>, title:string, preview?:string) {
  if (/幼儿园|老师.*(?:暗示|建议.*检查)/.test(intent.focus) && !/劝退|休学/.test(intent.focus) &&
      /劝退|休学|管不了/.test(title)) return {label:undefined,score:0,direct:false};
  const matches = [...intent.primary,...intent.secondary].flatMap(angle=>{
    const [label,,,direct,near] = angle;
    const exact = direct.test(title);
    if (intent.exercise.includes(angle) && !exact) return [];
    if (!exact && !near?.test(title)) return [];
    if (!intent.primary.includes(angle) && !intent.supported.includes(angle) && !intent.exercise.includes(angle) &&
        ![...intent.terms].some(t=>title.includes(t))) return [];
    const weight = (intent.primary.includes(angle) ? 4 : intent.exercise.includes(angle) ? 3 : 0) + (exact ? 3 : 1) +
      Number(intent.supported.includes(angle)) + Number(!!preview && direct.test(preview));
    return [{label,weight,direct:exact && (intent.primary.includes(angle) || intent.exercise.includes(angle))}];
  }).sort((a,b)=>b.weight-a.weight);
  const shared = [...intent.terms].filter(t=>title.includes(t));
  return {label:matches[0]?.label,direct:!!matches[0]?.direct,score:(matches[0]?.weight ?? 0) + Math.max(0,Math.min(2,matches.length-1)) +
    Math.min(3,shared.length * 2) +
    Number(/(?:老师|班主任).*(?:检查|评估|门诊|医院)/.test(title) && /幼儿园|检查|暗示|评估/.test(intent.focus)) * 3 +
    Number(/(?:管不了|劝退)/.test(title) && /支持|劝退|投诉/.test(intent.focus)) * 3 +
    Number(/(?:读写|阅读|书写)/.test(title) && /(?:读写|阅读|书写)/.test(intent.focus)) +
    Number(/不是懒|不是笨|不一定是笨/.test(title) && /努力|误解|错怪|智障|笨/.test(intent.focus)) * 3 +
    Number(/一对一|网课|刷题/.test(title) && /一对一|线上|1v1|刷题|网课/.test(intent.focus)) * 3 +
    Number(/(?:聊|点醒)/.test(title) && /聊|一番话|朋友|点醒|去.{0,6}家/.test(intent.focus)) * 2 +
    Number(/(?:有用|崩溃|熬人|生气|焦虑)/.test(title) && /累|苦|破防|费妈|操碎|痛哭|折磨/.test(intent.focus)) * 2};
}
