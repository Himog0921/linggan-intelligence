export interface DraftLine {
  id: string;
  kind: 'title' | 'cover' | 'body' | 'page';
  text: string;
}
export interface ReviewFinding {
  kind: '承诺兑现' | '执行条件' | '关键信息';
  code: string;
  anchor: string;
  quote: string;
  question: string;
  hint: string;
}
// Count one continuous sequence. An outline repeated on a slide isn't another step.
function sequenceLength(body: string) {
  let current = 0;
  let longest = 0;
  for (const part of body.split(/[，,。；;：:！？\n]+/u)) {
    const clause = part.trim();
    if (/^(?:首先|先(?!生|前|天)).{2}/u.test(clause)) current = 1;
    else if (current && /^(?:再(?!也)|然后|接着|其次|最后(?!一[节页天次周])).{2}/u.test(clause)) {
      longest = Math.max(longest, ++current);
      if (clause.startsWith('最后')) current = 0;
    } else current = 0;
  }
  return longest;
}
export function inspectDraft(lines: readonly DraftLine[], numbering: 'prose' | 'explicit' = 'prose'): ReviewFinding[] {
  const tasks: ReviewFinding[] = [];
  const visible = lines.filter(line => line.text.trim());
  const main = visible.filter(line => line.kind === 'body' || line.kind === 'page');
  const body = main.map(line => line.text).join('\n');
  const all = visible.map(line => line.text).join('\n');
  const headings = visible.filter(line => line.kind === 'title' || line.kind === 'cover');
  const choose = (match: RegExp, source = visible) => source.find(row => match.test(row.text));
  function add(kind: ReviewFinding['kind'], code: string, line: DraftLine | undefined, trigger: RegExp, question: string, hint: string) {
    if (!line || tasks.some(item => item.kind === kind)) return;
    const quote = line.text.split(/(?<=[。！？!?\n])/u).find(sentence => trigger.test(sentence))?.trim() || line.text.trim();
    tasks.push({kind, code, anchor: line.id, quote, question, hint});
  }
  if (!body.trim()) return tasks;
  const output = '承诺兑现';
  const conditions = '执行条件';
  const info = '关键信息';
  const list = /([2-9二两三四五六七八九])\s*(?:个|条|种|大|(?=件事|[步招点]))(?:[^。？！\n]{0,6}(?:方法|动作|技巧|建议|习惯|步骤|办法|问题|游戏|清单|要点|件事|细节|秘诀|练习|训练|绝招|原因)|[步招点]|$|[，：。！])/u;
  const listed = choose(list, headings);
  const unit = listed?.text.match(list)?.[1]?.replace('两','二');
  const total = unit ? Number(unit) || '零一二三四五六七八九'.indexOf(unit) : 0;
  // V13 checks whether readers can see the promised list at a glance.
  const sequence = numbering === 'prose' && listed && /[2-9二两三四五六七八九]\s*步/u.test(listed.text) ? sequenceLength(body) : 0;
  const steps = Math.max(sequence, main.filter(line => line.kind === 'page').length, body.match(/(?:^|\n|[。；])\s*(?:[①-⑩]|[1-9]️⃣|第[一二三四五六七八九1-9][步点个条]|[一二三四五六七八九1-9][、.．）)｜：]|[✅🔸✔🔹])/gu)?.length ?? 0);
  if (total >= 2 && steps < total && !/见图|看图|图中|划图|左滑|下滑|视频里/u.test(all)) {
    add(output,'count',listed,list,'承诺的 '+total+' 项，读者能逐项找到吗？','文字里识别到 '+steps+' 处列项。对照正文和配图，补齐遗漏或调整标题数字。');
  }
  const absolute = /只要[^。！？\n]{1,42}(?:就能|就可以|就不会|一定|就会发现)|(?:保证.{0,6}(?:实现|做到|提高|见效)|一定能|彻底解决|百分百解决|再也不会|一招解决|必定能|包治)/u;
  if (!/不能说.{0,12}一定|不保证|不能保证|不一定|未必|例外|实际效果因|并不能|不代表|仅适用/u.test(all)) {
    add(output,'claim',choose(absolute),absolute,'这个结果，在什么情况下不会发生？','把推断缩到亲历的范围，或补一个不成立的情形。');
  }
  const how = /如何|怎么做|怎么办|怎样|攻略|方法|技巧|教程|秘诀|训练法|经验分享|实操|解决|干货|干预方案|带你|教你|学会|做法|妙招/u;
  const act = /(?:先|再|第一步|下一步|具体做法|比如|例如|举例|示范|我会|我用|试着|可以把|每天|分成|拆成|按住|点击|设置|打开|记下|写下|计时|拿出|开始做|家长可以)[^，。！？\n]{2,}/u;
  if (!act.test(body) && steps < 2 && !/求助|求问|在线等|请教|见图|视频里|姐妹们|求推荐|左滑|谁能/u.test(all)) {
    add(output,'action',choose(how,headings),how,'读完后能动手做的第一步是什么？','写清谁先做什么，给一个可照着试的例子。若只记录感受，收窄标题。');
  }
  const effect = /逆袭|突飞猛进|开窍|突然进步|改善明显|效果明显|语言爆发|进步很大|终于[好会]|亲测有效|见效|显著提高|成功上岸|提升了|提高了|治好/u;
  const age = /[一二三四五六七八九十百半\d]+(?:个)?(?:周岁|岁|年级|月龄|个月大)|幼儿园|[小中大]班|学龄|小学|低龄|初[中一二三]|高[中一二三]|高中生|大学|成年|青春期|因人而异|分年龄|不同阶段/u;
  const period = /(?:\d+|[一二三四五六七八九十两半几]+)\s*(?:个)?(?:天|日|年(?!级)|周(?!岁)|星期|个月|月|学期|次课)|从.{1,9}到.{1,9}年级|长期|因人而异/u;
  if (!period.test(all)) add(conditions,'duration',choose(effect),effect,'从开始尝试到看到变化，过了多久？','标出观察时段或次数，区分一次表现和持续变化。');
  const support = /(?:家长|父母|爸妈|妈妈|爸爸|大人|我们).{0,15}(?:陪着|陪伴|辅导|督促|核对|盯着|监督)|陪写|陪读|陪孩子|陪娃|陪练|全程陪|一起核对/u;
  if (!/孩子先|孩子自己|自己核对|独立启动|让他先|自行|没时间|没空|做不到|无法陪|不能陪|独立完成|自己先|下班晚|来不及|轮流|替代|无人|不用陪|不需要陪|有空时|如果.{0,12}(?:加班|不在|没人)/u.test(all) && /每天|每晚|必须|放学后|坚持|一定|要陪|建议|就能|最好|可以|只要|应该/u.test(all)) {
    const needsAdult = main.find(row => support.test(row.text) && /每晚|每天|坚持|家长要|一定|务必|得陪|建议|最好|必须|放学后|要陪/u.test(row.text) && !/不必|不用|停止|放手|不需要|摆脱|曾经|以前|不再|告别|战场|解放|崩溃|吼|难受/u.test(row.text));
    add(conditions,'support',needsAdult,support,'家长不能一直在场时，孩子能先做哪一步？','补一个不依赖陪同的办法，或写明只适合能陪同的家庭。');
  }
  const mandate = /(?:^|[。！？；，\n])\s*(?:所有)?(?:家长|父母|爸妈|孩子|小朋友)(?:都)?(?:一定要|必须)(?![^。！？\n]*[？?])/u;
  const unconditional = main.find(row => mandate.test(row.text) && !/如果|前提|适用于|仅限|除非|例外|有条件|不认同|不赞成|并非/u.test(row.text));
  add(conditions,'mandate',unconditional,mandate,'什么情况下才需要这样做？','写明适用的情况，或给做不到的家庭留一个替代办法。');
  const train = /训练|亲子游戏|启蒙|练习(?!纸|册|题|本|卷)|早教|打卡(?!表)|识字|书单|桌游|课程|分级阅读|适合孩子|推荐给孩子|专注力游戏|教孩子|阅读能力/u;
  if (!age.test(all) && !/幼小衔接|懂得|年龄段|基础要求|私信|医院|补剂|鱼油|医生|药物|确诊/u.test(all) && /适合|训练|建议|练习(?!纸|册|题|本|卷)|推荐|每天|每晚|打卡|试试|可以|入门|坚持/u.test(all) && /宝宝|孩子|小孩|娃|儿童|幼儿|小朋友|儿子|女儿/u.test(all)) {
    add(conditions,'age',choose(train),train,'适合哪个年龄或基础的孩子？','标明当时的年龄、年级或开始前需要具备的能力。');
  }
  const repeat = /每天.{0,15}(?:练|读|写|训练|坚持|运动|学习)|坚持.{0,8}(?:训练|打卡|练习)|每日训练/u;
  if (!/分钟|小时|一刻钟|[一二三四五六七八九十两\d]+[次遍页组题个]/u.test(all)) add(conditions,'time',choose(repeat),repeat,'一次做多久或做多少？','补每次用时、频次或可以停下来的条件。');
  const hidden = /某家机构|某个(?:机构|学校|班|软件|平台|课)|某机构|某款|某软件|某平台|一家机构|这家机构|一个机构|这套课|这个课程|这个训练营|一门课|报了.{0,6}(?:课|班)|上了.{0,5}(?:训练课|干预课)|找了.{0,6}(?:干预|辅导|陪跑|康复)老师/u;
  const file = /电子版|打印版|配套资料|可打印|训练表|打卡表|自制.{0,6}(?:表格|模板)|分享.{0,12}(?:资料|模板|表格|清单|资源|电子书|课件|pdf|PDF)|整理了.{0,10}(?:模板|资料|资源)|领取.{0,8}(?:资料|清单|模板)/u;
  if (!/见图|看图|滑到|保存图片|截图|评论区|置顶|主页|私信|下载|链接|复制|获取方式|不分享|不提供|图里|最后一张/u.test(all)) {
    add(info,'resource',choose(file),file,'读者从哪里找到这份材料？','给出文内位置、可公开的查找方法或自制步骤，无法提供时说清范围。');
  }
  const book = /这本书|一本书|这套书|这本绘本|这套绘本|这个软件|这款软件|这个工具|这款工具|这个app|这款app|一款app|一款软件|这款游戏|这个游戏|这个小程序|这个神器|这台学习机|这款学习机|这个玩具|这套教材/iu;
  if (!/《[^》]+》|书名|全名|软件名|名字|名叫|叫做|搜索|图[一二三四五\d]|见图|不推荐|不方便|不透露|不公开|DeepSeek|豆包|千问|夸克/iu.test(all)) {
    add(info,'tool',choose(book),book,'提到的书或工具，读者怎么辨认？','核对是否已写名称、检索词或识别特征，已标在图上可略过。');
  }
  if (!/之前报|以前报|不再报|踩坑|不报|报了一堆|课程名|机构名|具体是|名称|叫做|名叫|不透露|不方便|不公开|不推荐|选择标准|筛选|挑选|怎么选|不分享|不做推荐/u.test(all)) {
    add(info,'course',choose(hidden),hidden,'说的是哪类课程或服务，怎么选到类似的？','补课程内容或筛选标准。无需公开个人联系方式。');
  }
  const cost = /报班|付费|花钱|买课|报课|报名|一对一|陪跑老师|干预机构|康复机构|干预课|训练课|训练营|学费|收费|课程费/u;
  if (/推荐|建议|报了|参加|购买|选择|报名|咨询|我家|入手/u.test(all) && !/一对一开口|一对一对话|免费|价格|费用|[百千万\d]+[元块]|收费标准|价位|预算|不花钱|线下咨询|不方便/u.test(all)) {
    add(info,'cost',choose(cost),cost,'需要付费吗，成本按什么计算？','有依据时给出计价单位或查询途径，不确定就保留未知。');
  }
  const place = /挂号|挂了.{0,4}科|门诊看|带.{0,6}去医院|去了.{0,5}医院|就诊经历|就诊记录|去医院.{0,6}(?:检查|评估|确诊)|确诊经历|医院测/u;
  if (/挂号教程|就诊记录|就诊经历|挂号攻略|就医攻略|就医流程|就诊流程|就医经验|确诊经历/u.test(all) && !/儿科|心理科|精神科|儿保科|保健科|发育行为|神经科|儿童医院|妇幼|专科|医院名|不方便|不推荐|不公开/u.test(all)) {
    add(info,'place',choose(place),place,'这段就诊经历里，去的是哪个科室？','仅补充可核实的个人经历或公开查询方式，避免把个案写成建议。');
  }
  return tasks;
}
