# 机会卡 Playbook v2

> 状态: 活跃计划
> 最后核对: 2026-12-07
> 版本: v2，2026-12-07 定稿。V0.1 裁定见 DECISIONS D-071 至 D-078；V0.2 本机核实见 RECON.md「§8 v2 补充勘察」；V0.3 字段级接口定义见“接口定义”
> 适用范围: 机会卡 v2 的产品合同、架构、前端、接口与实施任务卡；v2 唯一规格来源
> 事实来源: 仓库 main@5406529 的代码与文档；负责人 2026-12-07 裁定；V0.2 本机只读核实（2026-12-07）；其余真实数据数字注明原记录日期
> 前端定稿: 机会卡 v2 演示 1796623632-b50b，源码见 [v2-demo/](v2-demo/README.md)
> 冲突时以谁为准: DECISIONS.md 的裁定；本文取代 playbook.md 作为 v2 规格，v1 代码在阶段 D 前仍按 playbook.md 运行

## 结论先行

机会卡的工程实现是扎实的，问题出在定义上。它回答的是“哪些用户问题被提得多”，而项目第一阶段唯一的主线（DEC-0009）是“选题池的试新命中率”。机会卡没有接到选题、发布和阅读量这几个环节上，所以不产生任何决策。

投入和产出严重失衡。核心 Rust 代码 7,971 行，测试 7,890 行，专属迁移 14 个，决定 71 条，待答问题 51 条，文档约 515KB。最后页面上只展示了两个数字和一份作者名单。

统计防护建立在一个不成立的前提上。每篇作品只采平台默认排序的前 30 条评论，这不是随机样本，所以 Wilson 区间、显著性检验和每千条提及率给出的只是“精确的错觉”。同时，“每周每个协议组至少 500 条有效评论”的门槛，让真实数据几乎全部变成“不可比较”。

v2 的主张：机会卡是无人值守选题引擎的一部分。系统按公开的选择策略自动挑出机会，生成创作备选；再用发布后阅读量达到 5,000 的命中率自我校准。人不在决策路径上，只在需要时纠正，纠正也不会阻塞流程。

v2 保留证据可追溯、评论者隐私和撤回墓碑这三项。删掉的是为科研回测准备的统计机器、按采集协议分组，以及大部分质量标记。

本文依据仓库 main@5406529 的代码和文档写成，没有连接你的数据库。凡是引用的真实数据数字，都注明了原记录的日期。

## 机会卡要解决的问题

机会卡只回答一个问题：这周的试新产能，应该做哪几个用户问题，从什么角度做。

按 DEC-0009 的分工，矩阵大约有 10 名运营，每人每天发约 10 篇，其中一半产能用来试新选题。DEC-0009 原本的设计是“系统建议、Mog 拍板”，并约定采纳率连续 4 周达到 70% 后升级为系统直接决定。v2 直接按终态设计：由系统做决定，人只做抽查和纠正；按 D-073，这只改写机会卡这一来源，前 4 个完整选择周纠正率超过 30% 时退回“系统建议、Mog 拍板”。DEC-0009 列出的新选题来源里，有一条是“家长高赞评论直接改写”，机会卡就是这条来源的系统化版本。

| 项 | 定义 |
| --- | --- |
| 决策者 | 系统：按公开的选择策略自动决定，每个决定都记录理由和策略版本 |
| 执行者 | 运营：领取系统生成的选题和草稿，发布并回填阅读量；不负责取舍 |
| 要做的决策 | 哪些用户问题转成选题；用什么角度；占多少试新产能 |
| 独有价值 | 从需求侧出发：评论里反复出现，但现有作品没有正面回答的问题 |
| 成功标准 | 来自机会卡的选题，命中率（阅读 ≥ 5,000）不低于其他来源；没有人工介入也能每周按时运行；纠正率持续下降 |
| 不回答 | 问题的重要性、市场规模、趋势预测、用户占比 |

机会卡和主题图谱、运营方向要分清边界。主题图谱从作品和主题出发，看的是供给侧的结构，回答“这个领域在讲什么”。机会卡从评论里的用户问题出发，回答“用户在问什么、却没人好好答”。两者应该共用同一份“问题与回答的匹配”事实（主题图谱手册 §8.3），不能各建一套供给判断。

现行 G1 质量门的标准是“3–5 位运营能看懂卡片”。这只测了可读性，没有测业务效果，v2 用上表的成功标准替代它。

## 现状诊断

当前上线版本本质上是“按累计提及人数排序的问题榜”。它没有供给判断，没有趋势，也没有任何“下一步做什么”的操作入口。

| 维度 | 现状 | 依据 |
| --- | --- | --- |
| 投入 | 核心 Rust 7,971 行，测试 7,890 行，专属迁移 14 个，决定 71 条，待答问题 51 条 | `crates/intelligence/src/opportunity/`、`database/migrations/0203–0245`、`docs/opportunity/` |
| 展示 | 前端 882 行，页面上只有累计提及人数、涉及作品数、作者名单三项 | `apps/web/src/pages/opportunity/` |
| 真实数据下的可用性 | ADHD 领域 53 张卡，“本周提及率”53 张全部不可用，未知协议也是 53 张 | PROGRESS 2026-11-22 只读核查 |
| 供给 | 永远显示“暂不判断”；阶段 2 代码和表都还没有 | 迁移和代码检索结果为 0 |
| 和主线的关系 | 不连接创作备选（`linggan_creation_idea_box`），不连接发布记录（`linggan_ops_publication`），也不连接阅读量 | 机会卡代码中没有对这些表的引用 |
| 验收方式 | G1 测的是运营能不能看懂卡片，不测业务效果 | `docs/opportunity/G1.md` |

根因有三条。

1. **先定统计口径，后找用户。** playbook 用了大量篇幅讲有效评论的资格、Wilson 区间和时点一致，却没有讲这些数字最终要驱动哪一个选题决策。
2. **把科研回测的范式套在了运营工具上。** 防未来信息泄漏、问卷校准、kappa 质量门，这些是写论文的标准。运营选题要的是“快、准、能追溯”。
3. **每个审查问题都靠新增一条规则来解决。** 71 条决定层层叠加，卡片的语义被各种限制条件包住。最后负责人只能在 D-068 和 D-070 里大幅砍掉展示内容，可后台的计算机器一点没少。

## 过度防御、过度抽象与安全冗余

下面 12 项里，10 项建议删除、降级或替换，2 项保留。判断只看一条：这项设计有没有让选题决策更快或更准。

| # | 设计 | 原本防的是什么 | 实际代价 | v2 处置 |
| --- | --- | --- | --- | --- |
| 1 | 每千条提及率、Wilson 区间、三档证据等级 | 小样本比例不稳定 | 样本是每篇前 30 条按平台排序的评论，不是随机样本，区间的前提不成立；每周 500 条的门槛让 53/53 张卡不可比较 | 删除。只保留人数和作品数 |
| 2 | 按采集协议分组（D-030、D-038、D-042、D-043、D-049） | 采集方式一变就出现假趋势 | 每个问题都被拆成两组；历史评论永远归在“未知协议”；首页出现重复 | 删除。协议只作为来源元数据保存 |
| 3 | 两种周期口径、影子指标、阶段 C 的四个任务 | 按作品发布周算会让近期数字偏低 | 为一个页面上已经不展示的比率，做了一整轮插件改造和重新采集 | 只用评论时间：有平台时间就用平台时间，没有就用观察时间 |
| 4 | 版本化参数表（27 个参数）和 R3“业务代码不得写死数字” | 阈值被悄悄修改 | 每改一个参数都要新增口径版本、切换指针、全量重建 | 降级。机会卡参数减到 8 个（见“参数”），保留版本号但不做切换流程 |
| 5 | 10 种质量标记 | 用户误读数字 | 首页只剩 1 种还在显示，其余都是噪音 | 只保留“数据更新中”和“样本少”两种 |
| 6 | 增量批次、NOWAIT 锁、5 秒重试、`sources_busy` 和 `page_changed` 两个错误码（D-065、D-067） | 读写并发导致读到不一致的数据 | 读取会返回“忙”；锁的范围已经出过一次 bug；读取侧的复杂度远超业务需要 | 改为整表定时重建后原子替换，读取不加锁。需要先实测重建耗时 |
| 7 | `as_of` 时点一致（R12）、所有函数四个参数、阶段 4 回测 | 用未来的数据去评价过去 | 每个查询都要带时点，代码和测试的工作量翻倍，而回测至今没有排期 | 推迟。只记录每张卡的生成时间和版本 |
| 8 | 供给 AI 判定上线前必须过质量门：250 对样本、双人标注、kappa | AI 标签不可靠 | 质量门没过，供给栏就永远不上线 | 降级。上线时就展示 AI 判断加引文；人工一键纠正；用纠正率持续监控质量 |
| 9 | “重要性未校准”提示和问卷导入 | 把提及多误当成重要 | 问卷不在任何人的工作流里，提示永远挂在页面上 | 删除问卷导入。局限只用一句话说明 |
| 10 | 作者集中度：至少 50 条评论、按 `ci_low` 排序、样本不足的作者单独分组 | 小样本作者排名靠前 | 作者行有 15.4 万条，是 D-067 那次性能问题的主要来源 | 改成“这个问题在哪些作品下被提到”，按人数排序 |
| 11 | 特性开关，关闭时除状态接口外全部返回 404 | 新功能影响现有页面 | 代价不大 | 保留 |
| 12 | playbook 1,809 行、防幻觉协议、每项任务都要贴命令输出 | 执行 Agent 编造结论 | 文档比功能本身还重 | 保留“验证闭环”这一条；只在产品语义变化时才记录决定 |

这里要分清两件事。第 1 项不是“统计做得不够好”，而是“统计在这份数据上根本不适用”。评论区样本有自选择偏差，又经过平台排序截断，再精密的区间也修正不了这一点。诚实的做法是只展示计数，并直接写明“这是讨论热度，不代表用户占比”。

## 状态与语义设计

状态和语义没有标准化。机会卡里至少有 7 套状态和枚举，却没有一套是“这个机会走到哪一步了”。业务状态、判断状态和系统状态混在一起，而且同一个词在多处表示不同的意思。

| 概念 | 当前取值 | 问题 |
| --- | --- | --- |
| 问题状态 | `candidate` 待支持 / `formal` 已核验 | 和证据等级的 `candidate` 同名不同义 |
| 证据等级 | 候选 / 成立 / 显著 | 已经从页面撤下，但后台仍在计算和存储 |
| 供给状态 | 暂不判断 / 等待作品理解 / 供给侧覆盖不足 / 已有好内容 / 疑似供给缺口 | 至今只产生过第一个值；前三个值都是系统状态，却混在业务结论里 |
| 判定状态 | AI 建议 / 已复核 | 依赖一个还没有建的质量门 |
| 质量标记 | 10 种 | 数据质量、计算新鲜度、产品局限三类东西共用一个数组 |
| 排除原因 | 7 种 | 对诊断有用，但不应该出现在用户页面上 |
| 读取错误码 | `page_changed`、`sources_busy`、`source_unavailable`、`period_snapshot_unavailable` 等 | 都是实现细节暴露给了用户 |

