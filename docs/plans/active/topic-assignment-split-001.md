# TOPIC-ASSIGNMENT-SPLIT-001：作品研究要点与主题归属拆分实施方案

> 状态: 活跃计划
> 最后核对: 2026-12-08
> 适用范围: 主题图谱作者内容的作品研究要点、作者与评论的主题归属调用、定义变化后的重判，以及相关派发、读取与界面命名。不改变 L1 Core 合同、评论理解合同和主题目录发布规则。
> 事实来源: main `24dc820` 代码与 migration；[评论研究与主题归属架构诊断报告](../../audits/comment-topic-architecture-audit-2026-12-07.md)的生产聚合；[主题图谱实施手册](topic-map-implementation-handbook.md) §3、§4、§11；Mog 2026-12-07 确认推进本方案并实施 P2；2026-12-08 确认 D2–D6（命名为"作品研究要点""主题归属"，授权 P1 隔离对照），以及 D7、D8 按建议、D9 先实测。
> 冲突时以谁为准: Mog 最新明确决定；实现事实以代码、migration 与隔离 PostgreSQL 测试为准。第 9 节的决定不由实现者改变；新出现的产品选择回到 Mog。

## 决策摘要

**主题图谱没有重复做基础理解，但作者内容的一次调用承担了两件互不依赖的事：按领域生成作品研究要点，以及对照主题目录判定归属。** 两者绑定，导致作者归属不能合批、两边方法升级相互连带全量重跑，界面上也像"图谱又研究了一遍笔记"。评论挂靠和定义重判不带研究要点，却也逐个调用，而且同一领域的主题条目被派发规则强制串行。

本方案分四步：P0 只读核对；P1 纯归属合批并解除不必要的串行派发；P2 把作品研究要点拆成独立任务，作者归属并入合批；P3 界面命名。**Mog 已于 2026-12-07 确认推进并实施 P2**（原 D1）。P1 是 P2 作者归属合批的前置，一并实施。

2026-12-08 补做了[全链路提效诊断](../../audits/work-pipeline-efficiency-audit-2026-12-08.md)。主题图谱以外还有三处等待：执行器不分交互与自动任务、评论研究每日只跑一次、评论研究单元同领域串行。Mog 已于 2026-12-08 确认 D7、D8 按建议实施（第 7 节，PR E），D9 先实测再定（第 8 节）。PR E 与 P1–P3 互不阻塞。

工作包信息：

| 项 | 内容 |
|---|---|
| 用户结果 | 每份材料只理解一次；研究要点与归属各自生成、各自升级；同目录的归属合批执行；界面能区分两类调用；人工发起的模型任务不被自动大批次挡住；新作品评论不必等到第二天才进入研究 |
| 不可接受 | 历史研究要点或归属丢失、被改写或被静默重跑；评论创建主题或改变作者归属（D01=B）；新调用合同下出现 `semanticVerification.passed=true` 一类伪造回执 |
| 风险车道 | 保护车道：migration、执行器合同与领取规则、新 AI 任务、读取合同、评论研究自动化合同 |
| 授权边界 | 代码与隔离验证已授权推进。P1 隔离对照的真实模型调用已授权（D4，见 4.6）。合并、迁移、部署、P2 对照、D9 对照及其他真实模型调用分别需要 Mog 授权；PR E 部署后把领域切到增量模式属于生产设置变更，由 Mog 操作或授权 |
| 审阅 | 每个 PR 候选完成后一次独立审阅；审阅记录关联实际 head |

## 术语

**作品研究要点**：主题图谱针对一篇作品、站在某个领域研究目标上整理的五项材料——场景、五阶段旅程、内容角度、产品机会、限制。它回答"这篇对本领域的研究和选题有什么用"，区别于 L1 的"这篇写了什么"和主题归属的"这篇放进哪个主题"。

现有代码沿用 `projection` 命名：作者窗口 `output_json` 中的 `scenes/journey/angles/productOpportunities/limitations`，以及 `full_author_research`、`reassessment_projection`。另一个同名的 `saved_projection` 只是把 L1 已保存的知识单元转换成归属判定的输入格式，不调用模型，不属于作品研究要点。本方案新增的标识统一使用 `research_points`。

## 1. 发现的问题

以下均为 main `24dc820` 的代码事实，除非注明"待 P0 核实"。

| 编号 | 问题 | 依据 | 影响 |
|---|---|---|---|
| F1 | 作者首轮调用同时生成作品研究要点和目录归属，研究要点不依赖目录 | 见 1.1 | 作者归属无法合批；界面误解为二次研究 |
| F2 | 作品研究要点按领域生成 | 作者载荷含领域名称、说明、研究目标（`crates/evidence/src/creator_discovery.rs` 读取 `observation_domain`） | 不能并入跨领域共享的 L1 Core（见 2.2） |
| F3 | 研究要点与归属共用方法版本 | 作者首轮以 (领域, Core, `topic-map.research.v6`) 判断是否已研究（`topic_research_automation/candidates.sql`） | 升级归属方法会全量重做研究要点；反之亦然 |
| F4 | 评论挂靠、定义重判逐个调用，每次附完整目录 | `comments.rs`、`definition_repair.rs` 各建一个 run/window/batch；`build_packet` 每次写入完整目录 | PR #715 样本：18 次调用，图谱占该批 90.1% token |
| F5 | 同一领域的主题条目强制串行派发 | `executor/topic_resolution_order.sql`：同领域已有一个 `topic_research` 条目在运行时，其他条目不能被领取 | 18 条评论只能一个接一个执行；PR #715 记录的约 30 分钟跨度与此一致（待 P0 用调用时间戳核实） |
| F6 | 评论挂靠沿用作者口径的归属规则 | `assignment_criteria.txt` 写"逐项判断已保存的 L1 要点"，三种模式共用 | 规则对象与输入不符 |
| F7 | 一个窗口只能对应一个条目、一次调用、一行结果 | `0176_topic_research_execution.sql`：`stage.item_ref` 为主键；`dispatch`、`result` 的 `invocation_ref` 唯一 | 合批必须改存储结构 |
| F8 | 图谱"未匹配"线索不回到语料复核 | 诊断报告 §2 样本 2-6 | 不在本方案内，单独立包 |

