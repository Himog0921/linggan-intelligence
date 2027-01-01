import type { TitleNote } from './titleExamples';

// A frame is reusable only when the draft has a reason to use it AND an
// accessible original demonstrates the device. Never generate an example.
type Frame = {
  pattern: string;
  draft: RegExp;
  term: string;
  example: RegExp;
  template: string;
  hint: string;
};

const frames: Frame[] = [
  {
    pattern:'身份切入', draft:/高知(?!妈妈.*聊)|博士(?!朋友)|毕业|名校|清华|北大|985|学历|学霸|当老师|我是老师|自己.*老师|医生妈妈|教不了|教不动/,
    term:'作为', example:/作为.{1,8}(?:老师|家长|妈妈|爸爸|父母).{2,}|(?:名校|清华|博士后?|学霸|教师|老师)(?:毕业的|[aA])?(?:爸|妈|父母).{3,}/,
    template:'作为【身份】，我怎么面对【难处】', hint:'把身份和落差并排，身份与经历都用自己的。'
  },
  {
    pattern:'家庭条件', draft:/双职工|下班|上班|单亲|轮班|独自|没时间|加班|全职|家庭|有钱人|铺路|资源|托举|培养|职场|精力|陪写|费妈|太累|熬不住|吃不了|顾不上/,
    term:'家庭', example:/(?:普通|高知|双职工|单亲|二胎|全职|工薪)家庭.{2,}(?:陪|写|教|托举|规划|时间|崩溃|上学)|家长上班.{2,}(?:如何|怎么)/,
    template:'【家庭条件】下，怎么安排【任务】', hint:'先交代时间、人手或预算限制，再说具体任务。'
  },
  {
    pattern:'地方与转折', draft:/转学|择校|搬家|搬到|迁居|学区|随迁|换学校|坐标.{1,6}.*(?:换|改|开始|终于|和解)|逃离.{1,5}教育/,
    term:'来到', example:/(?:来到|搬到|转到|住在|坐标|搬去|回到).{2,8}(?:后|开始|终于|才|再也|却|选择).{2,}/,
    template:'【地点】的【场景】，我有了【变化】', hint:'保留地点和前后落差，别把一家的变化归因于整座城市。'
  },
  {
    pattern:'对谈切入', draft:/对话|聊|一番话|朋友|点醒|拜访|一趟|去了趟|请教|交流|讨论|家长群|老师说|谈了|谈话|面谈|约谈/,
    term:'聊了', example:/(?:我和|跟|和).{1,10}(?:聊了|聊完|谈了|谈完).{3,}|.{2,}和.{2,}的一场对话/,
    template:'我和【对象】聊了【矛盾】', hint:'写清谁和谁谈了哪件事，不借原作者的专家身份。'
  },
  {
    pattern:'一句话引现场', draft:/家校|老师|班主任|学校|投诉|劝退|家长群|沟通|协商|怎么说|他说|她说|孩子说|原话|开口|幼儿园/,
    term:'老师说', example:/(?:老师|孩子|同学|班主任|家长|爸爸|妈妈)说[,:].{5,}|(?:吼|说|问|喊|骂|吼.{1,4}遍)[「“"].{3,}[」”"]|^[「“"].{3,}[?!][」”"].*(?:家长群|孩子|学校|老师)/,
    template:'【说话人】说「【现场原话】」', hint:'只填已核对的原话，转述时去掉引号。'
  },
  {
    pattern:'开口的时机', draft:/告诉|说明|沟通|老师|家校|家长群|班主任|家长会|换班|换校|开学|该不该说|隐瞒|说不说|透露/,
    term:'跟老师', example:/(?:开学|换老师|转学|换班|确诊).{0,8}(?:要|该|怎么|终于敢|如何|愿意).*(?:老师|学校|同学|家长).*(?:说|沟通|讲)/,
    template:'【新情况】后，要跟【谁】说吗？', hint:'把犹豫放在一个明确的时间点，留下真实选择。'
  },
  {
    pattern:'阶段取舍', draft:/取舍|学段|低年级|小学阶段|年级前|三上|十岁之前|假期|周末|周日|周六|寒假|暑假|教辅|安排|减负|低配|主次|打基础|抓什么|兴趣班|优先|减法|报班|选择|慢慢来|做的基础/,
    term:'抓什么', example:/(?:学期|年级|小学|阶段|周末|暑假|寒假|初中|学前).{0,8}(?:抓什么|该抓|先抓|留什么|舍什么|放什么)/,
    template:'【阶段】抓什么，放什么？', hint:'正文各举一件保留和放下的事，交代取舍条件。'
  },
  {
    pattern:'时点与缓手', draft:/出门|上学前|早上|周一|回家|到家|放学|睡前|晚上|周末|写作业前|交作业|作业单|书包|忘带|漏交|检查作业|提醒|催促|先别|不要急|别急|顺序|启动/,
    term:'放学后', example:/(?:放学后|睡前|回家|出门前|上学前|早上|上课前|下课后|周末|写作业前).{0,6}(?:先别|先不要|别急|慢一点|不急|先不).{2,}/,
    template:'【时间点】，先别急着【惯常动作】', hint:'写出原先着急做的那一步，正文补上可替代的动作。'
  },
  {
    pattern:'时间落差', draft:/时间|迟到|磨蹭|启动|拖拉|拖延|还没|才开始|等到|赶作业|补作业|动笔|分钟|小时|深夜|熬夜|到家|放学|写不完|晚托/,
    term:'还没', example:/(?:小时|分钟|点钟|点了|半天|天了).{0,5}(?:还没|才开始|还在|只写|才写|才做).{2,}/,
    template:'过了【时长】，还没【动作】', hint:'用真实耗时和卡住的动作代替对孩子的评价。'
  },
  {
    pattern:'两地对照', draft:/在家.*(?:学校|在校)|学校.*家里|在外|两边|同样|同一|卷子|试卷|发挥|平时.*(?:一到|却)|明明.*却/,
    term:'在家', example:/(?:在家|家里).{1,10}(?:学校|在校|教室).{2,}|(?:学校|在校|教室).{1,10}(?:在家|家里).{2,}|周末.{2,8}上学.{2,}/,
    template:'【场景甲】能【动作】，【场景乙】却不行', hint:'比较同一个动作在两种条件下的表现，避免换比较对象。'
  },
  {
    pattern:'努力与结果', draft:/反复|坚持.{0,10}(?:没|不|还是)|没用|还是.{0,4}(?:不|没|差|错|难)|不见效|没效果|学不好|没进步|不及格|试了|无效|试错|白费/,
    term:'还是', example:/(?:练|运动|学|教|写|背|读|做|试|上课|训练|辅导|补课).{0,8}还是.{0,4}(?:没|不|难|错|走神|忘|慢|拖)/,
    template:'【付出的努力】后，还是【卡点】', hint:'把具体投入和未解决的问题放在一起，不否定所有尝试。'
  },
  {
    pattern:'预期翻转', draft:/明明|却|原来|误解|以为|误会|错怪|不是|笨|懒|智障|不努力|不认真|标签|掩盖|掩护|误判|智商|聪明|没想到|才知道|才明白|怎么会|误诊|反而|居然|竟然|反差|打脸|看走眼/,
    term:'以为', example:/以为.{2,14}(?:其实|竟然|却|原来|结果|没想到).{2,}/,
    template:'我以为【原判断】，后来发现【细节】', hint:'用可观察的细节修正最初判断，不凭现象下诊断。'
  },
  {
    pattern:'重看误解', draft:/不是|误解|错怪|不努力|不听话|不认真|故意|笨|懒|智力|智障|成绩差|成绩不好|不及格|标签|怪他|怪她|定性|误会|理解不了|只看到|不配合/,
    term:'不是懒', example:/(?:孩子|阅读|读写|成绩|作业|小孩|娃|原来).*(?:不是|不一定是).{0,5}(?:懒|笨|不努力|不听话|不专心).{2,}/,
    template:'【表面表现】，就能说明【判断】吗？', hint:'让读者先看到表现，再追问原来的解释是否充分。'
  },
  {
    pattern:'知道却做不到', draft:/明明|就是不|开始不了|动不了|启动|磨蹭|拖拉|拖延|动笔|提醒|忘记|记不住|反复|做不到|内驱|自驱|卡住|知道.*做/,
    term:'明明', example:/明明.{3,15}(?:却|为什么|还是|就是|偏偏).{2,}/,
    template:'明明知道【任务】，为什么【做不到】？', hint:'把任务和实际卡住的动作说具体，别替当事人解释动机。'
  },
  {
    pattern:'更换动作', draft:/不再|别再|改掉|少催|先不|换种|换成|抄|生字|听写|默写|练字|刷题|反复|替代|新方法|新办法|具体做法/,
    term:'抄写', example:/(?:丢掉|放下|别|别再|不再|停掉|换掉).{0,6}(?:抄写|催|写字|练字|刷题|辅导|提醒).{0,8}(?:练习|换成|改成|试试|这样|先做|先让|改用)/,
    template:'少做【旧动作】，试试【新动作】', hint:'清楚写出替代步骤，次数只用本稿有依据的数字。'
  },
  {
    pattern:'前后变化', draft:/终于|进步|对比|变化|练字|开窍|干预|半年|好转|改善|逆转|上岸|复盘|以前|从前|过去|愿意|对照|考了|个月/,
    term:'愿意', example:/从.{2,10}到(?:现在|终于|愿意|老师|能|可以|不再|自律|敢|肯|开始).{1,10}/,
    template:'从【原来的表现】到【新变化】', hint:'前后使用同一项观察标准，别把一次变化写成长期效果。'
  },
  {
    pattern:'尝试与转机', draft:/干预|换了|换种|试了|课程|补习|线上|网课|网红课|网红ke|家教|调整|开窍|改善|好转|减少|不用|不催|不吼|辅导|陪读(?!写)|陪写|吵架|生气|心态/,
    term:'之后', example:/(?:.{2,12}之后|换种方式|换了.{1,6}后|换了方法|.{2,10}改成).{0,8}(?:终于|不再|不用|就不|少了|愿意|没那么).{2,}/,
    template:'试过【做法】后，【具体变化】', hint:'呈现做法和后来的变化，不把先后顺序当作因果。'
  },
  {
    pattern:'消息与反应', draft:/天塌|确诊|检测结果|评估结果|拿到报告|检查结果|医院.*说|家长会后|接到通知/,
    term:'确诊', example:/(?:确诊|报告|结果|通知).{1,15}(?:反而|鼓起勇气|哭了|哭出来|我终于敢|松了|我慌|崩溃)/,
    template:'听到【消息】后，我【当时反应】', hint:'保留当时的真实反应，别把猜测改成结论。'
  },
  {
    pattern:'情绪转折', draft:/崩溃|情绪|累|操碎|吃不了|心态|和解|放下|破防|哭|焦虑|担心|吵|心疼|释怀|绝望|愧疚|自责|害怕|失望|压力|后悔|不想等|难受|折磨|委屈|心酸|失控|接受|接纳|期待/,
    term:'和解', example:/.{2,14}(?:终于.*(?:和解|过去了|不再|敢对)|反而.*(?:焦虑|轻松|放心)|不再.*(?:生气|吼|焦虑)|就不生气|还是哭了)/,
    template:'【转折点】后，我【情绪变化】', hint:'把转折落在一个具体瞬间，保留自己当时的感受。'
  },
  {
    pattern:'回望童年', draft:/后代|[八九89][零0]后|小时候|童年|上一代|代际|长大后|当年|遗传|像我|以前的我|我小时/,
    term:'小时候', example:/小时候.{2,15}(?:孩子|父母|家长|自己|身边人)|长大.{1,8}我想对.{2,}说/,
    template:'小时候的【困惑】，在【当下】重现', hint:'把自己小时候的一个细节和今天的相似时刻并列。'
  },
];