邻近的系统还各有自己的一套。主题图谱的回应状态有 5 个值：直接回应、部分回应、条件不适配、当前未匹配、尚未分析。DEC-0009 的选题池用“采纳 / 修改 / 否决”和“爆款 ≥ 5,000”。“候选”这个词至少在四个地方出现：问题状态、证据等级、主题图谱里的新主题候选、选题池里的试新候选。

v2 把状态分成三层，层与层之间不混用。

| 层 | 取值 | 谁来改变 | 用户是否可见 |
| --- | --- | --- | --- |
| 机会生命周期 | 新发现 → 入选 / 候补 / 不符合资格 → 待领取 → 写作中 → 已发布 → 命中 / 未命中；旁路：已撤回（未发布时被标记选错或被护栏拦截，自动递补）、记为选错（已发布，只记录） | 选择策略、运营领取、发布记录和阅读量自动推进；人可以纠正，但不需要批准 | 可见，是页面的主轴 |
| 已有内容判断 | 未判断 / 无人回答 / 回答不够好 / 已有爆款回答 | AI 判断、人工纠正；用词与主题图谱的回应状态对齐 | 可见，并标出是 AI 结论还是人工结论 |
| 系统状态 | 数据已更新 / 更新中 / 样本少 / 自动保护已触发 | 后台作业 | 一行提示；自动保护触发时显示在首屏 |

术语也要统一，页面只用下面这套词：“候选”只用于评论研究的问题状态；“机会类型”替代“缺口类型”；面向运营的文案用“已有内容”，不用“供给”；纠正动作在未发布时叫“标记选错”，已发布时叫“记为选错”；“熔断”在页面上叫“自动保护”。下图是机会生命周期的完整流转。

```mermaid
flowchart LR
  new["新发现<br/>每小时刷新"] --> policy["选择策略<br/>自动，无需审批"]
  policy --> picked["入选<br/>配额内排名靠前"]
  picked --> writing["待领取 / 写作中<br/>草稿已过护栏"]
  writing --> pub["已发布<br/>运营执行"]
  policy --> queue["候补<br/>选错时自动递补"]
  cool["冷却中<br/>防止重复选题"] -- 到期后重新参选 --> policy
  pub --> hit["命中<br/>阅读 ≥ 5,000"]
  pub --> miss["未命中<br/>阅读低于 5,000"]
  miss -- 未命中进入冷却 --> cool
```

每一步状态变化都由策略、发布记录或阅读量自动推进。人工入口只有两个：运营领取，以及纠正。未发布的选题被“标记选错”或被护栏拦下时，草稿撤回，候补第 1 位自动递补；已发布的只“记为选错”，不撤回。

## Playbook v2 产品合同

v2 里的“机会”是一个已核验的用户问题，配上它的供给对照和至少一个可改编的角度。机会一旦被选择策略选中，就自动转成选题。只有一位评论者提到的候选问题不生成机会；这类高赞原声留在高赞原话库里。

### 字段

| 字段 | 含义 | 来源 |
| --- | --- | --- |
| 问题 | 评论研究给出的问题表述 | 评论研究：问题定义 |
| 提及人数 | 累计提及这个问题的评论者，去重计数 | 问题归属 + 评论者哈希 |
| 近 30 天新增 | 30 天内首次出现的提及人数，按评论时间统计 | 同上 |
| 涉及作品 | 问题被提到的作品篇数 | 同上 |
| 代表原声 | 3 条，高赞优先，每条可点回原文；已撤回的只显示墓碑 | 评论与点赞投影 |
| 外部回答 | 回答了这个问题的外部作品篇数，及其中最高点赞 | 问题与回答的匹配，和主题图谱共用 |
| 我方相关笔记 | 我方是否发过相关笔记，及其中最高阅读量 | 发布记录 + 创作备选的发布关联 |
| 机会类型 | 见下表，共 4 类 | 规则计算 |
| 为什么选它 | 按统一定义生成的四项：需求、缺口、可做、排名；递补时加第五项，写明替换了谁、为什么。不写自由文字 | 选择策略生成 |
| 角度 | 1–3 个角度和标题方向，每个附原声引文；标出草稿采用的那一个 | AI 任务，引文需通过校验 |
| 负责运营 | 领取人；已发布时附当前阅读量 | 领取记录 + 发布记录 |
| 生命周期状态 | 见上一节 | 机会决策表 |

### 机会类型

机会类型直接沿用 DEC-0009 的两把尺子：外部作品看点赞，≥ 200 算爆款；我方笔记看阅读，≥ 5,000 算爆款。这里不引入新的阈值。“我方做过”不是缺口，而是复用机会，所以这个字段叫“机会类型”，不叫“缺口类型”。

| 机会类型 | 判定 | 建议动作 |
| --- | --- | --- |
| 无人回答 | 外部回答作品为 0 篇，我方也没做过 | 试新，默认排在最前 |
| 回答不够好 | 有外部回答作品，但最高点赞 < 200；我方没做过 | 试新，换一个更好的切入点 |
| 外部爆款可改编 | 至少一篇外部回答作品点赞 ≥ 200；我方没做过 | 改编为 A 娃家长视角后试新 |
| 我方爆款可复用 | 我方有相关发布且阅读 ≥ 5,000 | 复用核心，换场景；阅读未达标时提示换角度 |

### 排序

排序规则只有一条，不做显著性检验：按近 30 天新增提及人数降序，相同时比累计提及人数。机会类型不参与排序，只决定“为什么选它”里缺口那一句怎么写。排名在全部合格问题里计算，前 N 名入选，其余进入候补；入选的被撤回时，由候补里排名最靠前的递补。提及不到 3 人的卡片标一个“样本少”标签，但不会被隐藏。

### 为什么选它：统一定义

每个机会的“为什么选它”都按同一顺序、同一句式，由模板和数据生成，不写自由文字。顺序就是系统做判断的顺序：先有需求，再看缺口，再确认能做，最后按规则排名。

| 项 | 句式 | 数据来源 |
| --- | --- | --- |
| 需求 | 近 30 天新增 N 人，累计 M 人 | 提及人数，按评论者去重 |
| 缺口 | 机会类型加判定依据。无人回答：已采集作品里没有回答这个问题的内容。回答不够好：外部 N 篇回答，最高 L 赞，未过 200 赞爆款线。外部爆款可改编：外部 N 篇回答，最高 L 赞，已过 200 赞爆款线，我方没做过。我方爆款可复用：我方发过 N 篇，最高阅读 R，已过 5,000 阅读爆款线 | 已有内容判断，DEC-0009 爆款线 |
| 可做 | K 个角度通过引文校验；草稿已通过内容护栏。候补写“草稿尚未生成” | 角度生成与护栏结果 |
| 排名 | 第 r 名，配额 Q 个。候补写“在候补中” | 统一排序规则 |
| 递补（仅递补时） | 替换第 r 名「问题」，原因：被标记选错（具体原因），或草稿被内容护栏拦下 | 纠正记录、护栏记录 |

首页卡片只放短版：缺口判定加排名，例如“外部已过 200 赞，我方没做过；排第 1 名”。人数已经在卡片读数里，不再重复。详情页在决策栏放完整的四项，下面注明排序规则。改句式只改模板，首页和详情页同时生效。

### 自动选择策略

系统每周一按以下顺序直接选出机会，不等待任何人批准。每一步的结果都写进决策表，记录命中的规则和策略版本。

1. **资格：** 问题必须已核验；至少有一条未撤回的代表原声，和一个通过引文校验的建议角度。
2. **冷却：** 同一个问题在冷却期内已经入选或发布过的，不再入选。未命中的问题过了冷却期，可以换角度再试。
3. **配额：** 机会卡占试新产能的一个份额。份额按近期命中率，在各个选题来源之间自动调整，并保留一个最低探索比例，避免只做已经被证明的方向。
4. **取前 N 个：** 按上面的排序规则，在配额范围内取排名最靠前的机会，并生成创作备选和草稿。
5. **内容护栏：** 草稿不得逐字引用评论原文，也不得包含能识别出具体个人的细节。这条来自 ADHD、儿童和家庭材料的隐私要求。不通过的选题直接作废，并记录原因。
6. **熔断：** 如果在观察窗口内，来自机会卡的选题命中率明显低于其他来源，份额自动降到最低探索比例并发出告警。不需要人来按停止键。

人工纠正是可选的，不阻塞任何一步，规则如下。

- **未发布的选题（待领取、写作中）：** 动作叫“标记选错”。草稿撤回，系统立即从候补里按排名递补下一名，名额保持不变。候补用完时本周少 1 个，并在首页说明。
- **已发布的选题：** 动作叫“记为选错”。笔记不撤回，也不递补，只作为调整规则的输入。
- **护栏拦截：** 和“标记选错”走同一条递补路径，由系统自动触发。
- **纠正原因：** 每个原因都写明后果。归并错了退回评论研究；不是目标人群调整资格；角度不合适只重新生成角度；近期做过就延长冷却期（从该次入选周起共 8 周，Q-61）；选“其他”时必须写一句说明。
- **撤销：** 递补的选题还没被领取时可以撤销，撤销后递补退回候补；递补已被领取时不能撤销。“记为选错”随时可以撤销。
- **“判错了”（已有内容判断）：** 要选择是“其实没回答这个问题”还是“回答类型判错了”；只影响下周的选择，不重算本周。

### 参数

参数一共 8 个：外部爆款线（200 赞）、我方爆款线（5,000 阅读）、近期窗口（30 天）、样本少阈值（3 人）、代表原声条数（3）、机会卡初始产能份额、最低探索比例、冷却期。前两个引用 DEC-0009 的定义，不在机会卡里另存一份（D-074）。后三个的首版取值见 D-075：初始产能份额和最低探索比例都是每周 8 个入选选题，冷却期 4 周。

选择策略另有两组参数，不计入上面 8 个：份额上限为试新产能的 20%（D-075）；熔断的观察窗口、最少发布数、成熟期和触发线见 D-076。

### 命中率口径

命中率等于命中篇数除以已发布篇数。撤回、没有发布的选题不进分母；发布不满 7 天、或阅读量还没回填的笔记也不进分母，未知不算未命中（D-076）。同期“其他来源”指外部爆款改写和我方复用两类选题，页面上要写明。已命中的问题移交复用通道，之后的发布计入“其他来源”里的我方复用，不再计入机会卡（D-075）。

### 不做

不做显著性检验、每千条提及率、按采集协议分组、时点回放、问卷校准、重要性打分，也不做自动发布。

## 架构设计

v2 的机会卡由一个可以随时重算的派生快照，加一张只追加的决策表组成，不再是第二套事实系统。现在机会卡建了 17 张表和视图，其中包括一套自己的问题登记（`linggan_opportunity_problem`、`_lineage`、`_taxonomy_version`）。这套登记是评论研究问题体系的一个镜像。

各层分工如下。