### 1.1 F1 的证据：研究要点不依赖目录

- 研究要点字段（`scenes`、`journey`、`angles`、`productOpportunities`、`limitations`）没有主题引用；`responseMatches` 被强制为空（`topic_map_research_analysis/schema.rs`）。
- 研究要点校验传入空的主题列表：`validate_output(&projected, fragments, &[])`（`topic_research_packet/assignment.rs` 的 `full_author_research`）。
- 研究要点校验失败时归属照常保存，只记"附属研究未通过校验"（`assignment.rs` 的 `resolve`）。
- 定义重判复用已保存研究要点（`reassessment_projection`；手册 §11 第 5 步）。
- 读取端注明主题归属与旅程阶段相互独立（`topic_map/read.rs`）。
- 旧四阶段的研究要点由不含目录的第 0 阶段生成（`e1aea26` 版 `topic_research_packet.rs`）。2026-11-11 合并为单次调用是为了减少阶段（手册 §11）。

待 P0 核实：同一提示词中的目录是否隐性影响了内容角度的措辞。

### 1.2 F5 的串行规则已无必要

该规则注释为 "Only one in-flight assignment may change a domain's topic catalog"。现行接纳逻辑已经保证目录一致：

- `topic_map_core/acceptance.rs` 拒绝任何新建主题（`status == "new"` 或 `proposed_topic`）。
- 归属合同下，接纳时在领域锁与命令锁内比较冻结目录与当前目录，不一致返回 `Conflict`，执行器记为 `topic_catalog_changed`。
- 目录发布按同样顺序取这两把锁（`topic_catalog.rs`）。

因此派发阶段的串行只拖慢执行，不再保护数据。P1 移除该规则，由接纳锁继续保证一致性。

## 2. 目标分工

| 层 | 负责 | 身份 | 模型调用 |
|---|---|---|---|
| 单篇理解 | L1 Core（作品）、评论理解（评论），L2 Deep 按需 | 现状不变 | 现状不变 |
| 作品研究要点（P2 新增） | 作品在某领域研究目标下的场景、旅程、内容角度、产品机会、限制 | (领域, Core 请求, 研究要点方法版本) | 每个身份一次，与目录无关 |
| 主题归属 | 已保存单元或信号对照当前目录的判定与理由 | 来源窗口 + 目录快照 + 归属方法 | 同领域、同目录快照、同来源类型合批 |
| 聚合视图 | 主题下的作品、旅程分布、内容格局、选题素材 | 读取时计算 | 不调用模型 |

### 2.1 版本规则

- 目录变化：只重判受影响的归属，不重做研究要点。
- 归属方法升级：只重跑归属，可合批，研究要点保留。
- 研究要点方法升级：只重跑研究要点，归属保留。
- 新 Core：研究要点与归属各自入队，互不等待。归属读取 Core 单元，不依赖研究要点。
- 只有评论变化：只影响评论挂靠（D01=B）。
- 本方案上线不触发任何历史作品、评论的重跑（见 4.5）。

### 2.2 为什么不并入 L1

1. 研究要点按领域研究目标生成（F2），L1 Core 跨领域共享（[Content Card 合同](../../data-contracts/content-card.md) §2）。
2. L1 的读取与自动入队都按 `content-understanding.l1.v1` 过滤（`content_understanding/automation.rs` 等），给 Core 加字段需要升级方法版本，等于全部作品重做 L1。
3. Core 九字段由统一理解工作包负责，本包不修改。

### 2.3 作品研究要点用在哪里

| 页面位置 | 用到的字段 | 作用 |
|---|---|---|
| 主题页"旅程"视图（`topicOverview.tsx` 的 `journey`，后端 `topic_map/read.rs::journey`） | 旅程主阶段、涉及阶段、受阻与反复/环境转换 | 五阶段矩阵：全域或某个主题下，各阶段有多少作品、占比多少；按阶段下钻作品 |
| 旅程视图的场景分组（`sceneGroups`） | 场景 | 把作品按"晚饭后写作业"这类具体情境归组，带原文引用 |
| 作品阅读面板"模型解释 / 已保存版本"（`topicDialogs.tsx`） | 旅程理由、阶段、限制 | 说明这篇为何归在该阶段、这篇不能证明什么 |
| 方向判断对话框"角度与标题"标签（`anglesView`） | 内容角度 | 列出可做的选题角度、标题和"这篇要回答什么"，可保存为备选 |
| "查看有限产品机会"（`product_research` 备选） | 产品机会 | 需求、假设、验证问题与替代解释，可保存为产品研究备选 |
| 备选交接内容工作台（`content_workbench/topic_handoff.rs`） | 已保存的角度或产品机会 | 一个备选变成创作模块里的一个选题想法盒 |
| 作品搜索（`topicOverview.tsx`） | 场景标签 | 搜索词可以命中场景 |