const clean = (s:string) => s.normalize('NFKC').toLowerCase().replace(/\s/g,'');
const unsuitable = /…$|\.{2,}$|[,:、;]$|(?:但是|还是|而是|一个|之后|因为|结果是|终于|竟然|其实是|我想|之前|给出|告诉|主要是|这么做|先|而|其实|却|想|才|之|老师说|以及|然后|一直都在)$|必看|双击|私信|加微|团购|广告|直播|\d+倍|百分百|永久|专治|治愈|特效|治好|治病|根治|首创|公认|保证|必做|必定|绝对|亲测有效|见效|神奇|都怪|无数|天才|别错过|就能解决|独特天赋|学渣|缺陷|割韭菜|药物|用药|吃药|补剂|翻倍/;
const contexts = [
  /写字|书写|生字|抄写|听写|汉字|练字/,
  /学习|成绩|考试|分数|卷子|试卷|阅读|读写/,
  /作业|陪读|辅导|放学|回家|磨蹭|启动|动笔/,
  /情绪|崩溃|生气|和解|焦虑|发火|争吵|累|哭|吼/,
  /老师|学校|家长群|家校|沟通|班主任/,
  /专注|注意力|走神|分心|坐不住/,
  /家庭|双职工|上班|下班|父母/,
];

function selectFrames(query:string) {
  const draft = clean(query);
  // Earlier text carries the selected topic and the draft title. An incidental
  // mention in a later paragraph must not consume all the lookup slots.
  const focus = draft.split('。',1)[0]!;
  const source = frames.some(f=>f.draft.test(focus)) ? focus : draft;
  return frames.flatMap(frame=>{
    const at = source.search(frame.draft);
    return at < 0 ? [] : [{frame,at}];
  }).sort((a,b)=>a.at-b.at);
}