- **事实层：全部复用现有表，不新建。** 包括评论与作品、评论研究的问题与归属、问题与回答的匹配、我方发布与阅读量（`linggan_ops_publication`）、创作备选及其发布关联（`linggan_creation_idea_box`、`linggan_creation_publication_link`）。
- **计算层：一个定时作业。** 每小时跑一次，评论研究发布新结果后也补跑一次。需求和我方供给用 SQL 聚合算出；外部供给直接读匹配结果。还没有匹配结果的问题，以及建议角度，都提交到现有 AI 队列，沿用已有的预算和许可控制。候选作品用 0252 迁移里的问题定义向量来召回。每周一的那次运行还会执行选择策略。
- **存储：两张表。** `opportunity_card` 保存当前快照，每次整表重建，在一个事务里替换，随时可以丢掉重算。`opportunity_decision` 只追加，记录每次自动选择的结果（入选、未入选、冷却中）、命中的规则、策略版本，以及关联的创作备选。人工纠正也写进这张表，操作人字段用来区分是系统还是人。
- **接口：三个。** 本周入选与结果、机会详情、人工纠正。入选时在同一个事务里创建创作备选。
- **前端：只负责渲染。** 不做任何计算。

这样设计有四个理由。

1. **规模够小。** D-067 记录 ADHD 领域约有 414 个问题。去掉按协议、按周、按作者展开的 15.4 万行作者数据之后，整表重建对单机 PostgreSQL 来说应该是秒级。这一点要先实测确认。读写隔离靠“重建后替换”实现，不需要读取侧加锁。
2. **把可以重算的和不能重算的分开。** 卡片丢了可以重算；决策是业务事实，丢了就没了。现在的设计把大量精力花在保护可重算的数据上。
3. **只保留一份事实。** 问题体系直接读评论研究；问题合并后的跳转，优先复用评论研究自己的合并关系，这一点还需要核实。供给判断和主题图谱共用。
4. **闭环可以直接算。** 决策表连到创作备选，创作备选又连到发布和阅读量。“来自机会卡的选题命中率”只需要一条查询。

```mermaid
flowchart TB
  subgraph facts["事实层 · 全部复用现有表"]
    f1["评论与作品"]; f2["问题与归属<br/>评论研究产出"]; f3["问题与回答匹配<br/>与主题图谱共用"]; f4["我方发布与阅读"]; f5["创作备选<br/>含发布关联"]
  end
  subgraph compute["计算层"]
    job["机会刷新与选择作业（新增）<br/>每小时一次，研究发布后补跑<br/>每周一执行选择策略"]
    ai["AI 队列（现有）<br/>补齐供给匹配与建议角度<br/>引文校验不通过即丢弃"]
  end
  subgraph store["存储与接口"]
    card["机会快照表（新增）<br/>整表重建后原子替换"]
    decision["机会决策表（新增）<br/>只追加；入选时创建创作备选"]
    api["接口 × 3（新增）<br/>入选结果、详情、人工纠正"]
  end
  web["前端<br/>只渲染，不做计算"]
  facts --> job
  job <--> ai
  job --> card
  job --> decision
  card --> api
  decision --> api
  api --> web
```

新增的只有刷新作业、两张表和三个接口。其余部分都是仓库里已经在运行的能力。

## 工作流

工作流按周运转，所有决策都由系统完成。人只出现在两个地方：一是运营执行发布，这是对外动作；二是可选的人工纠正，它不阻塞任何一步。现在的机会卡在“选出机会”这一步就断了。

1. **系统持续更新机会。** 评论采集和评论研究照常运行；机会快照每小时刷新，补齐已有内容对照和角度。
2. **每周一自动选择。** 系统按选择策略在配额内选出机会，写入决策表，生成创作备选和草稿；配额外按排名进入候补。草稿没通过内容护栏时撤回，并自动递补。
3. **运营领取并写作。** 状态从“待领取”变为“写作中”，记录领取人，避免两个人写同一个选题。运营只负责执行，不负责取舍。
4. **发布并回填阅读量。** 发布到小红书是对外动作，按 AGENTS.md 的规定，要自动化必须单独授权，所以 v2 保留人工发布。发布记录通过创作备选的发布关联，回到对应的机会上。
5. **系统计算命中并自动调整。** 阅读量达到 5,000 即为命中。命中率按机会类型统计，并和其他选题来源对比。对比结果自动调整下周的配额，必要时触发自动保护。
6. **人工纠正（可选）。** 未发布的选题可以“标记选错”，系统撤回草稿并自动递补；已发布的只能“记为选错”。两种纠正都写入决策表，作为调整规则的输入。

第 5 步就是旧 playbook 阶段 4“回测与校准”的替代。它不用问卷，也不用时点回放，直接用真实发布结果来校准。

```mermaid
flowchart LR
  subgraph sys["系统"]
    s1["刷新机会<br/>每小时"] --> s2["自动选择<br/>每周一"] --> s3["生成草稿<br/>过内容护栏"]
    s6["计算命中<br/>调整下周配额"]
  end
  subgraph ops["运营"]
    s4["领取并发布<br/>只执行，不取舍"] --> s5["回填阅读量<br/>发布关联"]
  end
  subgraph fix["纠正（可选）"]
    s7["标记选错<br/>不阻塞流程"]
  end
  s3 --> s4
  s5 --> s6
  s6 -. 命中率调整下周配额 .-> s2
  s7 -. 作为规则输入 .-> s2
```

两条虚线是旧版没有的。一条是发布结果回到配额里，机会卡由此按真实命中率自我校准；另一条是人工纠正作为规则输入，它不在主链路上。

## 前端应该呈现什么

首页从“排行榜”改成“系统本周做了什么、为什么这样做、结果如何”，详情页从“指标报告”改成一个机会的完整档案。页面是给人看、给人纠正的，不是给人审批的。判断一个元素该不该上页面，只看一件事：它能不能帮人看懂系统的选择，或者发现系统选错了。

### 首页：机会

- **版面原则：首屏留给卡片。** 卡片以上只有三行：页头（标题、说明、右侧一行近 4 周表现）、已自动处理（每件一行，没有就不显示）、工具带（周次、机会类型、本周统计）。1440px 宽时首屏能看到 8 张卡。分组靠间距和浅底色，不靠分隔线。

  **已自动处理：** 护栏拦截、人工纠正每件一行，前面加“已自动处理”标记，不用提示框。自动保护触发和数据更新中才用整条提示。
- **近 4 周表现：** 页头右侧一行：命中率（命中 / 已发布）、同期其他来源、自动保护状态。点“每周明细”才展开每周条形图，条形分三段：命中、发布未命中、撤回未发布。
- **本周统计（放在工具带里，筛选框右侧）：** 日期范围、有效入选 / 配额、已领取、已发布、递补次数。
- **每个入选机会一张紧凑卡片：** 沿用 P04 卡片外框（边框、硬投影、编号块、整卡入口），内容压成五行：编号、机会类型和状态；问题（最多两行）；累计提及和近 30 天新增；为什么选它（短版：缺口判定加排名）；负责运营和动作。递补的卡片加“递补”标记。动作是“领取”或“打开草稿”，加上“标记选错”或“记为选错”。按工作区宽度排 4 / 3 / 2 / 1 列。
- **没有入选的问题（折叠）：** 候补按排名列出，第 1 位标明“自动递补下一个”；不符合资格的写明原因，比如冷却中、护栏拦截、没有合格角度。
- **往期切换：** 页头的周次选择，可以看过去各周的入选、负责运营、结果和阅读量。
- **边界状态：** 本周没有入选、自动保护已触发、数据更新中、原声已撤回、数值未知（和 0 区分开），都要有明确的中文说明。

### 详情页：决策页

详情页分两栏。左栏回答“数据是什么”：读数加分区列表，每个数字都能点开看明细。右栏回答“为什么选它、我该做什么”，是一块浅底面板，随页面滚动。宽度小于 1100px 时右栏移到读数上方。

1. **读数（左栏顶部）：** 累计提及人数、近 30 天新增、涉及作品、外部回答。每个读数都是按钮，点击切到对应分区并带上筛选，例如“近 30 天新增”打开评论分区的近 30 天范围。
2. **分区列表：** 评论、涉及作品、已有内容、历史，沿用作者详情抽屉的页签（方向键、Home、End 切换）。
   - 评论：原声、点赞、评论时间、所在作品、查看原评论；可按范围（全部或近 30 天）和排序（点赞最多或最新）筛选，每页 10 条；已撤回的只显示墓碑。
   - 涉及作品：作品、作者、作品点赞、本问题提及人数、是否回答了这个问题、打开作品；按本问题提及人数排序。
   - 已有内容：外部回答（片段、作者、点赞、判断及 AI 或人工来源、判错了）和我方相关笔记（笔记、发布周次、阅读）。“判错了”要选具体哪里错了。
   - 历史：这个问题以前转过哪些选题，结果和阅读量；被纠正过几次，原因是什么。
3. **决策栏（右栏）：** 状态与负责运营；动作（领取、打开草稿、标记选错或记为选错）；为什么选它（统一定义四项加排序规则）；选定角度，标出“草稿采用”的那一个。
4. **数字怎么算（默认折叠）：** 统计口径、数据更新时间和局限。

### 从页面上拿掉的内容

| 内容 | 拿掉的原因 | 去向 |
| --- | --- | --- |
| 证据等级、每千条提及率、Wilson 区间 | 口径不成立，用户也读不懂 | 删除 |
| 采集协议、排除计数 | 属于诊断信息，不帮助做决策 | 移到内部诊断页 |
| “重要性未校准”提示块 | 永远不会消失，等于噪音 | 并入底部的一句局限说明 |
| “用户办法：暂不可用” | 没有数据就不该占位置 | 删除，有数据时再加 |
| “先选依据类型再读取”的三个按钮 | 多一步操作，而且和上方内容重复 | 直接展示原声和作品 |
| “卡片计算于 …（UTC）” | 不是用户的语言 | 改成“x 小时前更新” |
| “来源正在更新，请稍后重试”、“从第一页重新读取” | 是锁和游标设计的副作用 | 架构改用整表替换后自然消失 |

## 前端复刻对照清单