主题归属决定"哪些作品属于这个主题"，作品研究要点提供"这些作品在讲什么阶段、什么场景、能做什么选题"。主题页的旅程、场景和选题功能都依赖它；缺少时页面显示"阶段解释未取得"或空列表，不影响主题归属本身。

## 3. P0 只读核对

不调用模型，不写生产。在受控环境产出一份数据截面，结论写回本计划第 12 节：

1. 按 `executionMode`、`inputContract`、`definitionReassessment` 统计各领域窗口数、调用数和 token（命中、未命中、输出、推理）。
2. 用 PR #715 样本的调用开始与结束时间，核实 F5 串行造成的等待占比。
3. 核实目录发布退役主题后，受影响作者作品走的是重判还是重做首轮（`definition_candidates.sql` 对已归档结果的过滤与 `candidates.sql` 的已研究判断）。
4. 抽 10 篇作者回包，对比研究要点的内容角度与目录措辞，判断隐性影响。
5. 统计作者单元数、评论信号数的分布和每来源平均 token，确定 K 与单元 token 上限的初值。
6. 按[全链路提效诊断](../../audits/work-pipeline-efficiency-audit-2026-12-08.md)第 6 节，取最近 7 天各领域入库→L1→评论研究→主题归属各段耗时的中位数与 P90、执行器按任务和批次类型的等待数、评论单元单次耗时与候选被合并比例，作为 D7–D9 的依据。

## 4. P1 纯归属合批与解除串行

### 4.1 迁移（暂定 `0258_topic_assignment_unit.sql`，编号以合并时为准）

| 变更 | 内容 |
|---|---|
| 新表 `linggan_topic_assignment_unit` | `unit_ref` PK；`item_ref` UNIQUE 引用 `linggan_ai_batch_item`；`domain_ref`；`source_kind`（`author` / `comment` / `reassignment`）；`catalog_versions jsonb`（有序 topic/definition 对）；`method_version`；`created_at` |
| 新表 `linggan_topic_assignment_unit_window` | `unit_ref`、`window_ref`（UNIQUE）、`position`（1 起，PK 为 `(unit_ref, position)`） |
| 新表 `linggan_topic_assignment_window_failure` | `window_ref` PK、`item_ref`、`invocation_ref`、`failure_code`（引用 `linggan_ai_failure_code`）；单来源失败时写入 |
| 改 `linggan_topic_research_stage` | 主键改为 `(window_ref, stage_number)`；`item_ref` 改为非唯一外键。同一条目可挂多个窗口 |
| 改 `linggan_topic_research_dispatch`、`stage_result` | `item_ref` 外键改指 `linggan_ai_batch_item`（原指 stage 主键） |
| 改 `linggan_topic_research_result` | 去掉 `invocation_ref` 唯一约束，一次调用可写多行，`window_ref` 仍唯一 |
| 新视图 `linggan_topic_research_window_outcome` | 按窗口给出 `state`、`failure_code`、`wait_reason`、`finished_at`：以 `linggan_ai_research_item_outcome` 为底，窗口失败表覆盖为 `failed`。条目已成功但窗口既无结果也无失败记录时为 `failed / topic_assignment_source_missing` |
| 失败码 | `topic_assignment_unit_invalid`（整体不可解析或合同不符）、`topic_assignment_source_missing`（某来源决定缺失）、`topic_assignment_source_invalid`（某来源决定不合法或引用越界） |
| 不可变 | 新表沿用 `linggan_plugin_runtime_forbid_mutation()` 触发器 |
| 提示词切换 | 仿照 `0251_topic_assignment_catalog.sql`：为 `topic_research` 新增一个提示词版本与种子配置并设为当前，系统文本改为按来源逐个判定，指令文本改为 `按 packet.contract=topic-map.assignment-unit.v1 与 outputSchema 输出，逐个覆盖 input.sources 及其 units`；更新 `linggan_ai_selectable_prompt_version`，旧的 assignment.v2 提示词不再可选。已排队的旧条目按现有 `task_retired` 规则处理 |

所有改动只放宽约束或新增结构，历史行不改写。迁移前检查存在未结算的主题派发时拒绝执行，写法同 `0250`。

### 4.2 派发与队列

- **移除串行**：删除 `executor/topic_resolution_order.sql` 的同领域互斥条件。同步更新 `tests/support/topic_resolution_order.rs` 与 `tests/topic_research_executor_postgres.rs` 中的串行断言，并新增"两条同领域归属并行、目录发布插入时一条返回 `topic_catalog_changed`"的测试。
- **新输入类型**：`batch_store::InputRef::TopicAssignmentUnit { unit_ref, collection_run_ref }`。`admission.rs` 的 `check_queue_input_scope` 对 `TopicResearch` 任务放行该类型；`executor/selected_collection_item.sql` 增加对单元窗口的范围判断。
- **执行器**：`executor/service.rs` 中 `TaskKey::TopicResearch` 按输入类型分派；单元路径新建 `executor/service/topic_assignment_unit.rs`，结构仿照现有 `topic_research.rs` 的 prepare / settle。
- **队列上限**：同领域自动待处理上限从按窗口计数改为按条目计数，常量仍为 8。涉及 `comments.rs`、`definition_repair.rs` 的 `pending` 查询，以及 `comment_candidates.sql`、`candidates.sql` 的 `pending_windows` CTE。