export function structureTerms(query:string):string[] {
  return [...new Set(selectFrames(query).map(({frame})=>frame.term))].slice(0,3);
}

type Asset = Pick<Frame,'pattern'|'template'|'hint'>;
export type StructureExample = TitleNote & Asset;

function usable(title:string) {
  return title.length >= 8 && !unsuitable.test(title) && !(/[“「《]/.test(title) && !/[”」》]/.test(title));
}

export function structureAssets(title:string):Asset[] {
  const text = clean(title);
  if (!usable(text)) return [];
  return frames.filter(frame=>frame.example.test(text)).map(({pattern,template,hint})=>({pattern,template,hint}));
}

// Input comes from titleCandidates, including domain, usage and quality checks.
// Preserve the original ref/evaluation for inspection. Templates contain no
// identity, diagnosis, quote or performance figure from another author.
export function rankStructures(notes:TitleNote[],query:string):StructureExample[] {
  const draft = clean(query);
  const selected = selectFrames(draft);
  if (!selected.length) return [];
  const themes = contexts.filter(p=>p.test(draft));
  const candidates = notes.flatMap(note=>{
    const title = clean(note.title);
    if (!note.ref || note.own || draft.includes(title) || !usable(title)) return [];
    if (/老师.*(?:检查|评估|暗示)|幼儿园.*建议/.test(draft) && /劝退|管不了|休学/.test(title)) return [];
    const match = selected.find(({frame})=>frame.example.test(title));
    if (!match) return [];
    const {pattern,template,hint} = match.frame;
    const score = themes.filter(p=>p.test(title)).length * 2 + (match.at < 12 ? 2 : match.at < 32 ? 1 : 0);
    return [{row:{...note,pattern,template,hint},score}];
  }).sort((a,b)=>b.score-a.score);
  const byFrame = new Map<string,StructureExample>();
  const refs = new Set<string>();
  for (const {row} of candidates) {
    if (byFrame.has(row.pattern) || refs.has(row.ref)) continue;
    refs.add(row.ref);
    byFrame.set(row.pattern,row);
  }
  return [...byFrame.values()];
}