[机会卡 v2 演示](https://claude.ai/artifact/Vy6qVUQMQ5Hw5YhBxZuW11)全部用仓库现有组件和样式搭建，页面增量样式只用现有 `--lgi-*` Token，没有新增数值。复刻时按下面四张表对应；演示专用的部分要删掉。

### 结构对照

| 页面部分 | 原样复用 | 页面新增样式 | 要点 |
| --- | --- | --- | --- |
| 外壳 | `AppShell`、`Sidebar`、`ContextBreadcrumb`、`OpportunityStatusContext` | 无 | 侧栏与面包屑沿用“机会首页 / 机会卡” |
| 首页卡片 | `OpportunityHome.module.css`：page、card（外框、硬投影、悬停）、identifier、cardLink、silent | homePage、cards、card（内边距 16、间距 8）、cardHead、kind、cardTitle、cardNums、cardWhy、owner、cardActions、badge、tags、row、off | 标题用正文字号加粗、限两行并预留两行高度，让同一行卡片对齐；读数用 18px 数字字体，不用 24px 大读数；不再用浅底事实块和“打开机会卡 ↗”页脚；4 列在工作区宽度 1080px 以上；卡内按钮 z-index 2，压在整卡链接之上 |
| 近 4 周表现 | 评论研究概览的分段条语言：research-bar、research-legend | pulse、textToggle、perfWeeks、weeks、rail、legend | 收成页头右侧一行，“每周明细”按钮带 aria-expanded，展开的明细放在浅底块里；分段条 4px |
| 工具带 | `SelectField`（C17） | toolbar、field | 周次、机会类型和本周统计在同一条工具带（Z04-T + Z04-R）；工作区内吸顶，top 取负的工作区上内边距，不用负外边距（会盖住上方一行）；不画底线；820px 以下不吸顶 |
| 结果摘要 | 无 | result | Z04-R 小字摘要，筛选后显示当前数量 |
| 提示与空态 | `InlineNotice`（C43）、`EmptyState`（C42） | note | 已自动处理用 events（徽标加一句），不用提示框；InlineNotice 只给自动保护和数据更新中 |
| 纠正与判错对话框 | `ModalDialog` + `CreatorDialogs.module.css`：dialog、form、head、body、foot、roles、help、textButton、spacer | dialog（单选框修正） | 按 S1：模态、首项聚焦、Esc 关闭、焦点回到触发按钮 |
| 按钮 | `ActionButton`（C09）：领取用 ink，打开草稿用 outline，标记选错用 quiet，对话框确认用 primary | 无 | 每个动作区最多一个 primary |
| 详情阅读页 | `Opportunity.module.css`：main、notice、section；`SelectField`、`EmptyState`；作者详情抽屉的页签交互（role=tab、方向键、Home、End） | detailHead、detail、mainCol、readouts、tabs、tabCount、panel、panelTools、pager、quote、tomb、subhead、quoteLine、by、decision、railHead、railStatus、railBlock、reasons、angles、fold | 少线：读数是 4 条单行浅底条（高 48：数字 18px、名称、“查看”），决策栏是一块浅底面板，组内只靠间距；表格只留表头一条细线，行之间不画线，悬停加浅底；全页只剩页签下一条线。决策栏排版：状态、负责运营和动作合成栏头；“为什么选它”标签在上、正文在下（正文 14 / 1.7，标签 12），缺口里的机会类型加粗，排序规则写在排名下面；角度之间空 20，引文用证据字体、不加竖线。决策栏不吸顶：内容比一屏高，吸顶会让下半部分看不到。1100px 以下决策栏移到读数上方；读数点击后切分区并把焦点放到页签上；表格滚动容器设 position: relative，免得读屏专用的列名撑宽页面；决策栏类名不要叫 rail，会和分段条冲突 |

### 共享标准修正

这三条属于“实现修正”，复刻时按 `component-sync.md` 单独声明。

1. `CreatorDialogs.module.css` 的 `.body :is(input:not([type='checkbox']), select)` 会把单选框也拉成整行 40px。应同时排除 radio。线上“加入观察目标”对话框有同样的问题。
2. `Opportunity.module.css` 的 `.reading button` 会覆盖 `ActionButton` 和对话框按钮。v2 详情页改用不含按钮规则的阅读样式，旧规则随旧详情页一起删除。
3. 读数块和分段条是第二个独立页面使用，已经满足 `component-promotion.md` 的共享组件申请条件。

### 动作与接口

演示用一个 reducer 承载全部用户动作，每个动作对应一个后端命令。界面只在命令回执确认后改变状态。字段级定义见“接口定义”一节。

| 前端动作 | 状态变化 | 需要的接口 |
| --- | --- | --- |
| 领取 | 待领取 → 写作中，记录负责运营 | 领取命令：幂等，返回负责人；已被他人领取时拒绝 |
| 标记选错（未发布） | 撤回草稿，候补第 1 位递补 | 纠正命令：返回递补对象；同一请求身份不重复递补 |
| 记为选错（已发布） | 只记录 | 纠正命令，服务端按发布状态决定不递补 |
| 撤销 | 恢复；递补退回候补 | 撤销命令：服务端校验递补尚未被领取 |
| 判错了 | 记录判错类型，下周一生效 | 判错命令 |

卡片读模型需要的字段：排名、问题、机会类型、累计与近 30 天提及人数、涉及作品、已有内容摘要、为什么选它的事实（外部回答篇数与最高赞、我方篇数与最高阅读、角度数、护栏结果）、状态、负责运营、当前阅读、递补来源、上次入选、评论列表（分页，带范围与排序参数）、涉及作品列表（含本问题提及人数和是否回答）、外部回答、我方相关笔记、角度（含“草稿采用”标记）、历史。页面级字段：周次与日期、配额、数据截至时间、近 4 周每周的入选 / 已发布 / 命中数、同期其他来源命中率、自动保护状态、已自动处理的事件、候补列表、不符合资格的问题及原因。

### 演示专用，复刻时删除

- 底部“演示控制”条（切换空态、自动保护、数据更新中）。
- 示例数据文件 `data.ts`，由接口替换。
- 页头波纹的静态替身，真实环境用原 `ContextTexture`。
- 用 `#编号` 做的页内跳转，真实环境沿用 `?problem=` 路由。
- 中文字体回退：演示没有打包 OPPO Sans，真实环境自带。
- 列表上方的“示例列出 N 条”：真实页面列出全部记录并分页，不需要这句。

## 接口定义

本节是 V0.3 的字段级接口定义，A1 的表字段、A4 的命令和 A5 的读接口都以它为准。写法沿用旧 playbook §6.7，并遵守 D-004：路径在 `/api/local/opportunity/` 下；线上字段一律 camelCase，枚举值保持 snake_case；请求体严格解码，拒绝多余字段；读错误用 `local_read_json_error` 的 `{ operation, outcome, code }` 格式。前端只能用这里列出的字段（R4），不自己计算人数、排名、命中率或机会类型。

### 公共约定

- **开关。** v1 的 `LINGGAN_OPPORTUNITY_CARD` 关闭时，v2 的路由和 v1 一样返回 404 `opportunity_card_disabled`（D-006）。v2 另有一个开关 `LINGGAN_OPPORTUNITY_V2`，取值严格等于 `enabled` 才开启；关闭时 v2 路由返回 404 `opportunity_v2_disabled`，页面继续显示 v1。`GET /api/local/opportunity/v2/status` 是唯一在关闭时也返回 200 的 v2 接口，响应 `{ "enabled": boolean }`；它只在两个开关都开启时为 true。v1 的 status 接口不改。D1 切换默认时，改这个开关的默认值。
- **身份。** `problemRef` 是评论研究的问题 ID（`linggan_comment_problem_*`），不是 v1 的 `linggan_opportunity_problem`。请求的是已合并的旧 ID 时，服务端按评论研究的合并解析返回当前问题，并在响应里填 `redirectedFrom`（RECON「§8 v2 补充勘察」8.4）。`pickRef` 是一次入选决定的 ID，同一个问题在不同周入选是不同的 `pickRef`。`decisionRef` 是决策表的行 ID。
- **周次。** `week` 用上海时区的周一日期表示，格式 `YYYY-MM-DD`；`current` 表示当前周。`weekLabel` 由服务端给出，例如“第 49 周”。
- **未知与零。** 所有计数和读数在未知时为 `null`，已知为零时为 `0`（R5）。前端对 `null` 显示“—”或对应的未知文案，不显示 0。
- **隐私。** 响应、日志和导出中都不出现评论者身份、昵称或哈希（R9）。撤回或受限的评论只返回墓碑：`text`、`likes` 为 `null`，`tombstone` 为 `true`（R10）。
- **时间。** 时间戳为 ISO-8601 UTC。评论时间是日精度日期（D-034），并标明依据：`platform` 是平台时间，`first_observed` 是没有平台时间时回退的首次入档时间（D-007）。
- **分页。** `cursor` + `limit`，响应 `page { limit, hasMore, nextCursor, asOf }`（D-004）。游标绑定 `snapshotRef`；快照已经替换时，不报错，从第一页返回，并在 `page.restarted` 写 `true`。详情或来源分页发生合并跳转时填写 `redirectedFrom`。
- **规则参数。** 页面上出现的阈值和配额都从响应的 `rules` 读取，前端不写死数字。

### 共用类型

```ts
type OpportunityKind =
  | "unanswered"              // 无人回答
  | "weakly_answered"         // 回答不够好
  | "external_hit_adaptable"  // 外部爆款可改编
  | "own_hit_reusable";       // 我方爆款可复用

type PickStatus =
  | "awaiting_claim"   // 待领取
  | "writing"          // 写作中
  | "published"        // 已发布，阅读尚未达到命中判断条件
  | "hit"              // 命中：阅读 ≥ 我方爆款线
  | "miss"             // 未命中
  | "withdrawn";       // 已撤回：未发布时被标记选错或被护栏拦下

type IneligibleReason =
  | "cooling_down"        // 冷却期内（D-075）
  | "guardrail_blocked"   // 草稿被内容护栏拦下
  | "no_valid_angle"      // 没有通过引文校验的角度（B4 之后生效）
  | "no_live_voice"       // 没有未撤回的代表原声
  | "handed_to_reuse";    // 已命中，移交复用通道（D-075）

type AnswerStatus = "direct" | "partial" | "not_applicable" | "unmatched" | "unknown"; // 与主题图谱 §8.3 同一套词
type JudgementSource = "ai" | "human";   // 有人工结论时以人工为准（R7）

type CorrectionReason =
  | "wrong_merge"           // 问题归并错了 → 退回评论研究重新归并
  | "not_target_audience"   // 不是目标人群 → 调整入选资格
  | "angle_unfit"           // 角度不合适 → 只重新生成角度，问题留在候补
  | "recently_done"         // 近期做过类似选题 → 延长这个问题的冷却期
  | "other";                // 其他 → 必须写一句说明

type DisputeKind =
  | "not_answering_this_problem"  // 其实没回答这个问题
  | "wrong_answer_status";        // 回答类型判错了

type Actor = { type: "system" } | { type: "human"; memberRef: string; displayName: string };

interface CommentRef { contentRef: string; commentExternalId: string }  // D-011

interface Voice {
  commentRef: CommentRef;
  text: string | null;          // 墓碑为 null
  likes: number | null;
  commentedOn: string | null;   // 日期；未知为 null
  timeBasis: "platform" | "first_observed" | null;
  work: { workRef: string; title: string | null };
  tombstone: boolean;
}

interface WhyFacts {               // 只给事实，句子由前端同一个模板模块组装（B3）
  demand: { recentNew: number | null; total: number | null };
  gap: {
    kind: OpportunityKind | null;  // null = 已有内容尚未判断
    externalCount: number | null;
    externalTopLikes: number | null;
    ownCount: number | null;
    ownTopReads: number | null;
  };
  feasible: {
    validAngles: number | null;    // B4 之前为 null，并在 anglesPending 写 true
    anglesPending: boolean;
    draft: "passed" | "blocked" | "not_generated";
  };
  rank: { position: number | null; quota: number; inQueue: boolean };
  backfill: null | {               // 仅递补时
    replacedPickRef: string;
    replacedProblem: string;
    replacedRank: number;
    cause: "marked_wrong" | "guardrail_blocked";
    reason: CorrectionReason | null;
    note: string | null;
  };
}

interface Rules {
  policyVersion: string;
  recentWindowDays: number;        // 30
  sampleSmallThreshold: number;    // 3
  voicesPerCard: number;           // 3
  externalHitLikes: number;        // 200，引用 DEC-0009
  ownHitReads: number;             // 5000，引用 DEC-0009
  quota: number;                   // 本周配额
  minExploration: number;          // 最低探索比例（个/周）
  cooldownWeeks: number;           // 4
  maturityDays: number;            // 7，D-076
  rankRule: "recent_new_desc_then_total_desc";
}
```

### 读：本周入选与结果

`GET /api/local/opportunity/v2/domains/{domainRef}/weeks/{week}`

往期周次从决策表读取，不依赖快照（A5）；当前周的人数和排名来自快照。

```ts
interface WeekPage {
  domain: { domainRef: string; name: string };
  week: {
    week: string;                  // 周一日期
    weekLabel: string;
    range: { start: string; end: string };
    isCurrent: boolean;
    pickedAt: string | null;       // 本周选择运行时间；未运行为 null
    nextPickAt: string;
  };
  availableWeeks: Array<{ week: string; weekLabel: string }>;  // 有决策记录的周，倒序，最多 26 周
  rules: Rules;
  data: {
    snapshotRef: string | null;
    asOf: string | null;           // 快照生成时间；前端显示“x 小时前更新”
    state: "ready" | "refreshing" | "unavailable";
    reason?: string;              // 当前周推迟原因，未知时为「生成中」
  };
  weekStats: {
    validPicks: number;            // 有效入选（不含已撤回）
    quota: number;
    claimed: number;
    published: number | null;
    backfills: number;
    shortfall: number;             // 候补用完导致本周少的个数
  };
  performance: {                   // 近 4 周，D-076 口径
    window: { start: string; end: string };
    opportunity: { hits: number | null; published: number | null; hitRate: number | null; pendingMaturity: number | null };
    otherSources: { hits: number | null; published: number | null; hitRate: number | null; label: string };
    weeks: Array<{
      week: string; weekLabel: string;
      picked: number | null; hit: number | null; publishedMiss: number | null; withdrawnUnpublished: number | null;
    }>;
  };
  autoProtection:
    | { state: "not_triggered" }
    | { state: "not_evaluable"; reason: "no_published_data" | "below_min_published" | "waiting_for_second_week" }
    | { state: "triggered"; triggeredAt: string; rule: "gap_10pp_two_weeks" | "zero_hits_15"; detail: string };
  handled: Array<{                 // 已自动处理：护栏拦截、人工纠正、递补
    decisionRef: string;
    at: string;
    kind: "guardrail_blocked" | "marked_wrong" | "recorded_wrong" | "backfilled" | "undone";
    problem: string;
    rank: number | null;
    actor: Actor;
    backfillProblem: string | null;
    backfillDecisionRef?: string | null; // 纠正事件对应的递补决策。旧接口可省略。
    reason: CorrectionReason | null;
    undoable: boolean;             // 撤销入口在这一行；递补已被领取时为 false
  }>;
  picks: PickCard[];               // 按排名；不含已撤回的入选，撤回记录见 handled
  queue: Array<{ problemRef: string; problem: string; rank: number; recentNew: number | null; total: number | null; nextBackfill: boolean }>;
  ineligible: Array<{ problemRef: string; problem: string; reason: IneligibleReason; until: string | null }>;
  ineligibleTotal: number;         // ineligible 最多返回 200 条
}

interface PickCard {
  pickRef: string;
  problemRef: string;
  problem: string;
  rank: number | null;
  kind: OpportunityKind | null;
  status: PickStatus;
  total: number | null;            // 累计提及人数
  recentNew: number | null;        // 近 30 天新增
  works: number | null;            // 涉及作品
  sampleSmall: boolean | null;            // total < sampleSmallThreshold
  why: WhyFacts;                   // 首页用短版：gap + rank
  owner: { memberRef: string; displayName: string } | null;
  reads: number | null;            // 当前阅读；未发布或未回填为 null
  backfill: boolean;
  lastPickedWeek: string | null;   // 上次入选周；从未入选为 null
  correction: null | { decisionRef: string; kind: "recorded_wrong"; reason: CorrectionReason; undoable: true };
  draft: null | { creationIdeaRef: string; creationWorkRef: string | null };
  actions: Array<"claim" | "open_draft" | "mark_wrong" | "record_wrong" | "undo">;  // 服务端按状态给出
}
```

- 往期周次的 `picks` 只有决策表能给的字段：`total`、`recentNew`、`works` 取入选时记录的值，`why` 取入选时的事实。
- 本周没有入选时 `picks` 为空数组，页面显示空态；选择还没运行时 `week.pickedAt` 为 `null`。
- `actions` 由服务端给出，前端不自己判断某个按钮能不能出现。例如递补已被领取时，不出现 `undo`（A8）。

- Q-55 / Q-56：名单次序取周决策，当前排名缺失时为 `null`，往期使用冻结排名。定义来源撤回后保留占位卡和配额，标题为「来源已撤回」，详情及分页按 `problem_not_found` 返回。Q-59 规定占位卡的 `actions` 为空，直接提交的命令按账本和授权处理。
- A4 未接入时，入选状态、负责运营、递补、纠正、动作、领取数和撤销字段延后；有入选事实仍可读取。C1 未接入时，发布和命中相关的读数为 `null`。从未生成快照且本周还没结果时，周页仍返回生成中的空周。详情和分页用 `opportunity_snapshot_unavailable` 表示尚无代际。
- Q-57：`not_evaluable.waiting_for_second_week` 表示初次差额达到阈值，连续两周判断尚未完成。

### 读：机会详情

`GET /api/local/opportunity/v2/domains/{domainRef}/problems/{problemRef}?week=`

`week` 省略时取当前周，详情返回服务端解析后的上海周一日期。问题在该周没有入选时，`pick` 为 `null`。该周已撤回的入选仍返回 `pick`，状态为 `withdrawn`，`actions` 为空。已退回候补的递补不作为入选返回。Q-55 的来源撤回仍返回 404。

```ts
interface OpportunityDetail {
  problemRef: string;
  redirectedFrom: string | null;
  problem: string;
  week: string;                   // 解析后的上海周一日期
  rules: Rules;
  data: { snapshotRef: string; asOf: string };
  readouts: { total: number | null; recentNew: number | null; works: number | null; externalAnswers: number | null };
  kind: OpportunityKind | null;
  sampleSmall: boolean | null;
  pick: PickCard | null;
  why: WhyFacts;
  voices: Voice[];                 // 代表原声，最多 voicesPerCard 条，高赞优先
  angles: Array<{
    angleRef: string;
    title: string;
    rationale: string;
    citation: { commentRef: CommentRef; quote: string | null; tombstone: boolean };
    adoptedByDraft: boolean;
  }>;                              // B4 之前为空数组，why.feasible.anglesPending 为 true
  existing: {
    external: Array<{
      workRef: string;
      title: string | null;
      author: { creatorId: string; name: string | null };   // 姓名未知为 null（D-046）
      likes: number | null;
      status: AnswerStatus;
      source: JudgementSource;
      excerpt: string | null;       // 回答片段，来自通过引文校验的片段
      disputable: boolean;
    }> | null;                      // B1 之前为 null，表示尚未判断
    own: Array<{
      publicationRef: string;
      title: string | null;
      week: string | null;
      reads: number | null;
    }> | null;                      // B2 之前为 null
  };
  history: Array<{
    week: string; weekLabel: string;
    pickRef: string;
    status: PickStatus;
    reads: number | null;
    corrections: Array<{ decisionRef: string; kind: "marked_wrong" | "recorded_wrong"; reason: CorrectionReason; at: string; undone: boolean }>;
  }>;
}
```

### 读：评论与涉及作品

`GET /api/local/opportunity/v2/domains/{domainRef}/problems/{problemRef}/comments?scope=all|recent&sort=likes|newest&cursor=&limit=`

- `limit` 默认 10，范围 1–50。`scope=recent` 按 `rules.recentWindowDays`。
- 响应 `{ items: Voice[]; total: number; page; redirectedFrom?: string }`。`total` 是当前范围内的评论条数。

`GET /api/local/opportunity/v2/domains/{domainRef}/problems/{problemRef}/works?cursor=&limit=`

- 按本问题提及人数降序，未知排末尾，人数相同按 `workRef`（Q-58）。`limit` 默认 10，范围 1–50。
- 响应 `{ items: Array<{ workRef: string; title: string | null; author: { creatorId: string; name: string | null }; likes: number | null; mentioners: number | null; answer: { status: AnswerStatus; source: JudgementSource } | null }>; total: number; page; redirectedFrom?: string }`。`answer` 为 `null` 表示尚未判断。

### 命令

四个命令都是 `POST`，只追加决策行，不改不删（A4）。操作人取自服务端登录会话（`ops_auth::current_member`），不信任请求体（RECON「§8 v2 补充勘察」8.6）。每个请求带 `requestRef`（UUID）：同一个 `requestRef` 和相同请求体重复提交，返回同一命令结果（`outcome`、`code`、`decisionRef`、`shortfall`）。回执表只保存账本事实，每次响应的卡片按当前账本和可见性生成，按 Q-54、Q-55、Q-59 处理撤回来源。同一个 `requestRef` 配不同请求体，返回 409 `request_identity_conflict`。

| 命令 | 路径 | 请求体 |
| --- | --- | --- |
| 领取 | `/api/local/opportunity/v2/picks/{pickRef}/claim` | `{ requestRef }` |
| 纠正 | `/api/local/opportunity/v2/picks/{pickRef}/corrections` | `{ requestRef, reason: CorrectionReason, note: string \| null }` |
| 撤销 | `/api/local/opportunity/v2/corrections/{decisionRef}/undo` | `{ requestRef }` |
| 判错 | `/api/local/opportunity/v2/problems/{problemRef}/supply-disputes` | `{ requestRef, workRef: string, kind: DisputeKind, note: string \| null }` |

回执：

```ts
interface CommandReceipt {
  requestRef: string;
  outcome: "applied" | "rejected";
  code: string | null;             // 成功时为 null，或补充说明，例如 "already_claimed_by_you"
  decisionRef: string | null;
  actor: Actor;
  pick: PickCard | null;           // 命令后的入选状态
  backfill: null | { pickRef: string; problemRef: string; problem: string; rank: number };
  shortfall: boolean;              // 候补用完，本周少 1 个
  effectiveWeek: string | null;    // 判错：生效的周一
}
```

- **领取：** 只允许 `awaiting_claim`。自己重复领取返回 `applied` 和 `already_claimed_by_you`，不追加新行。已被他人领取时拒绝，回执里 `pick.owner` 是当前负责人。
- **纠正：** 是否已发布由服务端按发布关联判断。未发布的选题写“标记选错”，撤回草稿；所在周是当前周时，按排名递补仍为已核验的首位候补，候补用完时 `shortfall` 为 `true`；往期未发布的只撤回，不递补。已发布的写“记为选错”，不撤回、不递补。`reason = "other"` 时 `note` 必须是非空的一句话，长度 1–200 字。
- **撤销：** 目标是“标记选错”时，只有递补还没被领取才允许：原选题恢复，递补退回候补。目标是“记为选错”时随时允许。
- **判错：** 记录判错类型；`effectiveWeek` 是下一个周一，本周不重算（B6）。

### 错误码

读接口：

| HTTP | code | 场景 |
| --- | --- | --- |
| 404 | `opportunity_card_disabled` | v1 开关关闭（D-006） |
| 404 | `opportunity_v2_disabled` | v2 开关关闭 |
| 404 | `domain_not_found` | 领域不存在或不在本机范围 |
| 404 | `problem_not_found` | 问题不存在，或不属于该领域 |
| 400 | `week_invalid` | 周次不是周一日期，也不是 `current` |
| 400 | `query_invalid` | `scope`、`sort` 或 `limit` 不合法 |
| 400 | `invalid_cursor` | 游标签名不对或已损坏 |
| 503 | `opportunity_snapshot_unavailable` | 还没有生成过任何快照 |

命令（409 和 422 的回执是 `CommandReceipt`，`outcome = "rejected"`）：

| HTTP | code | 场景 |
| --- | --- | --- |
| 401 | `not_authenticated` | 没有有效登录会话 |
| 404 | `pick_not_found` / `decision_not_found` / `problem_not_found` | 目标不存在 |
| 409 | `request_identity_conflict` | 同一个 `requestRef` 配了不同请求体 |
| 409 | `opportunity_command_busy` | 发布关联证据被并发写入。事务回滚，无持久化回执，稍后用同一个 `requestRef` 重试 |
| 409 | `claimed_by_other` | 已被他人领取 |
| 409 | `pick_not_claimable` | 状态不是待领取 |
| 409 | `pick_withdrawn` | 选题已撤回，不能再纠正 |
| 409 | `already_corrected` | 已有未撤销的纠正 |
| 409 | `backfill_already_claimed` | 递补已被领取，不能撤销 |
| 409 | `not_undoable` | 目标不是可撤销的纠正 |
| 422 | `correction_note_required` | 选“其他”但没写说明，或说明超长 |
| 422 | `dispute_target_invalid` | 判错的作品不在该问题的外部回答里 |

### 覆盖核对

“卡片读模型需要的字段”和页面级字段（见“动作与接口”）与本节的对应关系：

| 需要的字段 | 接口字段 |
| --- | --- |
| 排名、问题、机会类型 | `PickCard.rank`、`problem`、`kind` |
| 累计与近 30 天提及人数、涉及作品 | `total`、`recentNew`、`works`；详情 `readouts` |
| 已有内容摘要、为什么选它的事实 | `why.gap`、`why`（`WhyFacts`） |
| 状态、负责运营、当前阅读 | `status`、`owner`、`reads` |
| 递补来源、上次入选 | `why.backfill`、`backfill`、`lastPickedWeek` |
| 评论列表（分页，范围与排序） | `.../comments` |
| 涉及作品列表（本问题提及人数、是否回答） | `.../works` 的 `mentioners`、`answer` |
| 外部回答、我方相关笔记 | `existing.external`、`existing.own` |
| 角度（含草稿采用） | `angles[].adoptedByDraft` |
| 历史 | `history` |
| 周次与日期、配额、数据截至 | `week`、`rules.quota`、`data.asOf` |
| 近 4 周每周入选、已发布、命中 | `performance.weeks` |
| 同期其他来源命中率 | `performance.otherSources` |
| 自动保护状态 | `autoProtection` |
| 已自动处理的事件 | `handled` |
| 候补列表、不符合资格的问题及原因 | `queue`、`ineligible` |

## 必须保留的硬约束

旧版 15 条硬规则保留 7 条，再加上“证据可追溯”和无人值守新增的两条，共 10 条。这些规则成本低，但去掉任何一条，产品的可信度或合规性都会直接受损。没有人工审核之后，它们就是唯一的防线，必须由代码强制执行。

| 规则 | 保留的理由 |
| --- | --- |
| 每个数字都能点回评论和作品（证据可追溯） | 这是整个项目的立足点，也是事后纠正的前提 |
| 评论者只存哈希，接口和导出中不出现评论者身份（R9） | ADHD 和儿童相关材料的隐私要求 |
| 撤回和受限的内容只显示为墓碑（R10） | 合规要求，且已有现成的实现 |
| AI 输出必须通过结构校验和引文校验，不合格就丢弃（R15） | 防幻觉最便宜、也最有效的一道关 |
| 有人工结论时，以人工为准（R7） | 与“判错了”和“不该选”两个按钮配套使用 |
| 缺数据就显示为空，不用 0 代替（R5） | 避免把“未知”误读成“没有” |
| 前端不计算指标（R4） | 口径只在一个地方定义 |
| 特性开关，关闭时不影响现有页面（R14） | 让新旧版本可以并行过渡 |
| 内容护栏：草稿不逐字引用评论，不含可识别个人的细节（新增） | 系统产出会变成公开发布的内容，而没有人把关 |
| 每个自动决定都写明规则和策略版本；熔断自动生效（新增） | 无人值守时，可解释和自动止损代替人工审核 |

放宽或移除的有 7 条：R1 只对事实表和决策表生效，快照表允许整表替换；R2 只在 AI 结果上记录版本；R3 参数精简到 8 个（D-075）；R6 的质量门改为持续监控纠正率；R8 作者排序改为按人数；R11 改为 30 天滚动窗口，不再按自然周切分；R12 时点一致推迟。R13 任务幂等是基础工程约定，继续遵守，不需要单独列出。

## 迁移路径

按“先接闭环、再补供给、最后拆旧机器”的顺序推进。前三个阶段只新增东西，不删除任何旧的内容，所以随时可以停下来。开工前先在本机库上实测一次“整表重建”的耗时，验证架构部分的假设。

1. **A 接上闭环，从小份额起步。** 新增决策表和选择策略；入选时生成创作备选；首页改成“本周入选与结果”。需求数据暂时沿用现有的提及人数。份额从最低探索比例开始，熔断从第一天起生效。
   - 门槛：在无人介入的情况下，连续每周按时产出入选名单和创作备选。
2. **B 补上供给。** 先确认能否直接复用主题图谱的问题与回答匹配；不能复用时，新建一个带引文校验的 AI 任务。然后接入我方发布匹配、缺口类型、建议角度和内容护栏。
   - 门槛：供给判断的纠正率可以算出来；内容护栏的拦截记录可以查。
3. **C 结果回流与自动调份额。** 发布关联回到机会上；计算命中；份额按命中率自动上调或下调。
   - 门槛：至少一批入选的选题完成发布，并回填了阅读量；份额至少自动调整过一次。
4. **D 下线旧机器。** 停掉旧的指标和卡片作业。用前向迁移移除这些表：周期指标、作者密度、卡片变更队列与周期索引、来源事件与守卫、影子指标。自建的问题登记要先确认合并跳转的替代方案。旧 playbook 移到归档。
   - 门槛：v2 稳定运行。删表不可逆，按 AGENTS.md 的规定需要一次明确授权。

评论者哈希、提及投影、平台时间投影、墓碑机制都继续使用，它们是旧版里真正有价值的部分。

## 需要负责人裁定的问题

开工前需要 Mog 裁定 8 件事。这些都是一次性的策略设定，定下来之后，系统就按策略自动运行。第 1、2、3 件会改变架构，最优先。

**2026-12-07 已全部裁定**，结论见 DECISIONS.md D-071 至 D-078，各条后面注明了对应编号。

- [x] **产品位置：** 机会卡是保持独立入口，还是并入主题图谱，作为它的“需求侧视图”？ → D-071：独立入口，定位为选题池的一个来源。
- [x] **供给判断：** 是否复用主题图谱手册 §8.3 的问题与回答匹配，而不是继续用机会卡阶段 2 的独立方案？ → D-072：复用，以 V0.2 第 3 项核实为前提。
- [x] **废止旧决定：** 是否接受删除显著性检验、按协议分组和时点回放？这会废止或改写 D-030、D-038、D-042、D-043、D-063 等一批决定，以及 playbook 阶段 4。同时也要确认取消 DEC-0009 里“Mog 拍板、采纳率达标后升级”那一段。 → D-073：删除前两项，时点回放推迟；DEC-0009 只对机会卡改写，前 4 周纠正率超过 30% 退回建议模式。
- [x] **缺口阈值：** 是否直接使用 DEC-0009 的两把尺子，外部 ≥ 200 赞、我方 ≥ 5,000 阅读？ → D-074：直接引用 DEC-0009。
- [x] **初始参数：** 机会卡的初始产能份额、最低探索比例、冷却期各取多少？ → D-075：每周 8 个，冷却 4 周，上限 20%。
- [x] **熔断线：** 命中率比其他来源低多少、持续多久，算“明显低于”并触发熔断？ → D-076。
- [x] **自动化边界：** 系统是否也自动生成完整草稿（创作模块已经能做正文、封面和内页）？发布到小红书是否继续由运营手动执行？按 AGENTS.md，自动对外发布需要单独授权。 → D-077：系统出完整草稿，运营手动发布。
- [x] **范围：** 第一版是否只服务 ADHD 领域？ → D-078：只服务 ADHD。

以下几点已由 V0.2 在本机库上只读核实（RECON.md「§8 v2 补充勘察」，2026-12-07）：需求侧重建聚合约 330–350ms；ADHD 已核验问题 37 个，都有未撤回原声；主题图谱的问题与回答匹配没有真实结果，匹配条目也不带评论研究的问题 ID，D-072 的复用前提不成立，改走 B0；评论研究自带问题合并跳转，A1 可以直接用它的问题 ID。

## 实施任务卡

任务按迁移路径分成五个阶段：V0 开工准备、A 接上闭环、B 补上供给、C 结果回流、D 下线旧机器。卡片格式沿用旧 playbook §7（前置、目标、要求、验收、禁止）。每张卡对应一个独立分支和 PR，分派时用旧 playbook 附录 B 的提示模板。每个阶段末尾有一道门槛（GA–GD），负责人确认后才进入下一阶段。

### 交接材料

- **前端定稿：** 机会卡 v2 演示，版本 1796623632-b50b。首页和详情页以这一版为准，复刻按上面的“前端复刻对照清单”逐项对应。
- **演示源码：** OpportunityV2.tsx、OpportunityV2.module.css、data.ts、main.tsx、build.mjs。在 V0.3 放进 docs/opportunity/v2-demo/，只作参考，不进构建。
- **规格：** 本文在 V0.3 定稿为 docs/opportunity/playbook-v2.md，作为 v2 唯一规格来源。

### 通用约束

下面几条每张卡都适用，卡片里不再重复。

- 迁移只做前向，编号接在 main 的链头之后，按合并顺序分配（2026-12-07 main 已用到 0256，所以 v2 从 0257 起；开工和合并前都要重新核对）。新迁移同时登记到 scripts/local-runtime.sh 和 apps/api/src/local\_web/full\_schema\_fixture.rs，并用 scripts/test-local-runtime-schema.sh 验证。
- 新接口和新页面都放在现有机会卡开关之后（opportunity\_api.rs 的 routes(enabled)）。D 阶段之前，v1 的路由、页面和表都不改不删。
- 真实采集、模型外发、本机运行库和生产环境迁移、对外发布、删表，都需要单独的明确授权。任务卡写了“要做”，不等于已经授权。
- 验证证据写进 PROGRESS.md，格式和现有记录一致：命令、退出码、通过数。遇到旧 playbook §3.3 的停止条件，写入 QUESTIONS.md 并停下。

### 依赖与并行

| 卡 | 前置 | 可以并行 |
| --- | --- | --- |
| V0.1 负责人裁定 | 无 | V0.2、F1 |
| V0.2 本机只读核实 | 无 | V0.1、F1 |
| V0.3 规格定稿 | V0.1 | F1 |
| F1 共享样式修正 | 无 | 任何时候 |
| A1 快照表与决策表 | V0.1 第 1–3 件、V0.2 | 无 |
| A2 快照刷新作业 | A1 | 无 |
| A3 每周选择策略 | A2 | A5 |
| A4 命令接口 | A3 | A5、A6、A7 |
| A5 读接口 | A2 | A3、A4 |
| A6 前端首页 | A5（可先对接口桩开发） | A7 |
| A7 前端详情页 | A5（同上） | A6 |
| A8 前端动作接线 | A4、A6、A7 | 无 |
| B0 外部回答匹配任务 | A2、模型外发授权 | B2、B4 |
| B1 外部供给 | V0.1 第 2 件、A2、B0 | B2、B4 |
| B2 我方供给 | A2 | B1、B4 |
| B3 机会类型与理由事实 | B1、B2 | B4 |
| B4 建议角度 | A2 | B1、B2、B3 |
| B5 内容护栏 | B4、V0.1 第 7 件 | B6 |
| B6 判错生效 | A4、B1 | B5 |
| C1 发布回流与命中率 | A3、B2 | 无 |
| C2 自动调份额与熔断 | C1 | 无 |
| D1 停旧作业 | GC | 无 |
| D2 删表迁移 | D1、删表授权 | D3 |
| D3 清理前端与文档 | D1 | D2 |

### 阶段 V0：开工准备

#### V0.1 负责人裁定

- **状态：** 2026-12-07 完成，见 DECISIONS.md D-071 至 D-078。
- **执行：** Mog
- **前置：** 无
- **目标：** 对“需要负责人裁定的问题”里的 8 件事逐条给出结论，写入 DECISIONS.md，编号从 D-071 起。
- **要求：**
  - 第 1–3 件先定。它们决定 A1 的表结构和 B1 的做法。
  - 第 5、6 件给出具体数值和单位：初始产能份额、最低探索比例、冷却期、熔断线和观察窗口。
  - 第 3 件同时列出被废止或改写的旧决定编号。
- **验收：** 8 件事各有一条 D 记录；参数都有数值和单位；QUESTIONS.md 里没有和这 8 件相关的未答问题。
- **若遇到：** 某件暂时定不了，就写明默认值和复议时间，不阻塞 A 阶段。第 1、2、3 件除外。

#### V0.2 本机只读核实

- **前置：** 无
- **目标：** 核实提案里没有核实的事，结果写进 RECON.md 新增的“§8 v2 补充勘察”。
  1. ADHD 领域已核验的问题数，以及其中至少有一条未撤回原声的问题数。
  2. 快照重建的计算耗时：只读执行重建要用的聚合查询（不写入），记录耗时。写入部分在 A2 的隔离库测试里补测。
  3. 主题图谱手册 §8.3 的问题与回答匹配是否已有真实结果，覆盖多少问题。
  4. 评论研究自身是否有问题合并关系，能否替代 linggan\_opportunity\_problem\_lineage 的跳转。
  5. 从一条创作备选（linggan\_creation\_idea\_box）经发布关联（linggan\_creation\_publication\_link）到我方发布（linggan\_ops\_publication）和阅读量，给出实际可用的关联路径。
  6. 现有本机登录身份怎么取，供 A4 记录操作人；告警走哪个现有通知渠道，供 C2 使用。
- **要求：** 真实库只允许 SELECT；结果只写聚合数字，不写评论内容。
- **验收：** 每项都有命令和输出；查不到的写“未找到”，并说明查找方法。
- **禁止：** 修改代码；为了勘察写库。

#### V0.3 规格定稿与文档落库

- **状态：** 2026-12-07 完成。文档落库、旧 playbook 标注和 HANDOFF 阅读顺序见 PR #708；字段级接口定义见“接口定义”一节。
- **前置：** V0.1
- **目标：**
  - 本文定稿为 docs/opportunity/playbook-v2.md。按旧 §6.7 的写法补全字段级接口定义：本周入选、机会详情、评论和作品列表、四个命令的请求与回执、错误码。
  - 旧 playbook.md 顶部注明“v1，阶段 D 完成后归档”，正文不改。
  - HANDOFF.md 增加 v2 的阅读顺序。
  - 演示源码放进 docs/opportunity/v2-demo/，附一段说明：怎么构建、哪些是演示专用。
- **验收：** ci-preflight 通过；文档互链有效；接口定义覆盖“卡片读模型需要的字段”和页面级字段的每一项。
- **禁止：** 修改代码。

#### F1 共享样式修正

- **前置：** 无
- **目标：**
  - 修正 CreatorDialogs.module.css：.body :is(input:not(\[type='checkbox'\]), select) 同时排除 radio，单选框不再被拉成整行 40px。
  - 按 docs/design/components/component-promotion.md，为读数条和分段条提交共享组件申请。批准前，两者先放在页面内实现。
- **要求：** 按 docs/design/lids/component-sync.md 声明为实现修正；“加入观察目标”对话框一起回归。
- **验收：** 相关对话框测试通过；附修正前后单选框尺寸的截图。

### 阶段 A：接上闭环

#### A1 快照表与决策表

- **前置：** V0.1 第 1–3 件、V0.2
- **目标：** 新增迁移，建两张表，表名用 linggan\_opportunity\_v2\_ 前缀，和 v1 的 17 张表区分开。
  - 快照表：每张卡一行，字段按“接口定义”里 `PickCard`、`WhyFacts` 和详情 `readouts` 需要的事实，带 snapshot\_ref 和 computed\_at；整表在一个事务里替换。
  - 决策表：只追加。每行一个决定：周次、问题、结果（入选、候补、冷却中、不合格、撤回、递补、领取、纠正、撤销、判错）、命中规则、策略版本、操作人类型（系统或人）和操作人、请求身份、关联创作备选、原因。
- **要求：**
  - 用触发器禁止决策表的 UPDATE 和 DELETE，写法参照 0252 的 immutable 触发器。
  - 请求身份加唯一约束，保证命令幂等。
  - 问题身份用评论研究的问题 ID，不引用 linggan\_opportunity\_problem（D 阶段要删）。V0.2 已证实评论研究有合并解析（`linggan_comment_problem_resolution`），但本机没有真实合并边，合并跳转用合成数据测试。
  - 决策表的结果枚举、纠正原因和判错类型与“接口定义”的 `PickStatus`、`IneligibleReason`、`CorrectionReason`、`DisputeKind` 一致。
- **验收：** 迁移在隔离库通过；test-local-runtime-schema.sh 通过；有测试证明决策表的 UPDATE、DELETE 和重复请求身份都会被拒绝。
- **禁止：** ALTER v1 的表；在本机运行库执行迁移。

#### A2 快照刷新作业（需求侧）

- **前置：** A1
- **目标：** 定时作业每小时重建一次快照，评论研究发布新结果后补跑一次。本卡只算需求侧：累计提及人数、近 30 天新增、涉及作品、3 条代表原声、排名。
- **要求：**
  - 提及人数复用现有提及投影和评论者哈希，不另写一套资格判断。现有提及投影按 v1 的问题登记建键，v2 读取时把“v1 问题 ID → 评论研究问题 ID”的映射收在一个视图里，D2 改挂时只换这个视图。
  - 近 30 天按评论时间计算：有平台时间用平台时间，没有就回退到首次入档时间（D-007），并记录依据（`timeBasis`）。不能把没有平台时间的评论直接排除：V0.2 的只读计算这样做后，114 个问题与评论者组合里有 86 个被排除，近 30 天新增全为 0。窗口取 V0.1 定下的参数。
  - 排名按统一排序规则，全部合格问题一起排。
  - 供给字段写 NULL 表示未知（R5），不写 0。
  - 重建在一个事务里替换整表；同一份数据重复运行，结果相同。
  - 撤回和受限的评论只留墓碑（R10）；快照里不出现评论者身份（R9）。
- **验收：** 同一份数据连续重建两次，结果逐字节一致；在 V0.2 规模的合成数据上记录重建耗时，写入 PROGRESS；墓碑、未知值、样本少（不到 3 人）、无平台时间回退到首次入档时间各有测试。
- **禁止：** 在 Rust 和 SQL 里各算一遍同一个指标。

#### A3 每周选择策略

- **前置：** A2
- **目标：** 每周一按资格、冷却、配额、取前 N 的顺序选出机会。入选的在同一个事务里写决策并创建创作备选；配额外的按排名写为候补。
- **要求：**
  - 每一步结果都写决策表，带命中规则和策略版本。
  - 同一周重复运行，不产生第二批决定。
  - Q-52：快照须在上海本周周一开始后通过同代验证，验证距当前不超过 90 分钟，且没有更新的待投影。周一未就绪时同周补跑，首次完成锁定本周结果。推迟原因进入限频日志，上海周一中午仍无结果时走既有就绪告警渠道，成功后恢复。
  - Q-54：已入选问题随后撤回定义时，保留原决策、备选记录和本周占用。读路径停供受限来源；A3 不重选。
  - 创作备选复用 content\_workbench/store.rs 的现有创建逻辑，不直接写表。
  - A 阶段份额固定为最低探索比例。
  - 熔断判断在本卡实现。没有已发布数据时返回“未触发，缺发布数据”，不能当成通过；真实命中数据由 C1 接入。
  - 资格里“至少一个通过引文校验的角度”在 B4 之前暂时跳过，并在决策里记录“角度未接入”。
- **验收：** 测试覆盖正常入选、冷却排除、候补排序、配额为 0、同一周重跑、熔断空输入。
- **禁止：** 自动发布；不写决策表直接改快照状态。

#### A4 命令接口

- **前置：** A3
- **目标：** 实现领取、纠正、撤销、判错四个命令。
- **要求：**
  - 领取：幂等；已被他人领取时拒绝，并返回当前负责人。
  - 纠正：未发布的撤回草稿，并递补候补第 1 位；已发布的只记录。是否已发布由服务端判断，不信任前端传来的状态。候补用完时回执写明“本周少 1 个”。
  - 撤销：递补还没被领取时，恢复原选题，递补退回候补；已被领取时拒绝。“记为选错”随时可以撤销。
  - 判错：记录判错类型，到下周一的运行才生效。
  - 纠正原因用固定枚举，选“其他”必须带一句说明；每个原因的后果按 playbook-v2 执行。
  - 每个命令带请求身份。重复提交返回原命令结果，卡片按当前账本和可见性生成。命令只追加决策行。
- **验收：** 每个命令都有成功、重复提交、并发冲突（两人同时领取、同时纠正）三类测试，并发测试在真实 PostgreSQL 上跑。
- **禁止：** 只在前端做的校验；物理删除任何行。

#### A5 读接口

- **前置：** A2；A3 完成后补上入选状态
- **目标：** 本周入选与结果、机会详情两个读接口，以及详情页评论和作品列表的分页。
- **要求：**
  - 字段按 playbook-v2 的接口定义，严格解码并拒绝多余字段，沿用 v1 read\_model 的做法。
  - 评论列表支持范围（全部或近 30 天）和排序（点赞或时间）；作品列表按本问题的提及人数排序。
  - 分页游标绑定 snapshot\_ref。快照已经替换时，从第一页返回并在回执里标明，不报错。
  - 往期周次从决策表读，不依赖快照。
  - 页面级字段一次返回：周次、配额、数据截至、近 4 周统计、其他来源命中率、自动保护状态、已自动处理的事件、候补、不合格问题及原因。
- **验收：** 接口测试覆盖开关关闭、空周、墓碑、未知值、分页跨快照；响应示例写进 PROGRESS。
- **禁止：** 在接口层计算指标或排名。

#### A6 前端首页

- **前置：** A5；可以先对接口桩开发
- **目标：** 按“前端复刻对照清单”1:1 实现首页：页头和近 4 周一行、已自动处理、吸顶工具带、紧凑卡片（4、3、2、1 列）、候补折叠、往期表格、边界状态。
- **要求：**
  - 只用现有组件和 --lgi-\* Token；页面增量样式放在 v2 专属的 module.css。
  - “为什么选它”的句式放在一个模板模块里，首页短版和详情完整版共用。
  - 路由沿用 ?problem=；开关关闭时仍显示 v1。
  - 删掉演示专用的内容：演示控制条、data.ts、用编号做的页内跳转、“示例列出 N 条”。
- **验收：** 组件测试覆盖五种边界状态；1440、1280、1024、720、390px 五种宽度无横向溢出；npm run verify 通过；和演示页逐区截图比对。

#### A7 前端详情页

- **前置：** A5；可以先对接口桩开发
- **目标：** 两栏详情页：读数条、四个页签、分页列表、决策栏、数字怎么算。
- **要求：**
  - 页签沿用作者详情抽屉的键盘交互。
  - 读数点击后切换页签、带上筛选，并把焦点放到页签上。
  - 决策栏不吸顶；1100px 以下决策栏移到读数上方。
  - 表格滚动容器设 position: relative。
  - 旧详情页的 .reading button 规则不能带进来。
- **验收：** 键盘路径测试（Tab、方向键、Home、End）；五种宽度无横向溢出；墓碑和未知点赞显示正确。

#### A8 前端动作接线

- **前置：** A4、A6、A7
- **目标：** 领取、标记选错、记为选错、撤销、判错接到命令接口。
- **要求：**
  - 收到命令回执后才改界面；失败时说明原因，保留原状态。收到 `opportunity_command_busy` 时提示「稍后重试」，沿用原 `requestRef`。
  - 纠正和判错用 ModalDialog，按 S1：首项聚焦、Esc 关闭、焦点回到触发按钮。
  - 结果通过 aria-live 播报；递补已被领取时不显示撤销按钮。
  - Q-60：机会卡撤回的草稿在创作工作台显示「已撤回」；撤回后的卡片不再提供「打开草稿」。
  - Q-61：
    - Q-63：「归并错了」提交成功后显示「去评论研究核对归并」，直达当前问题档案。无归并配对编号时，运营结合定义和支持原声跟进。
    - 同一 PR 补 A3 冷却查询的后端增量：未撤销的 `recently_done` 纠正，让该问题从那次入选所在周起冷却共 8 周，并补测试。
  - Q-64：未发布的「标记选错」退出名单，按回执显示递补或短缺。已发布的「记为选错」保留原卡和发布结果，按回执显示撤销入口。
- **验收：** 每个动作都有成功、失败、重复点击的测试；对话框键盘测试；交互到绘制的时间记录进 PROGRESS（演示实测约 30ms，可作参照）。

#### GA 阶段 A 门槛

- 无人介入，连续每周一按时产出入选名单和创作备选。周数由负责人确认，建议至少 2 周。
- 决策表能回答每张卡为什么入选、谁领取了、有没有被纠正。
- 前 4 个完整选择周的纠正率不超过 30%（D-073）；超过时退回建议模式，进入 B 阶段前由负责人重新确认。
- 记录每周合格问题数和候补数。V0.2 时 ADHD 只有 37 个已核验问题，按每周 8 个、冷却 4 周大约一个月轮一遍；如果近 30 天新增仍普遍为 0、排名区分度很低，提前按 D-075 复核配额。
- 本机发布单独授权，部署回执写进 PROGRESS。

### 阶段 B：补上供给

#### B0 外部回答匹配任务

- **前置：** A2；模型外发授权
- **来源：** V0.2 第 3 项核实，主题图谱 229 份研究结果的问题与回答匹配全为空，匹配条目也不带评论研究的问题 ID。按 D-072 的预案，先建这个任务，B1 再接入它的结果。
- **目标：** 对每个合格问题，召回候选外部作品，用 AI 判断作品是否回答了这个问题，产出问题级的回答判断。
- **要求：**
  - 候选作品用 0252 的问题定义向量召回；每个问题的候选数和单次预算写进参数，走现有 AI 队列，沿用已有的预算和许可控制。
  - 判断状态用主题图谱 §8.3 的同一套词（`direct`、`partial`、`not_applicable`、`unmatched`、`unknown`），并写明回应了哪部分、还剩什么。
  - 每条判断带作品里的回答片段引文；结构校验或引文校验不通过就丢弃（R15）；记录模型和提示词版本（R2）。
  - 结果按评论研究的问题 ID 存储，只追加；人工判错（B6）覆盖 AI 结论（R7）。结果设计成主题图谱以后也能直接读取的问题级事实，不再各建一套供给判断。
- **验收：** 校验失败被丢弃、引文找不到、召回为空（未知，不是 0）、人工覆盖各有测试；在合成数据上记录单问题的调用次数和耗时。
- **禁止：** 未经授权的模型外发；复制或改写主题图谱现有的研究结果。

#### B1 外部供给接入

- **前置：** V0.1 第 2 件、V0.2 第 3 项、A2、B0
- **目标：** 快照补上外部回答篇数和最高点赞，详情页“已有内容”补上外部回答列表。
- **要求：**
  - 读 B0 产出的问题级回答判断（V0.2 已证实主题图谱 §8.3 的匹配不能直接复用），不复制、不重算。还没有判断结果的问题为未知。
  - 每条判断标明来自 AI 还是人工；有人工结论时以人工为准（R7）。
- **验收：** 有匹配、无匹配、尚未判断（未知）三种情况各有测试；未知不写 0。
- **禁止：** 未经授权的模型外发。

#### B2 我方供给接入

- **前置：** V0.2 第 5 项、A2
- **目标：** 快照补上我方相关笔记篇数和最高阅读，详情页补上我方笔记列表。
- **要求：** 从创作备选的发布关联和我方发布读取；阅读量取最新一次回填的值；爆款线引用 DEC-0009，不在机会卡里另存一份。
- **验收：** 有发布、无发布、阅读未回填三种情况各有测试。

#### B3 机会类型与“为什么选它”的事实

- **前置：** B1、B2
- **目标：** 按四类规则算出机会类型；快照输出“为什么选它”需要的结构化事实：外部篇数与最高赞、我方篇数与最高阅读、角度数、护栏结果、排名、递补来源。
- **要求：** 后端不拼句子，前端模板只做文字组装、不做判断。供给未知时机会类型也为未知，卡片写“已有内容尚未判断”。
- **验收：** 爆款线边界（199 和 200 赞、4,999 和 5,000 阅读）有测试；未知情况有测试。

#### B4 建议角度

- **前置：** A2；模型外发授权
- **目标：** 每个合格问题生成 1–3 个角度和标题方向，每个角度附一条原声引文。
- **要求：** 走现有 AI 队列；结构校验或引文校验不通过就丢弃（R15）；记录模型和提示词版本（R2）；引文必须能在这个问题的原声里逐字找到。
- **验收：** 有校验失败被丢弃的测试，有引文找不到的测试；撤掉 A3 里“角度未接入”的临时跳过。

#### B5 内容护栏

- **前置：** B4、V0.1 第 7 件
- **目标：** 草稿生成后做检查：不逐字引用评论原文，不含能识别出个人的细节。不通过的选题作废，并自动递补。
- **要求：** 递补走 A4 的同一条路径，操作人记为系统；拦截原因写进决策表，首页“已自动处理”能读到。逐字引用的判定规则写进 playbook-v2，取值由负责人确认。
- **验收：** 通过、逐字引用、含可识别细节三类测试；拦截后候补递补的端到端测试。

#### B6 “判错了”生效

- **前置：** A4、B1
- **目标：** 判错记录在下周一的运行里覆盖对应的供给判断。
- **验收：** 有测试证明本周不重算、下周一生效。

#### GB 阶段 B 门槛

- 供给判断的纠正率能算出来。
- 护栏拦截记录能查到。

### 阶段 C：结果回流

#### C1 发布回流与命中率

- **前置：** A3、B2
- **目标：** 从决策表经创作备选和发布关联追到阅读量，算出命中（阅读 ≥ 5,000）和命中率（命中 ÷ 已发布），按机会类型和其他来源分别统计；接入首页近 4 周表现和 A3 的熔断判断。
- **要求：** 命中率用一条查询就能复现；撤回、没发布的不进分母；“其他来源”指外部爆款改写和我方复用两类，范围写明。
- **验收：** 命中率查询有标准答案测试；首页数字和查询结果一致。

#### C2 自动调份额与熔断

- **前置：** C1、V0.1 第 5、6 件、V0.2 第 6 项
- **目标：** 每周一按命中率调整下周份额，不低于最低探索比例。观察窗口内命中率明显低于其他来源时，份额降到最低并告警。
- **要求：** 每次调整都写决策表，带规则、策略版本和输入数字；告警走现有通知渠道；恢复也是自动的。
- **验收：** 上调、下调、触底、熔断、恢复五种情况各有测试。

#### GC 阶段 C 门槛

- 至少一批入选的选题完成发布，并回填了阅读量。
- 份额至少自动调整过一次。

### 阶段 D：下线旧机器

#### D1 停旧作业，切换默认

- **前置：** GC
- **目标：** 停掉 v1 的指标和卡片作业；开关默认指向 v2；v1 页面保留只读一段时间，时长由负责人定。
- **验收：** v1 作业不再运行；v2 是默认页面；回滚步骤写明并演练过一次。

#### D2 删表迁移

- **前置：** D1；按 AGENTS.md 取得删表的明确授权
- **目标：** 用前向迁移删除周期指标、作者密度、卡片变更队列与周期索引、来源事件与守卫、影子指标；自建的问题登记按 A1 的替代方案删除。
- **要求：** 评论者哈希、提及投影、平台时间投影、墓碑机制保留；删除前把表结构清单和行数导出到 PROGRESS。
  - 提及投影（`linggan_opportunity_comment_mention`）现在用外键引用 v1 的问题登记、分类版本和指标定义表。删登记前，先用前向迁移把提及投影改挂到评论研究的问题 ID，并替换 A2 的映射视图；改挂没完成就不删这三张表。
- **验收：** test-local-runtime-schema.sh 的“retired tables absent”覆盖被删的表；保留的四项能力回归通过。

#### D3 清理前端与文档

- **前置：** D1
- **目标：** 删除 v1 页面、v1 接口，以及 OpportunityHome.module.css 和 Opportunity.module.css 里只给 v1 用的样式（含 .reading button）；旧 playbook 移到归档；更新 HANDOFF。
- **验收：** npm run verify 和 ci-preflight 通过；用 rg 检查没有残留引用。

#### GD 阶段 D 门槛

- v2 稳定运行，时长由负责人定。
- 旧表已删，旧文档已归档。