### 4.3 编组（生产端）

- **评论**：`comments.rs::tick` 一次取出最多 K×8 个候选（调整 `comment_candidates.sql` 的 LIMIT），按 (领域, 目录快照) 分组，同一作品的评论优先排在一起，每组不超过 K 个来源和单元 token 上限。每组一个事务：
  1. 按来源排序依次取 `topic-comment:{domain}:{source}` 咨询锁，逐个复用现有 `previous` 判断，剔除不需要重做的来源；
  2. 建一个 run（`work_refs` 为去重作品，≤10）、每来源一个 window（`input_refs` 保持现有字段，新增 `assignmentUnitRef`）、一个 batch、一个 item、一个 unit，每个 window 一行 stage 指向同一 item；
  3. `command_ref` = 哈希（合同、领域、排序后的 `semanticRequestRef` 列表、目录版本、方法版本），重放返回原回执。
- **定义重判**：`definition_repair.rs` 同样按 (领域, 目录快照) 编组，`source_kind = reassignment`，`reusedExtractionWindow` 与 `definitionReassessment` 字段保持在各自窗口。
- **手动重试**：`comments.rs::retry` 生成只含一个来源的单元（`BatchKind::Interactive`），保留原有资格检查（`comment_retry_eligible.sql`）。
- **K 与上限**：初值 K=6；单元输入、输出 token 上限按 P0 结果写入常量，超出时缩小该组。

### 4.4 载荷、校验与写回

- **新合同** `topic-map.assignment-unit.v1`（新文件 `topic_research_packet/assignment_unit.rs`）。载荷：`domain`、`definitions`（只出现一次）、`definitionDefaults`、`assignmentCriteria`（按来源类型选择）、`sources[]`。每个来源为 `{sourceKey: "s1", units: [...]}`，单元结构沿用 `build_packet` 现有字段，`workRef` 改为本地别名。
- **输出结构**：`{contract, sources: [{sourceKey, decisions: [...]}]}`。每个来源的决定数必须等于其单元数，决定字段沿用 `topic-map.assignment.v2`。
- **校验**：整体解析失败或合同不符时整个条目失败（`topic_assignment_unit_invalid`）。逐来源复用现有 `resolve`，某来源缺失或不合法时只记该窗口失败，其他来源继续。
- **写回**：每个来源一个保存点，调用现有 `publish_in`，成功写 `linggan_topic_research_result`，失败写窗口失败表。目录 `Conflict` 对整个单元生效（同一目录快照），条目记 `topic_catalog_changed`，由定义重判重新入队。
- **评论规则**：新增 `assignment_criteria_comment.txt`，判断对象写为"已保存的评论信号及其原文片段"。状态定义与 D01=B 约束不变，作者规则文件不改。

### 4.5 读取与兼容

- 以下位置经 stage 读取条目状态（`linggan_ai_research_item_outcome` 或 `linggan_ai_batch_item_control`），改为按窗口读取 `linggan_topic_research_window_outcome`：`topic_comment_source/read.sql`、`comment_retry_eligible.sql`、`retry_candidates.sql`、`definition_candidates.sql`、`comments.rs`（`previous`、冲突检查）、`definition_repair.rs`（冲突检查）、`ai_foundation/topic_research.rs`（运行列表、进度汇总、待处理计数）、`topic_research/eligibility.rs`。
- `assignment_reentry.sql` 按条目判断目录竞争与配置退役，对整个单元生效，保持条目级不变。
- `topic_map/read_model.rs` 的表清单加入新表，保证读取缓存失效覆盖到新表。
- 旧窗口没有单元记录，按原路径读取。方法版本 `topic-map.research.v6` 不变，评论与作者都不因 P1 重跑。

### 4.6 验收

隔离 PostgreSQL：

1. 同领域 13 条评论被编为 6+6+1 三个单元，每个单元一次派发，每个窗口各一行结果。
2. 单元内一个来源缺决定：该窗口记 `topic_assignment_source_missing`，其余正常保存；该窗口可单独重试，重试生成单来源单元。
3. 整体输出不可解析：所有窗口失败，条目只计一次失败；派发结果未知时不重发。
4. 目录在派发后发布：单元返回 `topic_catalog_changed`，定义重判重新入队。
5. 两个同领域单元可以并行运行（F5 移除后）。
6. 旧单窗口记录的进度、重试和评论来源读取不变。
7. 自动待处理按条目计数，达到 8 时停止入队。

真实对照（D4 已授权，2026-12-08）：PR #715 的 18 条评论在验证环境按 K=6 执行，预计约 3 次调用，结果只留在验证环境、不写生产，固定已接纳信号、48 项目录版本和模型配置，逐条对比归属状态、主题、证据引用以及调用数、token 和完成时间。变化条目逐条人工复核，重点核对样本 1-2 和 2-6。

### 4.7 提示词与 Skill 变更清单

| 对象 | 是否改动 | 内容 |
|---|---|---|
| L1 内容理解（`content_understanding`）的 Skill、提示词、Core 合同 | 不改 | 2.2 |
| 评论理解（`comment_understanding`）的提示词与合同 | 不改 | 只消费其已保存信号 |
| 主题归属（`topic_research`）数据库提示词 | P1 改 | 4.1"提示词切换"：系统、指令文本适配按来源合批的新合同；判定标准不在这里 |
| 主题归属判定标准（代码内 `assignment_criteria.txt`） | P1 拆分 | 作者版文字不变；新增评论版 `assignment_criteria_comment.txt`，只把判断对象改为"已保存的评论信号及其原文片段"，状态定义和 D01=B 约束不变 |
| 作者模式的研究要点指令（代码内 `researchInstructions`） | P2 移走 | 从主题归属载荷中删除，原样移入新任务 `topic_work_research_points` 的种子提示词；不新增要求，不改字段含义 |
| Skill 绑定 | 不改 | `topic_research` 沿用部署中现有的 Skill 绑定（`linggan_skill_binding`，0172），切换提示词时随配置带过去，做法同 0251；新任务的种子配置不绑定 Skill，是否允许绑定与 `topic_research` 一致 |

提示词种子写在 migration 中；运营在 AI 设置里自定义过的旧版本保留为历史，但不能用于新合同。

## 5. P2 作品研究要点与作者归属合批

### 5.1 新任务 `topic_work_research_points`

| 位置 | 改动 |
|---|---|
| `ai_foundation.rs` | `TaskKey::TopicWorkResearchPoints`，键名 `topic_work_research_points` |
| 迁移（暂定 `0259_topic_work_research_points.sql`） | 新增 `linggan_ai_task`（标签"作品研究要点"，`handler_contract = topic-map.work-research-points.v1`）、种子提示词版本（系统文本取自现 `assignment.rs` 的研究要点指令与说话人规则）、种子任务配置（`budget_mode = unconfigured`）、`linggan_ai_task_setting`；在材料类别约束中允许 `note_material`；新增失败码 |
| `prompt.rs`、`provider_store.rs`、`task_config.rs`、`catalog.rs` | 按现有任务模式登记 |
| `executor/queue.rs` | 领取 SQL 的任务键清单加入 `topic_work_research_points` |
| `executor/service.rs` | 分派到新文件 `executor/service/topic_work_research_points.rs` |
| `admission.rs` | 新输入类型 `InputRef::TopicWorkResearchPoints { request_ref, collection_run_ref }` 的范围检查 |
| `apps/web/src/pages/settings/AiSettingsExperience.tsx` | 新任务条目"作品研究要点"；`topic_research` 的说明改为"主题归属" |

### 5.2 存储

| 表 | 内容 |
|---|---|
| `linggan_topic_work_research_points_request` | `request_ref` PK、`command_ref`、`domain_ref`、`work_ref`、`core_request_ref`、`core_revision_ref`（可空）、`method_version`、`input_hash`、`input_manifest`、`batch_ref`、`item_ref`（UNIQUE）、`created_at`；同一 (领域, Core, Core 修订, 方法) 同时只允许一个未决或成功请求，规则仿照 L1 请求 |
| `linggan_topic_work_research_points_result` | `request_ref` PK、`invocation_ref`、`research_points jsonb`、`failure_code`，二者恰有一个非空 |

两张表都不可变。Core 读取沿用研究底稿的"查询时点最新修订"。按 D6，Core 发布人工修订后，生产端以新修订入队重做该作品的研究要点；旧研究要点保留为历史，读取优先当前修订的结果，新结果未完成前继续显示旧结果并标明来自修订前版本。

### 5.3 调用合同 `topic-map.work-research-points.v1`

- **输入**：领域定义、Core 摘要与内容类型、已保存知识单元及其证据（与现 `author_packet` 相同的单元编码）。不带目录、归属规则和决定字段。
- **输出**：现有紧凑研究要点结构 `s/j/rm/a/p/l`，`rm` 上限 0。
- **校验**：把 `full_author_research` 及相关解码移到共享模块（如 `topic_map_research_analysis/research_points.rs`），两条路径共用。失败时记失败码，不写部分研究要点。
- **调用粒度**：每个请求一篇作品。多篇合批研究要点等首版实测后再议。

### 5.4 生产端

- 新文件 `topic_research_automation/research_points.rs` 与 `research_points_candidates.sql`：对开启主题自动化的领域，按 `domain_research` 用途的最新 Core 入队。与归属分开计数，独立队列上限，初值 8。
- 领域自动化开关沿用 `linggan_topic_research_automation.enabled`；AI 总开关与任务开关按 `task:topic_work_research_points` 判断。
- 选中采集范围（`collection_run_ref`）与作者归属一致处理。
- Core 发布人工修订（`content_understanding/core_revision.rs`）后，候选查询发现 (领域, Core, 当前修订) 没有成功请求，按 D6 入队重做。

### 5.5 作者归属改为纯判定

- 作者首轮不再生成研究要点：作者来源进入 4.3 的编组，`source_kind = author`。
- **方法版本**：作者归属升级为 `topic-map.research.v7`。`candidates.sql` 的已研究判断同时接受 v6 与 v7，**已有 v6 结果的 (领域, Core) 不重新入队**。只有新 Core 走 v7。
- `assignment.rs` 中作者模式的研究要点分支（`researchInstructions`、`full_author` 输出结构、`resolve` 中的 `research` 处理）只保留给 v6 回包解码与离线重放（`replay_author`），新派发不再使用。

### 5.6 读取兼容

- **研究要点来源优先级**（`topic_map/core_read/projection.rs`）：同一 (领域, 作品) 先取当前 Core 的新研究要点；没有时回退到该作品 v6 作者窗口 `output_json` 中的研究要点；仍没有时显示"待生成研究要点"（沿用 `partial::pending_journey` 的未知语义）。旅程汇总（`work_summary.rs`、`read.rs::journey`）不改算法，只换来源。
- **备选与产品机会的引用**（`topic_map/store.rs`）：现有 `researchResultRef` + 下标继续可写可校验。新增 `researchPointsRef` + 下标，二者恰有一个。`research_manifest` 记录研究要点身份；`direction_history.rs` 同时识别两种引用。
- **前端**：`topicDtos.ts`、`types.ts` 增加 `researchPointsRef`；`topicModel.tsx`、`engine.tsx` 提交时原样回传条目带的引用，不在前端推断。
- **进度**：`topic_research.rs` 的研究进度拆为"作品研究要点"和"主题归属"两组计数，旧窗口归入归属；缺字段时显示未知。

### 5.7 验收

隔离 PostgreSQL 与真实应用链：

1. 新 Core 同时产生一个研究要点请求和一个作者归属来源；两者互不等待，任一失败不阻塞另一个。
2. 升级归属方法（v7→v8 模拟）只重跑归属；升级研究要点方法只重跑研究要点。
3. v6 历史作品不入队；页面的旅程、场景、内容角度与改造前一致（快照对比）。
4. 用旧引用和新引用分别保存备选角度、产品机会，都能校验来源并读回；来源撤回时两种引用都拒绝。
5. 同一 Core 在两个领域各生成一次研究要点，内容按各自领域保存。
6. Core 发布人工修订后重做研究要点；新结果完成前页面继续显示旧结果并标明来自修订前版本，完成后改读新结果，旧结果仍可回读。
7. 作者归属与现状逐条对照：用同一批作者作品，在验证环境比较 v6 与 v7 的归属结果（真实调用需另行授权，规模在 P0 后提出），变化条目人工复核。

## 6. P3 命名与界面

- 主题页"主题研究"入口改为"主题归属"，新增"作品研究要点"进度（`TopicResearchFlow.tsx`、`engine.tsx`、`topicDialogs.tsx`）。
- 执行记录标明每次调用属于研究要点还是归属，单元调用列出所含来源数。
- 按 [UI Agent 渐进执行标准](../../governance/ui-design-execution.md) 执行；只改文字和进度分组时属快车道。

## 7. PR E：交互任务优先与评论研究增量入队（D7、D8）

两项都来自[全链路提效诊断](../../audits/work-pipeline-efficiency-audit-2026-12-08.md)的 E4、E5，不依赖 P1–P3，可以并行开发。PR E 属于保护车道（执行器领取规则、迁移、自动化合同）。

### 7.1 交互任务优先领取（E4）

现状：`executor/queue.rs` 的 `CLAIM_ORDER` 只按 `b.created_at,b.batch_ref,item.position` 排序。早上自动生成的评论批次、L1 批次排在前面，之后人工发起的运营方向、创作标题、作品对照要等前面本轮可领取的条目领完。

`kind='interactive'` 不能直接当优先级：评论清单人工提交（`comment_understanding/start.rs`）、标题打标（`ops_content_lens/label/run.rs`）也是交互批次，可能有几百条。因此按"人工单次操作"定义优先：

1. **优先条件**：`b.kind='interactive' AND b.item_count<=8`，并且该批次运行中的条目少于 2 个。三个阈值写成 `queue.rs` 常量，不进配置。
2. **排序**：`CLAIM_ORDER` 改为先按优先条件降序，再按原有 `b.created_at,b.batch_ref,item.position`。只改排序，不改 `CLAIM_BASE` 的任何领取条件：任务开关、预算、轮次、`comment_understanding_order.sql` 与 `topic_resolution_order.sql` 的领域规则照旧生效，优先条目也不能越过它们。
3. **不预留槽位**：本期不为交互任务保留并发位，避免没有人工操作时自动任务少用一个槽。P0 第 6 项和上线后的等待数据若显示仍需等满一次长调用，再单独提出预留方案。
4. **可观察**：执行记录的领取日志增加 `priority` 布尔字段，用于上线后统计交互任务的等待时间。

验收（隔离 PostgreSQL）：

- 较早的自动批次有待领取条目时，较晚创建的 1 条交互批次先被领取；
- 超过 8 条的交互批次按原先进先出；
- 优先批次已有 2 条运行中时，其余条目回到先进先出；
- 同领域已有运行中的评论单元或主题条目时，优先条目仍按领域规则等待；
- `selected_collection_item.sql` 那条领取路径同样适用新排序。

### 7.2 评论研究增量入队（E5）

现状：`linggan_comment_research_automation` 每个领域每天在 `minute_of_day` 生成一份清单，每份最多 `selection_limit` 条评论（默认 300），清单按评论首次入库时间选取。开启自动提交时，提交端每次扫描最多提交 16 条，L1 未完成的目标记为 `waiting_l1`，5 分钟后复查。

改动：

1. **迁移**（暂定 `0260_comment_research_incremental.sql`，编号以合并时为准；同步 `apps/api/src/local_web/full_schema_fixture.rs`）：
   - 新增 `cadence text NOT NULL DEFAULT 'daily' CHECK (cadence IN ('daily','incremental'))`；
   - 新增 `interval_minutes integer NOT NULL DEFAULT 30 CHECK (interval_minutes BETWEEN 10 AND 720)`；
   - 新增 `CHECK (cadence='daily' OR auto_submit)`：增量模式必须自动提交，否则清单只会堆在待人工提交状态；
   - 已有领域保持 `daily`，迁移不改任何现有设置。
2. **生成**（`comment_understanding/automation.rs` 的 `generate`）：
   - 增量模式下，`next_run_at` 设为本次生成时间加 `interval_minutes`；
   - `selection_limit` 在增量模式下表示**每个本地自然日的累计上限**：本次可选数量为上限减去当天已生成的目标数，为 0 时跳过本次，只推进 `next_run_at`；
   - 选择截止时间取本次生成时间减 10 分钟，让同一次采集的评论落在同一份清单里，按作品组成的研究单元不被拆小；
   - 没有新评论时不写空清单，只推进 `next_run_at`。
3. **提交**：沿用 `automation/submission.rs`，不改。L1 完成后最多 5 分钟被复查提交；预算与准入拒绝继续记为 `admission_blocked` 并复查。
4. **接口与页面**：`Change` 增加 `cadence`、`intervalMinutes`；`CommentAutomation.tsx` 增加"每天一次 / 持续增量"选择，增量时显示间隔和"每天最多评论数"，并说明必须开启自动提交。按 [UI Agent 渐进执行标准](../../governance/ui-design-execution.md) 执行。
5. **上线后切换**：部署后由 Mog 在页面上把需要的领域切到增量模式，或授权实施者代为切换；切换前后各取一天的 P0 第 6 项分段耗时对比。

验收（隔离 PostgreSQL）：

- `daily` 模式行为和现有测试结果不变；
- 增量模式按间隔生成，没有新评论时不写空清单；
- 当日累计上限跨时区边界正确，用满后当天不再选取；
- 结算窗口内入库的评论留到下一次；
- 未开自动提交时无法保存增量模式；
- 待 L1 的目标在 L1 发布后的下一次复查被提交。

风险：间隔太短时每份清单评论少，单元更小、调用更多，每轮结束触发的候选整理次数也会增加。默认 30 分钟加结算窗口用来控制这一点；上线后对比单元平均评论数和每日候选整理调用数，必要时调大间隔。

## 8. D9 实测：评论研究单元同领域并发

D9 已确认先实测，再决定是否实施。现状是 `executor/comment_understanding_order.sql` 让同领域的评论研究单元和候选整理一次只跑一个。这么做是因为后一个单元能看到前一个单元新建的用户问题，写入时还有 `comment-understanding-domain:{domain}` 领域锁（`comment_understanding/publish.rs`）。

1. **只读实测**（P0 第 6 项，不调用模型）：统计评论单元单次耗时分布，并统计同领域排队造成的等待占全程比例；统计每轮新建问题候选在后续候选整理中被判为重复并归并的比例，作为基线。
2. **判断**：等待占比低，或重复比例已经偏高时，维持串行，本项结束。否则提出隔离对照：同一批评论分别以串行和同领域并发 2 运行，比较新建候选数、重复候选数、候选整理调用数和总时长。对照的真实调用规模在第 1 步之后另报 Mog 授权。
3. **实施（PR F）**：只有对照显示重复增加可控时才做。改动限于 `comment_understanding_order.sql` 的并发上限，以及发布时对同名新问题的合并处理。

## 9. Mog 的决定

| 编号 | 问题 | 选项 | 建议 | 收益 |
|---|---|---|---|---|
| D1 | 是否做 P2 | 做 / 只做 P1 | **已确认（2026-12-07）：做** | 研究要点与归属各自升级，作者归属可合批 |
| D2 | 作品研究要点是否继续按领域生成 | 按领域 / 跨领域通用一份 | **已确认（2026-12-08）：按领域** | 内容角度和产品机会保持贴合各领域的研究目标；跨领域通用可省调用，但会降低选题价值（例如同一篇笔记在两个领域得到同一组角度） |
| D3 | 一个归属单元能否混合不同作品的来源 | 允许跨作品 / 只限同一作品 | **已确认（2026-12-08）：允许**，同领域、同目录快照、同来源类型分组，同作品优先 | 自动入队时同一作品的新评论常常不足一组，跨作品才能稳定凑满；PR #715 样本是 3 篇作品共 18 条 |
| D4 | 授权隔离对照的真实模型调用 | P1：18 条评论约 3 次；P2：作者对照规模在 P0 后提出 | **已确认（2026-12-08）：授权 P1 对照**；P2 规模待 P0 后再批 | 上线前用真实数据确认合批不降低归属质量，并得到实际省下的 token 和时间 |
| D5 | 界面名称 | — | **已确认（2026-12-08）："作品研究要点""主题归属"** | 用户能分清"这篇有什么用"和"这篇放进哪个主题"两类结果和用量 |
| D6 | Core 发布人工修订后，是否重做该作品的研究要点 | 重做 / 沿用旧版 | **已确认（2026-12-08）：重做** | 研究要点引用的单元和证据与修订后的 Core 一致，页面不出现引用已被修订内容的角度；代价是每次修订多一次调用 |
| D7 | 执行器是否让交互任务优先领取（全链路 E4） | 交互优先排序 / 每实例保留 1 个交互槽位 / 不改 | **已确认（2026-12-08）：交互优先排序**，只对 ≤8 条的交互批次生效，单批最多 2 条同时运行，不预留槽位（7.1） | 运营方向、创作标题等人工操作不再被早上的自动大批次挡住 |
| D8 | 评论研究是否改为 L1 完成后增量入队（全链路 E5） | 增量入队 / 增加每日时段 / 维持每日一次 | **已确认（2026-12-08）：增量入队**，按领域开启，保留每日累计上限和预算准入（7.2） | 新作品评论进入研究的等待从 0–24 小时降到分钟到小时级 |
| D9 | 评论研究单元是否允许同领域有限并发（全链路 E6） | 先做 P0 实测再定 / 直接并发 2 / 维持串行 | **已确认（2026-12-08）：先实测**；只读统计后再报对照规模（第 8 节） | 评论研究总时长最多减半；代价是更多重复候选交给候选整理 |

## 10. 交付顺序与 PR 拆分

| PR | 内容 | 依赖 |
|---|---|---|
| A | P0 数据截面写回本计划（只读） | 无 |
| B | P1：迁移 0258、单元派发与写回、移除串行、评论规则、读取改按窗口结果 | A 确定 K 与 token 上限 |
| C | P2：新任务、迁移 0259、研究要点生产与读取、作者归属 v7 并入合批、引用兼容 | B |
| D | P3：命名与进度展示 | C |
| E | 第 7 节：执行器交互优先、评论研究增量入队（全链路 E4、E5），不依赖 B–D，可并行 | 无；上线后切换领域用 A 的分段耗时作对比 |
| F | 第 8 节：评论研究单元同领域有限并发，仅在实测与对照支持时实施（全链路 E6） | A 的实测结果；对照调用另行授权 |

每个 PR 提交前运行 `bash scripts/ci-preflight.sh origin/main` 及受影响模块的隔离 PostgreSQL 测试；B、C 额外跑真实应用链。合并、迁移、部署、真实调用按工作包授权边界分别报告。

## 11. 风险

| 风险 | 应对 |
|---|---|
| 合批后不同来源相互影响判定 | 决定只能引用本来源证据，逐来源校验；对照中逐条复核变化条目 |
| 移除串行后并发接纳争锁 | 接纳已在领域锁内串行写入；并发只发生在模型调用阶段。测试覆盖发布插入场景 |
| 放宽 stage 主键影响依赖"一条目一窗口"的查询 | 4.5 列出的所有位置改为按窗口读取；旧窗口保持一条目一窗口 |
| 研究要点拆分后旧引用失效 | 历史结果只读保留，读取与校验同时支持新旧引用 |
| 拆分后研究要点内容变化 | P0 先查隐性影响；P2 验收对比同篇研究要点 |
| 迁移遇到未结算派发 | 迁移前检查，存在则拒绝执行 |

## 12. P0 结果

待填写。

## 核对依据

- 归属与研究要点：`crates/intelligence/src/ai_foundation/topic_research_packet/assignment.rs`、`assignment_criteria.txt`、`topic_research_packet.rs`（`publish_in`）
- 研究要点结构与校验：`crates/intelligence/src/topic_map_research_analysis/schema.rs`、`topic_map_research_analysis.rs`
- 入队：`topic_research_automation/candidates.sql`、`comments.rs`、`comment_candidates.sql`、`definition_repair.rs`、`definition_candidates.sql`
- 派发与执行：`ai_foundation/executor/queue.rs`、`executor/topic_resolution_order.sql`、`executor/service/topic_research.rs`、`admission.rs`、`batch_store.rs`
- 接纳与目录：`crates/intelligence/src/topic_map_core/acceptance.rs`、`crates/intelligence/src/topic_catalog.rs`
- 读取：`topic_map/read.rs`、`topic_map/core_read/projection.rs`、`topic_map/store.rs`、`topic_map/direction_history.rs`
- 存储：`database/migrations/0176_topic_research_execution.sql`、`0247_ai_returned_response.sql`、`0250_retire_topic_review_stages.sql`
- PR E 与 D9：`executor/queue.rs`（`CLAIM_BASE`、`CLAIM_ORDER`）、`executor/selected_collection_item.sql`、`executor/comment_understanding_order.sql`、`comment_understanding/automation.rs`、`comment_understanding/automation/submission.rs`、`comment_understanding/publish.rs`、`comment_understanding/consolidation_queue.rs`、`database/migrations/0135_ai_gen1_batch.sql`（`item_count`）、`0239_comment_research_automation.sql`、`0241_comment_selection_submission.sql`、`apps/web/src/pages/corpus/comments/CommentAutomation.tsx`
- 先例：[评论理解合同](../../data-contracts/comment-understanding.md) §1 的研究单元结构；`0230_comment_understanding.sql` 的任务登记写法
