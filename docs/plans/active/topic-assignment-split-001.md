# TOPIC-ASSIGNMENT-SPLIT-001：作品研究要点与主题归属拆分实施方案

> 状态: 活跃计划
> 最后核对: 2026-12-08
> 适用范围: 主题图谱作者内容的作品研究要点、作者与评论的主题归属调用、定义变化后的重判，以及相关派发、读取与界面命名。不改变 L1 Core 合同、评论理解合同和主题目录发布规则。
> 事实来源: main `630ad54c` 代码与 migration；[评论研究与主题归属架构诊断报告](../../audits/comment-topic-architecture-audit-2026-12-07.md)的生产聚合；[主题图谱实施手册](topic-map-implementation-handbook.md) §3、§4、§11；Mog 2026-12-07 确认推进本方案并实施 P2；2026-12-08 确认 D2–D6（命名为"作品研究要点""主题归属"，授权 P1 隔离对照），以及 D7、D8 按建议、D9 先实测；P0 后确认 D9 维持串行、D10 新评论优先、D11 按实测调小整理单次预留。
> 冲突时以谁为准: Mog 最新明确决定；实现事实以代码、migration 与隔离 PostgreSQL 测试为准。第 9 节的决定不由实现者改变；新出现的产品选择回到 Mog。

## 决策摘要

**主题图谱没有重复做基础理解，但作者内容的一次调用承担了两件分别校验和保存的事：按领域生成作品研究要点，以及对照主题目录判定归属。** 两者绑定，导致作者归属不能合批、方法版本切换会使旧窗口退出首轮去重判断，界面上也像"图谱又研究了一遍笔记"。评论挂靠和定义重判不带研究要点，却也逐个调用，而且同一领域的主题条目被派发规则强制串行。

本方案分四步：P0 只读核对；P1 纯归属合批并验证后解除主题条目的领域互斥；P2 把作品研究要点拆成独立任务，作者归属并入合批；P3 界面命名。**Mog 已于 2026-12-07 确认推进并实施 P2**（原 D1）。P1 是 P2 作者归属合批的前置，一并实施。

2026-12-08 补做了[全链路提效诊断](../../audits/work-pipeline-efficiency-audit-2026-12-08.md)。主题图谱以外还有三处等待：执行器不分交互与自动任务、评论研究每日只跑一次、评论研究单元同领域串行。Mog 已于 2026-12-08 确认 D7、D8 按建议实施（第 7 节，PR E）。P0 复核发现评论研究被预算重试和每日清单的旧评论优先挡住，随后确认 D9 维持串行、不做 PR F，D10 评论清单新评论优先，D11 按实测调小候选整理的单次预留（第 7.3–7.6 节）。PR E 与 P1–P3 互不阻塞。

工作包信息：

| 项 | 内容 |
|---|---|
| 用户结果 | 每份材料只理解一次；研究要点与归属各自生成、各自升级；同目录的归属合批执行；界面能区分两类调用；人工发起的模型任务不被自动大批次挡住；新作品评论不必等到第二天才进入研究 |
| 不可接受 | 历史研究要点或归属丢失、被改写或被静默重跑；评论创建主题或改变作者归属（D01=B）；新调用合同下出现 `semanticVerification.passed=true` 一类伪造回执 |
| 风险车道 | 保护车道：migration、执行器合同与领取规则、新 AI 任务、读取合同、评论研究自动化合同 |
| 授权边界 | 代码与隔离验证已授权推进。P1 隔离对照的真实模型调用已授权（D4，见 4.6）。合并、迁移、部署、P2 对照及其他真实模型调用分别需要 Mog 授权；PR E 部署、D11 新配置发布及其具体数值、取消旧整理批次、把领域切到增量模式，均属生产变更，分别由 Mog 操作或授权（7.6） |
| 审阅 | 每个 PR 候选完成后一次独立审阅；审阅记录关联实际 head |

## 术语

**作品研究要点**：主题图谱针对一篇作品、站在某个领域研究目标上整理的五项材料——场景、五阶段旅程、内容角度、产品机会、限制。它回答"这篇对本领域的研究和选题有什么用"，区别于 L1 的"这篇写了什么"和主题归属的"这篇放进哪个主题"。

现有代码沿用 `projection` 命名：作者窗口 `output_json` 中的 `scenes/journey/angles/productOpportunities/limitations`，以及 `full_author_research`、`reassessment_projection`。另一个同名的 `saved_projection` 只是把 L1 已保存的知识单元转换成归属判定的输入格式，不调用模型，不属于作品研究要点。本方案新增的标识统一使用 `research_points`。

## 1. 发现的问题

以下均为 main `630ad54c` 的代码事实，除非注明"待 P0 核实"。

| 编号 | 问题 | 依据 | 影响 |
|---|---|---|---|
| F1 | 作者首轮调用同时生成作品研究要点和目录归属，研究要点校验不读取目录 | 见 1.1 | 作者归属目前按单篇派发；界面误解为二次研究 |
| F2 | 作品研究要点按领域生成 | 作者载荷含领域名称、说明、研究目标（`crates/evidence/src/creator_discovery.rs` 读取 `observation_domain`） | 不能并入跨领域共享的 L1 Core（见 2.2） |
| F3 | 研究要点与归属共用方法版本 | 作者首轮按 (领域, Core, 窗口方法版本) 排除已经登记的窗口，不要求有结果（`topic_research_automation/candidates.sql`） | 切换方法版本会使仍符合准入的旧 Core 重新成为候选，重新消耗两项研究 |
| F4 | 评论挂靠、定义重判逐个调用，每次附完整目录 | `comments.rs`、`definition_repair.rs` 各建一个 run/window/batch；`build_packet` 每次写入完整目录 | PR #715 样本：18 次调用，图谱占该批 90.1% token |
| F5 | 同一领域的主题条目强制串行派发 | `executor/topic_resolution_order.sql`：同领域已有一个 `topic_research` 条目在运行时，其他条目不能被领取 | 18 条评论只能一个接一个执行；PR #715 记录的约 30 分钟跨度与此一致（待 P0 用调用时间戳核实） |
| F6 | 评论挂靠沿用作者口径的归属规则 | `assignment_criteria.txt` 写"逐项判断已保存的 L1 要点"，三种模式共用 | 规则对象与输入不符 |
| F7 | 每个阶段条目只能指向一个窗口，一次调用只能落一份窗口结果 | `0176_topic_research_execution.sql`：`stage.item_ref` 为主键，`(window_ref, stage_number)` 唯一，旧窗口可有多个阶段；最终结果的 `window_ref` 与 `invocation_ref` 都唯一 | 合批需放宽条目到窗口的关系和结果调用约束 |
| F8 | 图谱"未匹配"线索不回到语料复核 | 诊断报告 §2 样本 2-6 | 不在本方案内，单独立包 |

### 1.1 F1 的证据：研究要点可与归属分开校验

- 研究要点字段（`scenes`、`journey`、`angles`、`productOpportunities`、`limitations`）没有主题引用；`responseMatches` 被强制为空（`topic_map_research_analysis/schema.rs`）。
- 研究要点校验传入空的主题列表：`validate_output(&projected, fragments, &[])`（`topic_research_packet/assignment.rs` 的 `full_author_research`）。
- 部分研究要点证据校验失败时归属可以继续保存，只记"附属研究未通过校验"（`assignment.rs` 的 `resolve`）。
- 定义重判复用已保存研究要点（`reassessment_projection`；手册 §11 第 5 步）。
- 读取端注明主题归属与旅程阶段相互独立（`topic_map/read.rs`）。
- 旧四阶段的研究要点由不含目录的第 0 阶段生成（`e1aea26` 版 `topic_research_packet.rs`）。2026-11-11 合并为单次调用是为了减少阶段（手册 §11）。

待 P0 核实：同一提示词中的目录是否隐性影响了内容角度的措辞。

### 1.2 F5 的上游依赖和解除条件

该规则注释为 "Only one in-flight assignment may change a domain's topic catalog"。现行接纳逻辑已经保证目录一致：

- `topic_map_core/acceptance.rs` 拒绝任何新建主题（`status == "new"` 或 `proposed_topic`）。
- 归属合同下，接纳时在领域锁与命令锁内比较冻结目录与当前目录，不一致返回 `Conflict`，执行器记为 `topic_catalog_changed`。
- 目录发布按同样顺序取这两把锁（`topic_catalog.rs`）。

现有锁和目录比较可以保护不同来源的归属写入，但完整目录比较仅在 `recall.assignmentContract == topic-map.assignment.v2` 时走集合相等分支，其余走子集判断。P1 新合同必须显式继承完整目录相等校验、来源与配置复核、调用回执栅栏；同一来源继续阻止未决调用重复入队。拆掉的是不同来源间的领域派发互斥。接纳仍按领域锁、全局命令锁的顺序执行。

目录变化时按来源类型走已确认派发并结算后的重入队。现行定义重判只从已有作者结果出发；首次作者归属、首次评论归属以及已有定义重判各自要有可证明的回补路径，未知送达仍不重发。发布仅新增或替换目录的对照分别验证；新增情况下子集仍成立，可以检出误走旧分支。

## 2. 目标分工

| 层 | 负责 | 身份 | 模型调用 |
|---|---|---|---|
| 单篇理解 | L1 Core（作品）、评论理解（评论），L2 Deep 按需 | 现状不变 | 现状不变 |
| 作品研究要点（P2 新增） | 作品在某领域研究目标下的场景、旅程、内容角度、产品机会、限制 | (领域, Core 请求, Core 修订, 研究要点方法版本) | 每个身份一次，与目录无关 |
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
2. L1 的读取与自动入队按现行方法版本和材料版本判断复用。用全新 L1 方法承载领域字段会使旧 Core 退出复用条件；本包沿用 L1 合同。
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
2. 用 PR #715 样本的调用开始与结束时间，把首领等待、调用耗时及与同领域其他调用重叠的等待分开统计；重叠是可能受串行影响的时间，精确归因缺少历史逐次领取日志时记未知。
3. 核实目录发布退役主题后，受影响作者作品走的是重判还是重做首轮（`definition_candidates.sql` 对已归档结果的过滤与 `candidates.sql` 的已研究判断）。
4. 抽 10 篇作者已接纳结果及冻结定义对比内容角度与目录措辞；原始回包若已按保存期限清理，用已存结果并注明边界。
5. 统计作者单元数、评论信号数的分布和每来源平均 token，确定 K 与单元 token 上限的初值。
6. 按[全链路提效诊断](../../audits/work-pipeline-efficiency-audit-2026-12-08.md)第 6 节，取最近 7 天各领域入库→L1→评论研究→主题归属各段耗时的中位数与 P90、执行器按任务和批次类型的等待数、评论单元单次耗时与候选被合并比例，作为 D7–D9 的依据。

## 4. P1 纯归属合批与解除串行

### 4.1 迁移（`topic_assignment_unit`，按实施分支合并时下一个可用编号登记）

| 变更 | 内容 |
|---|---|
| 新表 `linggan_topic_assignment_unit` | `unit_ref` PK；`item_ref` UNIQUE 引用 `linggan_ai_batch_item`；`domain_ref`；`source_kind`（`author` / `comment` / `reassignment`）；`catalog_versions jsonb`（有序 topic/definition 对）；`method_version`；`created_at` |
| 新表 `linggan_topic_assignment_unit_window` | `unit_ref`、`window_ref`（UNIQUE）、`position`（1 起，PK 为 `(unit_ref, position)`） |
| 新表 `linggan_topic_assignment_window_failure` | `window_ref` PK、`item_ref`、`invocation_ref`、`failure_code`（引用 `linggan_ai_failure_code`）；单来源失败时写入 |
| 改 `linggan_topic_research_stage` | 主键改为 `(window_ref, stage_number)`；`item_ref` 改为非唯一外键。同一条目可挂多个窗口 |
| 改 `linggan_topic_research_dispatch`、`stage_result` | `item_ref` 外键改指 `linggan_ai_batch_item`（原指 stage 主键） |
| 改 `linggan_topic_research_result` | 去掉 `invocation_ref` 唯一约束，一次调用可写多行，`window_ref` 仍唯一 |
| 新视图 `linggan_topic_research_window_outcome` | 新单元以 `linggan_ai_research_item_outcome` 为底，窗口失败表覆盖为 `failed`。只有新单元条目已成功且该窗口无结果也无失败记录时，记 `topic_assignment_source_missing`。旧窗口保留旧阶段及迟到回执语义，按窗口列结果时先由现有合同确定有效阶段，仍需阶段明细的读取保留阶段级口径 |
| 失败码 | `topic_assignment_unit_invalid`（整体不可解析或合同不符）、`topic_assignment_source_missing`（某来源决定缺失）、`topic_assignment_source_invalid`（某来源决定不合法或引用越界） |
| 不可变 | 新表沿用 `linggan_plugin_runtime_forbid_mutation()` 触发器 |
| 提示词切换 | 仿照 `0251_topic_assignment_catalog.sql`：为 `topic_research` 新增一个提示词版本与种子配置并设为当前，系统文本改为按来源逐个判定，指令文本改为 `按 packet.contract=topic-map.assignment-unit.v1 与 outputSchema 输出，逐个覆盖 input.sources 及其 units`；更新 `linggan_ai_selectable_prompt_version`，B 阶段保留 assignment.v2 作者合同及可用配置，通过输入类型选择适配的提示词和配置。待 C 切完作者新入口并证明旧队列可恢复后再退役；仅未派发的旧条目进入 `task_retired` 回补 |

所有改动只放宽约束或新增结构，历史行不改写。迁移前检查存在未结算的主题派发时拒绝执行，检查规则参照 `0250` 与 `0251` 的在途检查和派发锁，包括已经保存回包但未完成应用的条目。旧交互条目在退役前保留兼容路径或等待正常结算，因为现行 `assignment_reentry.sql` 只恢复自动条目。main 已占用原拟的 0258–0260，B、C、E 均按落地时的编号同步完整 schema fixture。

### 4.2 派发与队列

- **移除串行**：删除 `executor/topic_resolution_order.sql` 的同领域互斥条件。同步更新 `tests/support/topic_resolution_order.rs` 与 `tests/topic_research_executor_postgres.rs` 中的串行断言，并新增"两条同领域归属并行、目录发布插入时一条返回 `topic_catalog_changed`"的测试。
- **新输入类型**：`batch_store::InputRef::TopicAssignmentUnit { unit_ref, collection_run_ref }`。`admission.rs` 的 `check_queue_input_scope` 对 `TopicResearch` 任务放行该类型；`executor/selected_collection_item.sql` 增加对单元窗口的范围判断。
- **执行器**：`executor/service.rs` 中 `TaskKey::TopicResearch` 按输入类型分派；单元路径新建 `executor/service/topic_assignment_unit.rs`，结构仿照现有 `topic_research.rs` 的 prepare / settle，同时更新 `executor/service/returned.rs` 的已保存回包恢复分派，从冻结的输入合同恢复，验证一次写回且零二次外发。
- **队列上限**：同领域自动待处理上限从按窗口计数改为按条目计数，常量仍为 8。涉及 `comments.rs`、`definition_repair.rs` 的 `pending` 查询，以及 `comment_candidates.sql`、`candidates.sql`、`retry_candidates.sql`、`topic_research_automation/producer.rs` 和 `topic_research.rs` 的准入及已选采集范围口径；按可执行条目去重，窗口与来源数另计，并保留近期与历史的来源配额。已选采集单元的所有来源均须满足冻结范围，领取与实际派发均检查。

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
- **校验**：整体解析失败或合同不符时整个条目失败（`topic_assignment_unit_invalid`）。逐来源复用现有 `resolve`，某来源缺失或不合法时只记该窗口失败，其他来源继续；数据库操作错误沿现行结算路径上抛，不归类为模型的来源无效。
- **写回**：每个来源一个保存点，调用现有 `publish_in`，成功写 `linggan_topic_research_result`，失败写窗口失败表。目录 `Conflict` 对整个单元生效，同一事务保留一致的失败回执并撤回该单元结果，条目记 `topic_catalog_changed`。用各来源对应的恢复生产入口重新入队，首次来源不得依赖已有结果的定义重判。
- **评论规则**：新增 `assignment_criteria_comment.txt`，判断对象写为"已保存的评论信号及其原文片段"。状态定义与 D01=B 约束不变，作者规则文件不改。

### 4.5 读取与兼容

- 以下位置经 stage 读取条目状态（`linggan_ai_research_item_outcome` 或 `linggan_ai_batch_item_control`），改为按窗口读取 `linggan_topic_research_window_outcome`：`topic_comment_source/read.sql`、`comment_retry_eligible.sql`、`retry_candidates.sql`、`definition_candidates.sql`、`comments.rs`（`previous`、冲突检查）、`definition_repair.rs`（冲突检查）、`ai_foundation/topic_research.rs`（运行列表、进度汇总、待处理计数）、`topic_research/eligibility.rs`。
- `assignment_reentry.sql` 保持条目级认证，恢复生产端再按窗口筛选。取消批次、队列容量、准备和结算应按条目去重。核对 `topic_research.rs` 的取消与手动作者入口、`topic_research_automation/producer.rs`、`admission.rs`、`selected_collection_item.sql`、可选采集证明与已保存回包恢复。解码或读取依赖 `invocation_ref` 的地方明确它是调用身份，单来源结果用 `window_ref` 或 `result_ref`。
- `topic_map/read_model.rs` 的表清单加入新表，保证读取缓存失效覆盖到新表。
- 旧窗口没有单元记录，按原路径读取，包括非终步阶段成功、失败或跳过，以及迟到回包。仅有阶段回执时保持原有状态，待单元窗口才使用新覆盖规则。方法版本 `topic-map.research.v6` 不变，评论与作者都不因 P1 重跑。

### 4.6 验收

隔离 PostgreSQL：

1. 同领域 13 条评论被编为 6+6+1 三个单元，每个单元一次派发，每个窗口各一行结果。
2. 单元内一个来源缺决定：该窗口记 `topic_assignment_source_missing`，其余正常保存；该窗口可单独重试，重试生成单来源单元。
3. 整体输出不可解析：所有窗口失败，条目只计一次失败；派发结果未知时不重发。
4. 目录在派发后变化：单元返回 `topic_catalog_changed`，各来源由相应生产入口恢复。覆盖只新增定义、替换定义、首次来源无既有结果和未知送达。
5. 两个同领域单元可以并行运行（F5 移除后）。
6. 旧单窗口记录的进度、重试和评论来源读取不变。
7. 自动待处理按条目计数，达到 8 时停止入队；单元多窗口取消只取消一次。仅应用 B 的版本仍能执行新建、已排队及合法恢复的旧作者任务。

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
| 迁移（`topic_work_research_points`，登记可用编号） | 新增 `linggan_ai_task`（标签"作品研究要点"，`handler_contract = topic-map.work-research-points.v1`）、种子提示词版本（系统文本取自现 `assignment.rs` 的研究要点指令与说话人规则）、种子任务配置（`budget_mode = unconfigured`）、`linggan_ai_task_setting`；登记任务开关、轮次状态与空 Skill 绑定，更新 `ai_batch_task_kind_valid` 的允许项和 `note_material` 范围，新增失败码并同步完整 schema fixture |
| `prompt.rs`、`provider_store.rs`、`task_config.rs`、`catalog.rs` | 按现有任务模式登记 |
| `executor/queue.rs` | 领取 SQL 的任务键清单加入 `topic_work_research_points` |
| `executor/service.rs` | 分派到新文件 `executor/service/topic_work_research_points.rs`；`executor/service/returned.rs` 识别并恢复已保存回包 |
| `admission.rs` | 新输入类型 `InputRef::TopicWorkResearchPoints { request_ref, collection_run_ref }` 的范围检查 |
| `apps/web/src/pages/settings/AiSettingsExperience.tsx` | 新任务条目"作品研究要点"；`topic_research` 的说明改为"主题归属" |

### 5.2 存储

| 表 | 内容 |
|---|---|
| `linggan_topic_work_research_points_request` | `request_ref` PK、`command_ref`、`domain_ref`、`work_ref`、`core_request_ref`、`core_revision_ref`（可空）、`method_version`、`input_hash`、`input_manifest`、`batch_ref`、`item_ref`（UNIQUE）、`created_at`；同一 (领域, Core, Core 修订, 方法) 同时只允许一个未决或成功请求，规则仿照 L1 请求；无修订的 NULL 也计为同一身份 |
| `linggan_topic_work_research_points_result` | `request_ref` PK、`invocation_ref`、`research_points jsonb`、`failure_code`，二者恰有一个非空 |

两张表都不可变。按 D6，生产端发现已发布的新修订后按新身份入队。候选查询、派发冻结、回包接纳、缓存失效及读取均解析同一个确切修订。当前图谱公用读取只查基础 Core，需要明确接入修订卡及该修订的证据版本。旧研究要点继续作历史读取，在当前所用证据仍合格时可标注旧版作为回退。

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
- **方法版本**：作者归属用独立的 v7 版本键，评论及其历史回补继续用原版本。初次切换时已有合格 v6 归属结果的 (领域, Core) 继续可读。新 Core 走 v7，定义重判、退休目录及重入队需认识旧 v6 和新 v7 的结果及合同。仅有 v6 窗口却无合格结果不得用作成功证明。
- **Mog 2026-12-08 已确认**：切换时，旧 Core 缺少可读 v6 归属或作品研究要点，保留为待处理。缺少哪项就显示哪项待处理，包括先前失败、未研究和旧结果仅归属成功。已有合格结果继续读取。D6 已发布修订仍按新身份入队。
- `assignment.rs` 中作者模式的研究要点分支（`researchInstructions`、`full_author` 输出结构、`resolve` 中的 `research` 处理）只保留给 v6 回包解码与离线重放（`replay_author`），新派发不再使用。

### 5.6 读取兼容

- **研究要点来源优先级**（`topic_map/core_read/projection.rs`）：同一 (领域, 作品) 先取当前 Core 的新研究要点；没有时先回退到同基础 Core 的上一个仍合格且明确标为旧修订的独立结果，再回退到合格 v6 作者窗口的 `output_json`；按作品独立选取研究要点与归属结果，保留已有比较结果的原范围；仍没有时显示"待生成研究要点"（沿用 `partial::pending_journey` 的未知语义）。旅程汇总（`work_summary.rs`、`read.rs::journey`）不改算法，只换来源；`read_model.rs` 追踪修订和两张新表的变化。新归属仍满足发布与读取的原有证据结构，兼容壳使用已保存的 Core 单元。
- **备选与产品机会的引用**（`topic_map/store.rs`）：现有 `researchResultRef` + 下标继续可写可校验。新增 `researchPointsRef` + 下标，模型生成的备选恰有一个引用，人工备选继续支持两者皆空。同步 API DTO、`topic_map.rs` manifest 白名单、`saved.rs` 的回读与来源复核，以及现有交接入口。运营方向历史的归属凭据继续使用归属结果，作品研究要点引用仅用于选题证据。
- **前端**：`topicDtos.ts`、`types.ts` 增加 `researchPointsRef`；`topicModel.tsx`、`engine.tsx` 提交时原样回传条目带的引用，不在前端推断。
- **进度**：`topic_research.rs` 的研究进度拆为"作品研究要点"和"主题归属"两组计数，旧窗口归入归属；缺字段时显示未知。

### 5.7 验收

隔离 PostgreSQL 与真实应用链：

1. 新 Core 同时产生一个研究要点请求和一个作者归属来源；两者互不等待，任一失败不阻塞另一个。
2. 升级归属方法（v7→v8 模拟）只重跑归属；升级研究要点方法只重跑研究要点。
3. 有合格 v6 历史结果的作品完成切换且不自动重跑；覆盖归属已完成但研究要点缺失、只有窗口无结果，以及新归属覆盖旧窗口后研究要点仍可读的情况。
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

现状：`executor/queue.rs` 的 `CLAIM_ORDER` 只按 `b.created_at,b.batch_ref,item.position` 排序。目前所有通过领取条件的条目按该顺序竞争槽位。较早的自动批次可以排在后发的交互任务前面，已经运行的任务继续执行。额度预留及材料外发准入在领取之后检查。

`kind='interactive'` 不能直接当优先级：评论清单人工提交（`comment_understanding/start.rs`）、标题打标（`ops_content_lens/label/run.rs`）也是交互批次，可能有几百条。因此按"人工单次操作"的近似值定义优先，`item_count` 统计不可变的批次执行条目，例如评论理解的一条目可以包含多条评论：

1. **优先条件**：`b.kind='interactive' AND b.item_count<=8`。对这类批次，运行中已有 2 条时该批次剩余条目暂不可领；放回先进先出仍会领到第 3 条，达不到 D7。沿用领取事务的锁和运行状态计数。8 与 2 为 D7 已确认的实施初值，与每轮 50 条是不同口径。用小批次的规模、等待 P50/P90 及自动队列老化检验阈值。
2. **排序**：对已经符合领取资格的条目按优先级降序，再按 `b.created_at,b.batch_ref,item.position`。现有任务开关、轮次位置限制、余额暂停、领域规则与领后的预算准入继续生效。选中采集专用路径共享排序，但范围 SQL 只允许冻结范围内的自动 L1 和作者主题条目，交互任务依然不可领。回包恢复继续走自身路径。
3. **不预留槽位**：本期不为交互任务保留并发位，避免没有人工操作时自动任务少用一个槽。P0 第 6 项和上线后的等待数据若显示仍需等满一次长调用，再单独提出预留方案。
4. **可观察**：执行记录的领取日志增加 `priority`。统计交互和自动任务的首领等待，以及最老可领取自动条目的年龄。
5. **Mog 2026-12-08 已确认**：自动条目的等待阈值依据数据另定。交互任务持续补入时仍可能挤压自动任务。首版执行 D7 的单批硬上限和无预留槽位，记录最长可领取自动等待。第 12 节本次在旧策略下采样，无法推导 D7 启用后的等待阈值。

验收（隔离 PostgreSQL）：

- 较早的自动批次有待领取条目时，较晚创建的 1 条交互批次先被领取；
- 超过 8 条的交互批次按原先进先出；
- 优先批次已有 2 条运行中时，第 3 条暂不可领取，即使队列没有其他候选；有空位后恢复；
- 同领域已有运行中的评论单元或主题条目时，优先条目仍按领域规则等待；
- `selected_collection_item.sql` 的自动条目仍按原顺序领取，范围内外的交互条目都不会经专用路径派发；轮次未开、已被余额暂停及已有回包恢复路径保持原口径。

### 7.2 评论研究增量入队（E5）

现状：`linggan_comment_research_automation` 每个领域每天在 `minute_of_day` 生成一份清单，每份最多 `selection_limit` 条评论（默认 300），清单按评论首次入库时间选取。开启自动提交时，提交端每次扫描从一份清单最多处理 16 个到期待办，L1 未完成的目标记为 `waiting_l1`，最早 5 分钟后可再查。实际会受扫描顺序、积压、目录与准入状态影响。

改动：

1. **迁移**（`comment_research_incremental`，使用可用编号并同步 `apps/api/src/local_web/full_schema_fixture.rs`）：
   - 新增 `cadence text NOT NULL DEFAULT 'daily' CHECK (cadence IN ('daily','incremental'))`；
   - 新增 `interval_minutes integer NOT NULL DEFAULT 30 CHECK (interval_minutes BETWEEN 10 AND 720)`；
   - 新增 `CHECK (NOT enabled OR cadence='daily' OR auto_submit)`，只有启用中的增量设置要求自动提交；延续 `NOT auto_submit OR enabled` 的停用语义，暂停保留 cadence；
   - 已有领域保持 `daily`，迁移不改任何现有设置。配置更新与扫描在同一领域设置行锁下计算 `next_run_at`，启用时按 cadence 调度，禁用时保留 NULL 约束。
2. **生成**（`comment_understanding/automation.rs` 的 `generate`）：
   - 增量模式下，已完成或空槽的 `next_run_at` 设为本次结束时点加 `interval_minutes`；仍在分页清洗的槽保留原 `scheduled_at`。生成、计数和推进沿用既有领域行锁与事务，维护 `UNIQUE(domain_ref, scheduled_at)`；
   - `selection_limit` 在增量模式下表示**每个本地自然日的累计上限**：按设置的 IANA 时区从 `generated_at` 归属自然日，在领域行锁下统计该日已生成的目标数；当地当日零点和次日零点分别转成 UTC，夏令时日按实际边界。目标上限为剩余额度且最多 1000，延续同领域、作品、评论的全局去重。模型 token 预算仍由独立的 Asia/Shanghai 账日计算；额度为 0 时只推进调度。时区变更按下方已确认规则生效；
   - 增量槽以锁定的 `scheduled_at` 减去 10 分钟作为共同截止点，分别传给 `refresh_clean_cache_in`、事实查询和首次接纳过滤。延续清洗每页满 200 时继续当前槽的规则。结算窗口有助于同一采集波次靠拢；自然日上限、16 条的提交截面、等待 L1 和研究单元容量仍可将评论拆到不同批次；
   - 没有新评论时不写空清单，只推进 `next_run_at`。
3. **提交**：沿用 `automation/submission.rs` 的状态机。L1 还未完成的目标在到期且被扫描到时复查。已有清单与待提交目标跨模式切换后仍在原清单受检查，预算与准入拒绝继续记为 `admission_blocked`。
4. **接口与页面**：`Change` 增加 `cadence`、`intervalMinutes`；`CommentAutomation.tsx` 增加"每天一次 / 持续增量"选择，增量时显示间隔和"每天最多评论数"，并说明必须开启自动提交。按 [UI Agent 渐进执行标准](../../governance/ui-design-execution.md) 执行。
5. **上线后切换**：部署后由 Mog 在页面上把需要的领域切到增量模式，或授权实施者代为切换；切换前后各取一天的 P0 第 6 项分段耗时对比。

验收（隔离 PostgreSQL）：

- `daily` 模式行为和现有测试结果不变；
- 增量模式按间隔生成，没有新评论时不写空清单；
- 当日累计上限在 UTC 跨日和夏令时长短日正确，用满后当天不再选取，并保持固定的模型预算口径；
- 结算窗口内入库的评论留到下一次；
- 运行中的增量模式要求自动提交；停用后保留增量配置，恢复需重新调度；
- 待 L1 的目标在 L1 发布后达到复查时点且通过准入时被提交；测试积压与普通复查。

风险：自动候选整理按已结算的评论研究**批次**触发，通常还需要该批产生新候选及任务开启。每份清单可拆成多批，每个来源批次最多登记一次整理。有无实际模型调用另看可用配对和派发。上线对比每个研究批次的目标数、每次调用的评论数、满足整理条件的批次数与真实整理调用数。30 分钟与结算窗口只控制选择频率，实际费用以对照为准。

**Mog 2026-12-08 已确认**：当天修改领域时区时，从下一个原时区自然日起按新时区计算额度。用原时区下一日零点对应的时间戳作为生效边界，变更前已选目标仍计入应覆盖的额度区间，避免切换时重新发放一份日额度。D8 的增量授权和每日上限保持。

### 7.3 预算拒绝退避到下一个预算日（§12.7.1 修复，并入 PR E）

现状：`budget::admit_in` 在领取之后、派发之前检查当天预算。拒绝后条目经 `queue.rs` 的 `defer` 回到 `pending`，5 秒后重新按原先进先出参与领取。从领取到退回这段时间，条目处于 `running`。`comment_understanding_order.sql` 按同领域 `running` 判断，所以评论研究会被一起挡住。当天额度不足的条目，当天重试不会成功。

改动：

1. **当天预算不足时退避到下一个预算日**。`admit_in` 返回 `daily_budget_exhausted` 时，条目回到 `pending`，`next_attempt_at` 设为下一个预算日零点，按 `linggan_ai_budget_day` 的 Asia/Shanghai 账日计算，`wait_reason` 保留 `daily_budget_exhausted`。`queue.rs` 新增带截止时间的延期，沿用原 `defer` 的租约围栏、`attempt_count=0`、`invocation_ref IS NULL` 和轮次评估。`daily_budget_unconfigured` 与其他准入拒绝维持现状。
2. **领取后先做只读预检，再做本地准备**。领取后先用批次冻结配置的预留额（输入上限加输出上限）对照当天账本做一次只读检查，不足时直接走第 1 条退避，不构建请求包、不等向量。派发前的正式准入照旧，两次检查之间被别的调用用掉额度时，仍由正式准入拒绝并退避。
3. **范围**：适用于所有通过 `budget::admit_in` 做日预算准入的执行路径，包括 `research_call.rs`、`work_comparison.rs`、`ocr_recognition.rs`、`probe.rs`。创作任务的月度美元预算（`reserve_creative_in`）不在本次范围。
4. **冻结配置**：预算上限读的是批次冻结的任务配置，改新配置不会让已退避的旧批次提前恢复。旧批次的处理见 7.5。
5. **可观察**：领取日志和执行记录显示"今日预算已用完，预计下一个预算日继续"及预计时间。

验收（隔离 PostgreSQL）：

- 额度不足的整理条目退避到下一个预算日零点，期间不再进入 `running`；
- 同领域后续评论研究条目在其退避期间可以首领；
- 下一个预算日到来后，该条目按原顺序可领；
- 预检通过、正式准入因并发用量拒绝时，同样退避且不产生调用；
- 其他准入拒绝的 5 秒延期行为不变；
- 跨预算日零点的领取、预检与准入用同一账日。

### 7.4 评论清单新评论优先（D10，并入 PR E）

现状：`comment_understanding/automation.sql` 在 `enabled_from` 之后按评论首次入库时间由旧到新选取。复核期两份清单各满 300 条，全部是 11 月 28 日的历史评论，新增作品 0 条进入（§12.7.2）。只改成增量模式时，仍会先消化历史存量。

改动（每天一次和持续增量两种模式都适用）：

1. **分两条队列**：以本次选择的截止时点为准（每天模式为生成时点，增量模式为 7.2 的结算截止点），首次入库在截止点前 24 小时内的评论进新评论队列，更早的（仍须不早于 `enabled_from`）进历史队列。
2. **3:1 穿插**：沿用主题评论归属的规则（`topic_research_automation/comment_candidates.sql`）：清单位置 1、2、3 给新评论，4 给历史评论，依此循环。一条队列不足时，剩余名额由另一条补满。每条队列内部仍按首次入库由旧到新，同一作品的评论保持相邻。
3. **提交顺序**：清单 `position` 反映穿插结果，`automation/submission.rs` 按 `next_check_at, position` 提交，新评论先提交。
4. 全局去重、每日上限、结算窗口与 `waiting_l1` 规则不变。

验收（隔离 PostgreSQL）：

- 新旧都充足时按 3:1 穿插；
- 一条队列为空时另一条补满上限；
- 24 小时边界按截止点计算；
- 同一作品的评论在同一队列内相邻；
- 每天模式和增量模式都生效；
- 历史队列不会被永久跳过：持续有新评论时，每份清单仍至少分到 1/4 名额。

### 7.5 候选整理预算按实测调小单次预留（D11）

现状：整理任务冻结配置的日上限 110,000 token，每次预留 104,000（输入上限 64,000 加输出上限 40,000）。实际单次结算 7,206–22,235 token，每个预算日首笔结算后就无法再通过准入，每天最多 1 次；近七天入队 55 条（§12.7.1）。7.3 修好后，整理不再挡住评论研究，但仍会积压。

Mog 于 2026-12-08 先确认按实测评估降低单次预留。核对 §12.8 后，Mog 同日授权 PR E 发布后的恢复配置：**以链路继续处理为先，整理任务日上限升到 1,500,000 token，单次输入 64,000、输出 40,000 保持现值**。只使用明确替换命令取消可确认从未派发的旧整理批次，并按获准配置重新登记一次。统计实际完成量、失败原因及输入缓存命中率。

1. **只读实测**（不调用模型）：
   - 全部历史整理调用的输入、输出、推理和合计 token 的 P50 / P90 / P99 / 最大值，以及截断或超限失败次数；
   - 按 `MAX_EVALUATION_PAIRS = 16` 和问题定义的长度上限，推算单次请求包输入的理论上限；
   - 原试算使用理论上限与实测最大值中的较大者作为输入上限，输出上限取实测 P99 的 1.5 倍并取整，以 110,000 为基准估算准入次数。该试算用于解释取舍。
2. **Mog 确认数值后**：通过正式任务配置路径发布新配置版本。这是生产配置变更，按授权执行并留回执。
3. **已入队的旧批次**：旧批次冻结旧配置，不会受益。实施前核对 `consolidation_queue.rs` 及其迁移里"每个来源批次最多登记一次整理"的约束。代码上允许对"整理批次已取消且从未派发"的来源批次重新登记一次，并用隔离测试证明不会丢整理、也不会重复整理。上线后取消这批从未派发的旧整理批次，并由自动整理在新配置下重新登记。取消生产批次属于生产写入，执行时单独报 Mog 授权。
4. **风险**：输出上限调小后可能截断长回包。验收时统计新配置下的截断率；出现截断就按单条失败处理并回报，不自动调大。

### 7.6 上线顺序

增量模式要等领取链路修好、整理不再积压后才启用，否则只会让更多评论进入同一个受阻队列（§12.7.3）。

1. 部署 PR E（7.1–7.4 及 7.5 的代码部分），各领域仍为每天一次。确认评论研究条目恢复首领、整理条目退避到次日。
2. 按 7.5 实测，Mog 确认数值后发布整理新配置，取消并重新登记旧批次。确认次日整理可以通过多次准入。
3. Mog 把 ADHD 切到持续增量模式（7.2 第 5 条）。前后各取一天，对比新评论从首次入库到清单、入队、首领、结果的耗时，以及整理的实际派发次数。

每一步的部署、配置发布、批次取消和模式切换都分别报 Mog 授权。

## 8. D9 实测：评论研究单元同领域并发

**已结项（2026-12-08）：Mog 确认维持串行，不做 PR F。** P0 实测与复核见 §12.5、§12.7。以后若在 7.3 修复后的数据里发现同领域串行成为主要等待，再作为新决定提出。以下保留原实测设计供追溯。

D9 原定先实测，再决定是否实施。现状是 `executor/comment_understanding_order.sql` 让同领域的评论研究单元和候选整理一次只跑一个。这么做是因为后一个单元能看到前一个单元新建的用户问题，写入时还有 `comment-understanding-domain:{domain}` 领域锁（`comment_understanding/publish.rs`）。

1. **只读实测**（P0 第 6 项，不调用模型）：按 `linggan_comment_research_unit.item_ref` 连接条目和 `linggan_ai_execution_attempt`，有持久回包时以 `dispatch_admitted_at → received_at` 估算派发到回包时长，另取 `finished_at` 衡量到结算的时间，单列无调用跳过、未知与仍在运行。以 `batch.created_at → item_control.started_at` 统计首领等待。同领域评论单元与候选整理在这段时间的运行重叠只是一项代理指标，无法重建每次等待原因或历史每小时真实 pending/running 快照。

   以问题定义的 `origin_invocation_ref` 追到创建批次；用回执 `output.newCandidates` 核对批次候选口径。分别统计后来出现在结算配对 `pairReceipts` 中并经校验判 `same` 的问题，以及实际人工确认的有效重定向（单列撤销）。注明观察期、覆盖率、尚未配对数；同一问题去重，未配对或无可用判断记未知。
2. **判断**：等待占比低，或重复比例已经偏高时，维持串行，本项结束。否则提出隔离对照：同一批评论分别以串行和同领域并发 2 运行，比较新建候选数、重复候选数、候选整理调用数和总时长。对照的真实调用规模在第 1 步之后另报 Mog 授权。
3. **实施（PR F）**：只有对照显示重复增加可控时才做。范围需在实测后确认。候选相似或同名作为审核线索，正式归并保留现有人工确认路径。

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
| D9 | 评论研究单元是否允许同领域有限并发（全链路 E6） | 先做 P0 实测再定 / 直接并发 2 / 维持串行 | **已确认（2026-12-08）：P0 后维持串行，不做 PR F**（第 8 节） | 串行只解释了很少一部分等待；主要卡点是预算重试，由 7.3 修复，避免并发带来的重复候选 |
| D10 | 评论清单的选取顺序 | 新评论优先 3:1 穿插历史 / 只选新评论 / 维持由旧到新 | **已确认（2026-12-08）：新评论优先，3:1 穿插历史**，每天和增量模式都适用（7.4） | 新作品的评论能进入自动研究；历史存量继续按 1/4 名额消化，不被饿死 |
| D11 | 候选整理每天最多 1 次通过预算 | 按实测调小单次预留 / 提高日上限 | **最新授权（2026-12-08）：日上限 1,500,000，单次上限保持现值**。按 §7.5 仅替换可确认从未派发的旧整理批次 | 给现有整理范围留出处理能力，按实际完成量与缓存命中率核对 |

## 10. 交付顺序与 PR 拆分

| PR | 内容 | 依赖 |
|---|---|---|
| A | P0 数据截面写回本计划（只读） | 无 |
| B | P1：归属迁移、单元派发与写回、移除串行、评论规则、读取改按窗口结果 | A 确定 K 与 token 上限 |
| C | P2：新任务、研究要点迁移、研究要点生产与读取、作者归属 v7 并入合批、引用兼容 | B |
| D | P3：命名与进度展示 | C |
| E | 第 7 节：交互优先（7.1）、评论增量入队（7.2）、预算拒绝退避（7.3）、新评论优先（7.4）、整理旧批次重新登记（7.5 代码部分）；不依赖 B–D，可并行 | 无；上线按 7.6 分步，各步单独授权 |
| F | ~~评论研究单元同领域有限并发~~：D9 确认不做 | — |

每个 PR 提交前运行 `bash scripts/ci-preflight.sh origin/main` 及受影响模块的隔离 PostgreSQL 测试；B、C 额外跑真实应用链。合并、迁移、部署、真实调用按工作包授权边界分别报告。

## 11. 风险

| 风险 | 应对 |
|---|---|
| 合批后不同来源相互影响判定 | 决定只能引用本来源证据，逐来源校验；对照中逐条复核变化条目 |
| 移除串行后并发接纳争锁 | 接纳已在领域锁内串行写入；模型调用可并发。测试覆盖目录追加、替换及冲突恢复，接纳时仍持领域锁和命令锁 |
| 放宽 stage 主键影响依赖"一条目一窗口"的查询 | 按第 4.5 节区分窗口、阶段与条目级读取；旧窗口的阶段回执保持可读 |
| 研究要点拆分后旧引用失效 | 历史结果只读保留，读取与校验同时支持新旧引用 |
| 拆分后研究要点内容变化 | P0 先查隐性影响；P2 验收对比同篇研究要点 |
| 迁移遇到未结算派发 | 迁移前检查，存在则拒绝执行 |

## 12. P0 结果

2026-12-08（北京时间）以 13:28 为固定截面，近七天为 12-01 13:28 至 12-08 13:28，生产版本 `630ad54c`。仅执行 PostgreSQL 只读查询和已存结果的文字抽查。按领域、窗口、阶段、执行尝试、调用和结果回执核对，公开只列聚合。样本的排队与调用耗时分开计算。当前有 4 个活动领域，统计期内有本节所列窗口和完整链路端点的领域只有 ADHD。

### 12.1 窗口和用量

| 领域 | 输入合同及执行模式 | 定义重判 | 窗口 | 已派发及实测 | 命中输入 | 未命中输入 | 输出 | 其中推理 |
|---|---|---|---:|---:|---:|---:|---:|---:|
| ADHD | 评论语义，单阶段 | 否 | 122 | 120 / 120 | 1,402,112 | 122,344 | 221,024 | 198,404 |
| ADHD | 作者 Core，单阶段 | 否 | 613 | 603 / 603 | 7,259,901 | 4,159,832 | 7,960,173 | 6,630,634 |
| 其余三个活动领域 | 全部 | — | 0 | 0 | — | — | — | — |

窗口按创建时点入组，调用通过 `linggan_ai_execution_attempt` 回连并按调用 ID 去重，只计已确认派发。用量取 `linggan_ai_budget_usage`。两列窗口和调用的分母不同，窗口数与实测调用数之差不能直接计为失败。

### 12.2 PR #715 原始 18 条样本

| 读数 | P50 | P90 |
|---|---:|---:|
| 主题归属条目入队至首次领取 | 360.5 秒 | 514.8 秒 |
| 调用获准派发至持久回包（18 笔） | 5.5 秒 | 13.6 秒 |
| 调用获准派发至调用结算 | 18.3 秒 | 26.9 秒 |

第一批样本条目 18:30:43 入队，18:39:40 首次派发，19:09:19 最后一笔结算。评论理解完成到主题条目入队的中位间隔为 222.8 分钟。这段时间在条目入队之前，不计入首领等待。

按条目累计首领等待为 7,015 秒。其中 3,527 秒与同领域其他已确认主题调用的派发至回包区间重叠，5,030 秒（71.7%）与其派发至结算区间重叠。先按单条评论合并重叠区间再相加。其他调用没有持久回包时，以其调用结算作为可用端点。该指标说明样本有很长一段时间处在同领域其他调用的结算窗内，同时可能受其他条件阻塞。缺少历史逐次领取和拦截原因记录，无法从中算出解除串行能节省多少。

### 12.3 目录退役与作者样本

- 历史回执中有 1 次带退役的目录发布，退役 127 项，涉及发布前已有作者结果的 118 个「领域、作品、Core」身份。后续登记的同 Core 定义重判为 0、首轮及其他非重判窗口为 0。代码上，退役发布过滤旧结果，首轮去重仍认旧窗口。这个截面看到的是归档后缺少自动补跑，不能把它算成重判或首轮重做。P1 回补验收要区分完整目录竞争和明确退役归档。 [定义候选过滤](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/topic_research_automation/definition_candidates.sql#L2) · [首轮窗口去重](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/topic_research_automation/candidates.sql#L10)
- 按接纳时点选最近 10 篇不同作品的作者结果，共 28 条内容角度。将角度名称、标题及回答任务与该次冻结的目录标签、定义和纳入排除条件对照。去标点后未找到完整目录标签的重合，按连续 8 个汉字检查也未发现目录片段复现。三个作品的角度为空。字面抽查不能辨认隐性的主题措辞或选题倾向，P2 仍需授权后的同篇对照。

### 12.4 规模和合批初值

下表按近七天实际调用创建时点取已测量派发记录，包含带入统计期的一笔作者调用，因此作者样本比按窗口创建时点统计多 1。

| 来源 | 实测调用 | 单窗口要点或信号 P50 / P90 / 最大 | 输入平均 / P90 | 输出平均 / P90 / 最大 |
|---|---:|---|---|---|
| 评论 | 120 | 1 / 3 / 6 | 12,704 / 13,094 | 1,842 / 4,159 / 9,898 |
| 作者 | 604 | 9 / 12 / 12 | 18,939 / 22,158 | 13,203 / 20,015 / 30,456 |

全部观察调用携带 48 项定义。当前主题模型配置输入上限为 80,000、输出上限为 40,000 token。P1 评论对照初值建议 K≤6，单元输入估算最多 64,000，预计输出最多 32,000，达到任一上限时缩组；按单条输出 P90 粗算六条约 24,954，实际合批可能出现更长的回包。保留现有完整目录，记录实际预算、输出截断和逐来源缺项。作者旧口径的输出含作品研究要点，不能直接用于 P2 纯作者主题归属的定额。

### 12.5 七天分段及 D7–D9

分段按终点落入近七天入组。L1 分段按作品首次成功 L1，评论分段按该批实际使用的 L1 外键或对应的语义请求连接。单位为分钟。长期存量、暂停与等待媒体都可能进入这个口径，分段之间也不是同一组固定样本。

| ADHD 分段 | 样本 | P50 | P90 |
|---|---:|---:|---:|
| 作品首次入库至首份 L1 | 880 | 4,404.97 | 4,960.78 |
| 实际使用的 L1 至评论研究入队 | 103 | 13,299.16 | 13,687.21 |
| 评论研究入队至评论结果接纳 | 103 | 6.74 | 567.11 |
| 评论结果接纳至首个图谱归属结论 | 119 | 12,339.46 | 23,780.83 |

| 批次任务 | 新入队执行条目 | 已首领 / 等待首领 | 首领等待 P50 / P90（秒） | 入队 / 首领每小时峰值 |
|---|---:|---|---|---|
| L1 自动 | 1,052 | 1,052 / 0 | 316.7 / 397.5 | 188 / 187 |
| L1 交互 | 6 | 6 / 0 | 0.2 / 0.2 | 3 / 3 |
| 评论理解自动 | 184 | 56 / 128 | 1,356.6 / 33,970.4 | 97 / 37 |
| 评论理解交互 | 9 | 9 / 0 | 0.5 / 102.4 | 3 / 3 |
| 候选整理自动 | 55 | 10 / 45 | 23,333.2 / 33,968.2 | 55 / 5 |
| 候选整理交互 | 1 | 1 / 0 | 0.1 / 0.1 | 1 / 1 |
| 主题归属自动 | 615 | 609 / 6 | 502.8 / 647.1 | 51 / 51 |
| 主题归属交互 | 120 | 120 / 0 | 408.8 / 945.4 | 40 / 39 |
| 模型探测 | 1 | 1 / 0 | 0.5 / 0.5 | 1 / 1 |

首领时间是条目第一次被领取，领取后再延期仍会保留该时间。因此「未首领」与当前队列的 pending 数不同。小时峰值分别按入队或首领事件的小时取峰，允许包含期前入队、期内首领；逐小时历史运行中数量缺少完整状态转换日志。

- **D7 等待阈值。** 136 个交互条目全部来自 1 项或 3 项的批次。本窗口无运营方向、创作标题和作品对照的交互观测，也未观察到在交互首领等待区间里，同任务较老自动条目获得首领的实例。主题交互 P90 已达 945.4 秒，证明有人等过，原因无法归为交互优先或 FIFO。先按 D7 开工，待有代表性的交互负载和「可领取自动条目」等待数据后再定阈值。
- **D8 增量。** 第一轮读数含停顿和存量，不能拿七天的 9 天级 L1 至评论入队分位数预测新增素材。上线对照另按评论首次入库、清单生成、L1 就绪和提交分开看，并统计已结算且新建候选的源批次和实际整理调用次数。
- **D9 先保持串行。** 评论单元自动记录有 17 次尝试、15 次实际派发成功；交互为 6 次尝试与成功。该批没有持久回包时间，派发至结算 P50/P90 分别是自动 22.6/64.3 秒、交互 30.2/52.0 秒。56 个已首领自动条目的总首领等待中，仅 2.63% 与同领域其他评论或整理的已确认调用至结算区间重叠。这个比例不覆盖本地准备期，也不能归因其余等待。
- **D9 候选基线。** 评论理解新建 27 个问题定义，结算回执报新候选 25 个。能按同一调用完整确认候选身份的 22 个里，3 个有可用配对判断，均无 `same`；另 5 个定义所在的混合状态批次里有 3 个获得判断，亦无 `same`。整个观察期实际正式归并 0 次。配对覆盖不足，0 次判重或归并不能估作重复率为零，当前数据不足以支持开启同领域评论并发。

### 12.6 Topic G4 与本包的关系

**建议另立对照，P1 保持完整目录，PR E 只调整排程。** 按现行代码，主题归属用完整合格目录作为判断输入和接纳快照；旧主题内核有本地 WeMM 混合召回的历史设计，但当前合同已改用完整目录。先对照同输入同目录的合批，才能测出请求数、推理 token 与队列改动带来的收益。若把召回同时切换成子集，难以判定未匹配或归属变化出自合批还是候选漏召回。这个风险在本批有实际例子，1-2 和 2-6 均需要区分「全目录确无匹配」与「可能有主题未进入候选」。

运行库只读核对显示，旧主题向量缓存已在 `0179` 退役；仍有评论 G4 的用户问题定义向量表。两者索引对象各自独立。因此 Topic G4 若进入当前链路，需要为主题定义版本建立自己的召回资料和验收口径。可复用本地编码运行时与回执机制。 [主题缓存退役迁移](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/database/migrations/0179_retire_research_relations.sql#L40) · [评论 G4 合同](../../data-contracts/comment-understanding.md#12-需求定义向量与-comment_embeddingg4)

独立阶段可以先把 G4 用于候选排序或隔离旁路对照，以完整目录、边界主题与未匹配结果为基线，再决定是否缩短发送目录和何时回退完整判断。本批目录只有 48 项，近七天评论输入缓存命中约 92%，优先测合批后的真实收益。 [当前请求构建](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/topic_research_packet/assignment.rs#L159) · [当前目录接纳](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/topic_map_core/acceptance.rs#L60) · [旧主题内核设计](topic-map-core-001.md)

### 12.7 未首领原因与新入库固定队列复核

沿用 §12 的七天窗和 12 月 8 日 13:28 截面，时间均为北京时间。另用当日 13:55:45–13:56:08 的 12 次只读快照验证当时仍在发生的领取行为。执行器版本取截面和快照所在的 `630ad54c`。历史判定使用开关事件、命令回执、轮次和用量账本。条目控制表只保留首领、结算和当前状态，无法补出七天内每次领取的拒绝原因。

#### 12.7.1 评论研究与候选整理为什么没有被领取

184 条自动评论研究中 128 条未首领（69.6%），55 条自动候选整理中 45 条未首领（81.8%）。173 条都来自 ADHD，使用同一个模型连接。候选整理未首领条目的入队时间为 12 月 7 日 15:03:35–15:22:46，评论研究为 12 月 7 日 15:03:32 至 12 月 8 日 09:01:45。复核时全部仍为 `pending`、已到领取时间、尝试数为 0，均无各自的延期原因。

| 领取条件 | 评论研究 / 候选整理 | 时间与证据 |
|---|---:|---|
| 指定采集范围或 blocked | 0 / 0 条有指定范围标记。无证据确认历史拦截 | 复核时 `/health.selectedCollectionRun = null`，当前启动文件与运行环境、12 月 3–4 日留存配置均无 `LINGGAN_SELECTED_COLLECTION_RUN`，留存日志无历史健康状态记录。12 月 5 日 00:55 有 3 条指定作品采集运行记录，未关联到七天内的 AI 范围条目。此时全局开关关闭，且早于本组入队。12 月 7–8 日两类自动生产本身证明对应产出时刻执行器未配置限定范围。其余历史时刻缺少配置或健康快照。 |
| `batch_control.state`、`cancel_requested` | 0 / 0 | 截面前无本组取消回执，复核均为 `open`，且未请求取消。 |
| 模型连接计费暂停 | 曾覆盖 69 / 45，截面为 0 / 0 | 12 月 7 日 15:45:59 记录 HTTP 402，18:30:41 同连接探测成功。59 条评论研究在恢复后才入队。这是可确认的一段中断。 |
| `linggan_ai_control` | 0 / 0 | 两类条目从各自入队到截面的全局、执行器和对应任务开关均开启。全局先前于 12 月 3 日 13:46:54 至 12 月 5 日 10:07:09 关闭，候选整理于 12 月 7 日 15:02:35 重开，均早于本组。 |
| 支持的任务、`lifecycle`、合同 | 0 / 0 | 两个任务均在允许列表且为 `active`，批次冻结的 `execution_contract` 与任务 `handler_contract` 一致。运营与 OCR 的附加筛选只针对各自任务。 |
| `attempt_count`、`next_attempt_at` 和轮次 | 0 / 0 | 本组尝试数一直是 0，采样时均已到期。按截面前轮次回执及当前控制分别复核，均满足 `item.position < (last_round_no+1)*50`。 |
| 同领域评论串行与旧条目优先 | 快照中 128 / 45 | 11 次快照中，三条已首领的旧候选整理轮流为 `running`，同域规则每次挡住全部 173 条。另一次没有运行中的同领域条目，但全部 173 条前面仍有已到期的旧重试。12 次的基础条件全部通过。 |

指定采集有效时，`selected_collection_item.sql` 仅放行带相应范围标记的自动 L1 和符合合同的作者主题条目。范围 blocked 时领取直接返回，主题生产器在限定范围内跳过评论归属和定义重判，执行器也跳过自动评论清单与候选整理扫描。上述是代码行为，历史启用时段标记为 `SOURCE_INCOMPLETE`。 [领取与排序](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/executor/queue.rs#L119-L163) · [指定范围过滤](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/executor/selected_collection_item.sql#L1-L23) · [健康端点](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/apps/api/src/local_web.rs#L695-L712) · [执行器生产条件](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/executor/service.rs#L204-L246) · [主题生产器](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/topic_research_automation/producer.rs#L20-L36)

**已观察到的持续卡点是旧整理条目的预算重试。** 同一领域的 `running` 检查从领取开始生效。观测的旧条目在 12 月 7 日 15:02:44–15:03:02 入队，比 173 条都早。它们反复递增领取代数，在 `running`（已领取、模型尝试仍为 0）和 `pending / daily_budget_exhausted` 间切换。预算只在领取后、派发前检查，拒绝后延 5 秒即重新参与原 FIFO。整个历史区间中这个机制占了多少秒不可恢复。 [同领域检查](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/executor/comment_understanding_order.sql#L1-L14) · [整理延期](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/executor/service/comment_problem_consolidation.rs#L535-L559) · [五秒退避](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/executor/queue.rs#L93-L107)

该组整理任务的冻结日上限为 110,000 token，每次要预留 104,000（64,000 输入加 40,000 输出）。12 月 7 日首笔于 15:24:34 结算 22,235 token，下一笔至少需要 126,235。12 月 8 日首笔于 00:00:43 结算 7,206 token，下一笔至少需要 111,206。两个预算日首笔结算后均无法再次通过相同额度校验。12 月 8 日截至截面，评论研究自己的日上限为 10,000,000，账本仅用 49,541，预留 104,000 仍足够。另有已经首领的条目在等向量（评论研究 15、候选整理 5），以及评论研究因向量不可用跳过 24 条、派发结果不明结束 2 条。这些属于领取后的问题，未计入 173 条。 [预留计算](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/executor/service/research_call.rs#L119-L128) · [任务日预算](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/executor/budget.rs#L19-L41) · [预算日时区](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/database/migrations/0131_ai_gen1_provider.sql#L192-L193)

#### 12.7.2 固定新增作品队列的三段等待

固定队列按作品的首次采集包接纳时间入组，只取截面前已有领域研究主用关系的作品。ADHD 904 篇，另两个活动领域合计 148 篇且无 L1 请求。下表只统计 ADHD，等待单位为分钟。尚无终点的条目保留计数，不纳入分位数。各子段分位数分别计算。

| 路段 | 可观测或可重建的时点 | 样本 | P50 / P90 |
|---|---|---:|---:|
| 入库 → L1 | 首次接纳 → L0 就绪代理 | 877 | 305.87 / 830.31 |
| 入库 → L1 | L0 就绪代理 → 自动开关首次同时满足 | 877 | 3,633.64 / 4,189.24 |
| 入库 → L1 | 自动开关通过后首个估算空位 → 实际自动入队 | 877 | 282.45 / 614.00 |
| 入库 → L1 | 实际自动入队 → 首份 L1 结论 | 868 | 6.00 / 7.52 |
| L1 → 评论研究 | 自动清单准入 → 自动入队／实际自动入队 → 接纳 | 0 / 0 | 无终点 |
| L1 → 评论研究 | 所用 L1 与评论材料均已接纳 → 实际交互入队 | 54 | 3.14 / 137.64 |
| L1 → 评论研究 | 实际交互入队 → 评论结果接纳 | 36 | 2.58 / 3.49 |
| 评论接纳 → 图谱 | 评论结果接纳 → 自动开关通过 | 36 | 1,516.42 / 3,034.19 |
| 评论接纳 → 图谱 | 自动开关通过后首个估算空位 → 实际自动入队 | 21 | 224.41 / 314.99 |
| 评论接纳 → 图谱 | 实际自动入队 → 图谱归属结论 | 21 | 6.71 / 9.37 |

**L1 的天级等待主要发生在自动开关生效前。** 904 篇中有 882 篇首次自动入队、6 篇首次交互入队、16 篇无 L1 请求。已有请求中的 14 篇截至截面无首份结论。868 篇有自动结论，首次入库到该结论的 P50 / P90 为 4,404.97 / 4,953.37 分钟。就绪代理用首份冻结输入对应的持久证据重建，图文取可读正文或已校验图片，视频取冻结转录中最后就绪的版本，再与首次接纳和领域主用时点取较晚者。882 份自动请求中 877 份可定位证据，748 份在 12 月 7 日 14:58:43 重开前已就绪。领域 L1 在 12 月 5 日 10:07:09 至重开期间关闭，12 月 7 日 18:30:37–18:35:19 又短暂停过。开关通过后按待执行和运行中的自动条目估算首个未满时点，扫描每 5 秒运行，页长 40，每个采集范围的 `QUEUE_LIMIT = 20`，扫描完一轮可休眠 60 秒。877 篇中 770 篇在开关通过至入队间遇到满队，满队区间约占这些样本累计等待的 47.0%。空位可先给较早扫描到的作品，历史游标与逐篇预检结果未持久化。16 篇无请求没有冻结输入，无法用同一方法重建就绪时刻。 [材料条件](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/evidence/src/research_dossier/readiness.rs#L49-L146) · [L1 扫描与容量](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/content_understanding/automation.rs#L166-L211) · [扫描循环](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/executor/service.rs#L292-L312)

**自动评论的固定新增队列卡在生成清单。** ADHD 有 706 篇作品带已接纳的 9,923 条评论，其中 87 篇在 12 月 7 日 15:00 后首次接纳了 1,311 条。评论自动研究从 11 月 30 日 21:59:21 停到 12 月 7 日 14:58:43。复核窗内实际生成两份清单（12 月 7 日 15:03:00 与 12 月 8 日 09:00:03），各满 300 条。清单 SQL 从符合初筛条件的评论按首次接纳由旧到新选取，两份名单的 600 条都首次接纳于 11 月 28 日 00:31–03:26，新增作品队列的清单目标为 0。逐条的清洗资格或首次排进历史名额的时刻无法从未入选快照重建。已入选旧目标在复核时分别有 4、5 条处于 `waiting_l1`，`admission_blocked` 均为 0；这是后续提交状态，且会覆写，没有证据把新增队列等待归到这两个状态。固定队列只看到 6 篇的 54 条交互评论请求，36 条接纳，余 18 条截至截面无接纳结果。 [清单生成及刷新](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/comment_understanding/automation.rs#L182-L242) · [选取顺序与上限](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/comment_understanding/automation.sql#L1-L14) · [等待 L1 与准入](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/comment_understanding/automation/submission.rs#L119-L165)

**图谱的长等待主要在入队前，剩余积压已碰到主题任务自己的预算。** 对每条评论取截面前该领域、作品、评论身份最新的已接纳研究结果，36 条都有语义信号。图谱候选查询要求领域与任务开启、最新结果含信号，并限制领域全部自动窗口（含作者）中待执行和运行的数量小于 8。领域图谱自动化 12 月 5 日 10:07:09 关闭，至 12 月 7 日 15:00:55 重开。36 条开关放行时均有估算空位，等待中均遇过满队。以入队或观察截面截断，满队累计 177.67 条目小时，占 427.65 条目小时的 41.5%。21 条生成窗口并给出归属结论，另 15 条在截面前无窗口。最新来源、去重与接纳在实际写入时复核，历史扫描游标与未入队的逐请求拒绝原因未留存，首个空位是资格代理，无法确定每个请求当时排到哪一轮。12 月 8 日 07:31:53 最后一笔主题派发后，当日账本最终占用 9,911,406，余 88,594 低于下一笔预留的 120,000。13:28 截面已有 8 个待处理窗口，主题预算限制继续派发，队列满又阻止后续入队。21 条的端到端 P50 / P90 为 230.99 / 3,356.69 分钟。 [候选、容量与排序](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/topic_research_automation/comment_candidates.sql#L9-L64) · [入队时复核](https://github.com/Himog0921/linggan-intelligence/blob/630ad54c/crates/intelligence/src/ai_foundation/topic_research_automation/comments.rs#L205-L227)

#### 12.7.3 PR E 上线条件与待 Mog 确认事项

1. **增量上线顺序。** 建议先修领取链路，再启用 PR E 的增量入队。PR E 可以独立审查。每日清单的 300 条门槛解释了新增没进自动研究，预算重试解释了已入队的研究又无法首领。先启用增量会让更多材料进入同一个受阻的领取队列。建议让确知当日无法预留的旧整理条目退出当日短间隔重试，并验证同领域后续合格评论可以首领、次一预算日整理任务可以继续领取，保留现有领域串行和人工正式归并。另一选项是先批准调整整理额度或单次预留，经代表性样本校验后再启用增量。这个选项可能改变花费或输出能力，也需要处理已入队批次的冻结配置。两条路径都可以先用隔离测试验证。
2. **D9 已确认（2026-12-08）：维持串行，不做 PR F。** §12.5 的 2.63% 是 56 个已首领自动评论条目的累计首领等待中，与同领域其他已确认评论研究或整理调用的派发至结算区间重合的比例，仅能用于解释这一小部分观察到的等待。§12.7.1 确认了模型派发前的预算重试也能造成长等待，优先修正重试。保留“修复后重测，再评估 PR F”为另一选项，样本需覆盖实际运行占用与候选重复判断。
3. **D7 仍待数据。** 继续采用已确认的小批优先规则，等领取恢复后再用真正可领取的自动任务衡量等待，届时决定等待阈值。对照同时记录新增评论从首次接纳到清单、入队、首领和结果的数量，及候选整理的实际派发次数。

本次核查只读取生产记录、启动配置及健康响应。正式归并仍由人工确认。

### 12.8 D11 整理额度实测与待确认数值

2026 年 12 月 8 日 15:07（北京时间），对生产 `7491bd9a` 做单快照只读统计。全部历史有 8 次已派发的候选整理调用，最早为 11 月 20 日 20:24，最近为 12 月 8 日 00:00。7 次成功且用量完整，1 次 `ai_provider_failed` 未提供可用量或限制诊断。用 PostgreSQL 离散分位数计算，P90、P99 在 7 个样本里均落在最大值。推理 token 已包含在输出，合计为输入加输出。

| token 口径 | 实测数 | P50 | P90 | P99 | 最大 |
|---|---:|---:|---:|---:|---:|
| 输入 | 7 | 2,121 | 3,582 | 3,582 | 3,582 |
| 输出 | 7 | 10,366 | 20,765 | 20,765 | 20,765 |
| 推理 | 7 | 10,347 | 20,704 | 20,704 | 20,704 |
| 合计 | 7 | 12,341 | 24,347 | 24,347 | 24,347 |

回包诊断与条目失败码中，已确认截断 0 次、输入或上下文超限 0 次。另 1 笔失败缺少这些字段，原因仍未知。历史有 5 次全量配对（171–1,363 对，含旧版合同），3 次向量配对（8–24 对）。16 对从未是历史自动整理的统一上限。

**理论输入按实际请求结构计算。** 16 个评估配对最多带 32 条不同定义。每条发送名称、主体、目标、障碍，语境不发送。评论研究生成的名称上限为 30 字，数据库可接受的定义用去除两端空格后的名称 120 字作为兼容口径，其他三个字段各 500 字。用现行 JSON 字段、别名、配对键、任务系统提示和判定指令，按执行器 `estimate_input_tokens` 的同一规则计算。字段取普通中文时上界分别为 51,613 或 54,493 token。考虑 JSON 转义，取允许长度的字段、以每字符三估算 token 的可存储控制字符填满时，16 对保守上界分别为 149,533 或 158,173。该边界用实际请求估算器复算，无法替代供应商计量；旧值若包含数据库长度检查未计入的首尾空格，需以实际构包校验为准。 [评估上限](https://github.com/Himog0921/linggan-intelligence/blob/7491bd9a/crates/intelligence/src/ai_foundation/comment_understanding/consolidation_queue.rs#L16) · [定义长度](https://github.com/Himog0921/linggan-intelligence/blob/7491bd9a/database/migrations/0177_comment_problem_workflow.sql#L39-L45) · [实际载荷及配对上限](https://github.com/Himog0921/linggan-intelligence/blob/7491bd9a/crates/intelligence/src/ai_foundation/executor/service/comment_problem_consolidation.rs#L40-L43) · [同一估算器](https://github.com/Himog0921/linggan-intelligence/blob/7491bd9a/crates/intelligence/src/ai_foundation/transport.rs#L120-L137)

| 定额口径，待 Mog 确认 | 输入上限 | 输出上限 | 单次预留 | 日上限 | 每日可通过次数 |
|---|---:|---:|---:|---:|---|
| 当前冻结配置 | 64,000 | 40,000 | 104,000 | 110,000 | 按 7 笔实际结算的最低用量 7,206，首笔后不能再通过同样的预留 |
| 按 7.5 公式取 16 对保守上界与实测最大值的较大者 | **158,173** | **31,148** | **189,321** | **110,000** | **0** |
| 受控 16 对、普通中文边界的对照读数 | 54,493 | 31,148 | 85,641 | 110,000 | 可同时预留 1 笔。顺序结算用实测最高或中位估算均为 2 笔，用最低估算为 4 笔 |

输出建议为 `ceil(20,765 × 1.5) = 31,148`，样本量有限，缩减后须统计真实截断率。生产自动整理当前仍允许最多 400 对和 200 条定义。即使使用普通中文填满定义，一个覆盖 200 条定义的 400 对合成请求也可达 346,864 估算 token。因此 54,493 只供已限制大小的对照，直接用于自动整理可能在派发前跳过较大请求。**建议先完成 7.6 第 1 步的代码验证，再由 Mog 决定是否另做按真实载荷大小拆组的对照。** 对照须保留超出单次上限的剩余配对并跟踪完成率，再请 Mog 确认可发布的输入和输出值。上述试算按原日上限 110,000 评估。Mog 后续选择先恢复吞吐，已授权将日上限升至 1,500,000，继续保留原单次上限（§7.5）。精确额度配置、替换批次回执和上线后实际完成量分别记录。

**其他任务的当前设置。** 下表以当前设置中的模型输入、输出上限求和。已入队批次继续使用各自冻结配置。最后一列按每笔都占满预留额计算，实际结算释放额度后可增加准入次数。

| 活动任务 | 单次预留 | 日上限 | 预留占比 | 仅按预留可容纳 |
|---|---:|---:|---:|---:|
| 候选整理 | 104,000 | 110,000 | 94.55% | **1** |
| 深度内容理解 | 1,000,000 | 10,000,000 | 10.00% | 10 |
| 主题研究 | 120,000 | 10,000,000 | 1.20% | 83 |
| 评论研究 | 104,000 | 10,000,000 | 1.04% | 96 |
| L1 内容理解 | 104,000 | 10,000,000 | 1.04% | 96 |
| OCR 识别 | 16,384 | 无日上限 | — | — |
| 评论向量 | 按文字字符计量 | 30,000 字符 | — | — |

创作标题、创作者账号核定、创作者研究、方向列表草稿、方向立项、模型探测、运营标题标注、作品对照及旧创作的当前任务设置为 `unconfigured`，单列为额度未配置。探测另按冻结的探测输入预留。创作月度美元预算仍按独立规则处理。 [任务日预算](https://github.com/Himog0921/linggan-intelligence/blob/7491bd9a/crates/intelligence/src/ai_foundation/executor/budget.rs#L19-L41)

### 12.9 PR E 生产恢复验证

2026-12-08 北京时间 16:24，生产独立 PostgreSQL 在四个服务排空后应用 `0270_comment_research_incremental`、`0271_comment_consolidation_registration`。数据库台账与发布版本校验和一致。16:25，四个服务运行在 `ceb46a4f`，网页和数据库健康检查通过，执行器开始新一代领取。ADHD 评论研究保持每日自动提交。 [PR #725](https://github.com/Himog0921/linggan-intelligence/pull/725) · [交付检查](https://github.com/Himog0921/linggan-intelligence/actions/runs/48014176284)

旧配置下实际观察到 3 个候选整理条目和 8 个主题研究条目的下一次尝试统一排到 12 月 9 日 00:00。16:26 发布候选整理日上限 1,500,000 token，单次上限保持输入 64,000、输出 40,000 token。通过任务设置接口取消了 53 个 ADHD 旧整理批次。每个批次都具备正式取消回执，且旧批次无已派发或派发未知的模型调用。其他任务额度保持原值。

截至北京时间 16:39，53 个来源批次均已各重新登记一次，全部冻结到新配置。53 个替换条目仍在等待领取，未观察到正式归并。ADHD 还有 121 个较早的评论研究自动条目处于待处理或运行，同领域继续按入队顺序串行。此截面已验证重新登记，整理的真实派发和结算待验。

发布后，15 个此前未获领取的评论研究条目获得首次领取。评论研究共派发 22 次，12 次完成，接纳 ADHD 评论结果 49 条，其中 46 条有语义信号。另 10 次供应商调用失败，4 次网络错误，6 次流式响应中断，未见连接欠费暂停。12 次有用量的输入共 69,895 token，其中缓存命中 10,880，按输入 token 加权为 15.57%。用量未知的失败调用不计入命中率。

观察期无新的 ADHD 主领域作品或评论首次入库。主题研究当日已计 9,911,406 token，剩余 88,594 低于单次预留 120,000。8 个窗口继续等北京时间 12 月 9 日 00:00，观察期内没有评论入图。ADHD 下次每日清单为 12 月 9 日 09:00。生产在 16:31 后更新至包含 PR E 的 `55f4d6df`，复核网页健康、迁移台账及新整理配置均有效。增量模式的生产对照按 7.6 顺序等待前述验收。

### 12.10 PR E 上线验收与只读排查

2026-12-08 北京时间 17:13 截面。生产证据取执行回执、日预算账本与本机日志。以下日预算均为系统内 token 占用，供应商实付需另按用量和价格核对。

#### 12.10.1 评论研究的 10 笔失败

复取部署后最早 22 笔已确认发起的评论研究调用，调用创建时间为 16:26:42–16:38:20，与 §12.9 的 12 成功、10 失败一致。项目账本上都是 `ai_provider_failed`。下表保留适配器原始分类，时长取回执的 `elapsed_ms`，接收字节取响应体字节回执。没有回执的量记未知。

| 批内序号、回执前缀 | 发起时间 | 适配器失败码 | 耗时 ms | 接收字节 | 输出 token | 尝试次数 / 自动重试 | 日预算占用 |
|---|---|---|---:|---:|---:|---|---:|
| 9 · `6c184cef-d38` | 16:33:05.005 | `provider_stream_interrupted` | 25,865 | 23,325 | 未知 | 1 / 否 | 104,000 |
| 11 · `198cf21b-d85` | 16:34:07.302 | `provider_network_error` | 5,214 | 未知 | 未知 | 1 / 否 | 104,000 |
| 12 · `0329aa9b-18a` | 16:34:15.992 | `provider_network_error` | 5,221 | 未知 | 未知 | 1 / 否 | 104,000 |
| 14 · `6cf81379-0ff` | 16:34:44.440 | `provider_stream_interrupted` | 36,571 | 370,413 | 未知 | 1 / 否 | 104,000 |
| 15 · `2b8e9260-65b` | 16:35:25.704 | `provider_network_error` | 5,214 | 未知 | 未知 | 1 / 否 | 104,000 |
| 17 · `d0ac175c-772` | 16:36:02.706 | `provider_stream_interrupted` | 33,216 | 242,758 | 未知 | 1 / 否 | 104,000 |
| 18 · `18028979-9e1` | 16:36:38.263 | `provider_stream_interrupted` | 29,712 | 266,675 | 未知 | 1 / 否 | 104,000 |
| 19 · `bace84bc-571` | 16:37:15.997 | `provider_stream_interrupted` | 35,450 | 358,070 | 未知 | 1 / 否 | 104,000 |
| 21 · `096b4c53-3ed` | 16:38:10.240 | `provider_network_error` | 5,304 | 未知 | 未知 | 1 / 否 | 104,000 |
| 22 · `ef63e92d-9af` | 16:38:20.312 | `provider_stream_interrupted` | 28,499 | 165,795 | 未知 | 1 / 否 | 104,000 |

4 笔网络错误在取得 HTTP 响应头前结束。6 笔流中断收到 HTTP 200 和部分响应体，未得到可确认的终帧。冻结的超时为 3,600 秒，适配器子进程另有 1 秒退出余量。SSE 上限为 `min(67,108,864, 262,144 + 40,000 × 2,048) = 67,108,864` 字节，非 SSE 响应上限为 16,777,216 字节。已记录的最大响应体是 370,413 字节，最长耗时 36.571 秒，且未出现 `response_too_large`、`output_limit` 或 `provider_timeout`。本地流大小、输出 token 限制和本地调用超时均无触发证据。网络错误集中在约 5.2 秒，仍无法确定是否为上游网络设备的超时。 [传输限制](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/contracts/src/ai_limits.json#L5) · [流字节与超时处理](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/apps/pi-adapter/src/adapter.mjs#L101) · [终帧分类](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/apps/pi-adapter/src/diagnostic.mjs#L143)

查 16:32:30–16:39:05 的 Shadowrocket／MacPacketTunnel 系统日志，共 108 条。同段有 XPC 连接中断和隐去目标的网络路径记录，未找到与模型上游目标或调用回执可一一对应的连接记录。Cloudflare Tunnel 日志属于服务入口，不能作为模型外连证据。适配器启动清空环境变量，代码没有显式读取系统 HTTP 代理配置，这也无法排除系统 VPN 在路由层转发。现有证据只能定位到 HTTP 回应前的传输失败和 HTTP 200 后失去完整响应，供应商与网络代理之间仍缺逐连接证据。 [适配器子进程](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/pi_adapter.rs#L568)

10 笔诊断均为 `manual_review`，冻结配置只允许 1 次尝试，SDK 的 `maxRetries=0`，终态条目也不满足再次领取条件。未确认供应商实际收费的情况下，共占系统日预算 **1,040,000 token**。每笔输入、输出不全时，账本取预留额、已有占用和已知用量之和的最大值，本批实际都是 `64,000 + 40,000 = 104,000`。 [单次准入](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/ai_foundation/executor/service/research_call.rs#L46) · [SDK 重试设置](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/apps/pi-adapter/src/adapter.mjs#L188) · [账本触发器](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/database/migrations/0138_ai_gen1_invocation.sql#L223)

#### 12.10.2 主题研究的账日与 P1、P2 规模估算

按 `linggan_ai_budget_usage.budget_day = 2026-12-08` 入组，通过执行尝试、stage 和 window 归类。存在 `definitionReassessment` 的窗口先判为定义重判，其余按 `semanticRequestRef` 区分评论和作者。成功输入的未命中部分用输入减缓存读命中计算。失败已测量单列，其输出和推理不重复加总。

| 窗口来源 | 确认派发 / 派发未知 | 成功调用 | 成功未命中输入 | 成功命中输入 | 成功输出 | 失败已测量 | 未知按预留 | 合计占用 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 作者 | 280 / 1 | 276 | 2,026,083 | 3,334,397 | 3,810,627 | 129,192 | 120,000 | 9,420,299 |
| 评论 | 33 / 0 | 32 | 31,207 | 376,960 | 63,142 | 19,798 | 0 | 491,107 |
| 定义重判 | 0 / 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| 合计 | 313 / 1 | 308 | 2,057,290 | 3,711,357 | 3,873,769 | 148,990 | 120,000 | **9,911,406** |

失败已测量是 5 笔，仍按输入加输出结算。另 1 笔是作者窗口、派发未知、占满 120,000 预留。缓存读命中的输入全额计入日预算。缓存价格只影响另算的金额。余 88,594，低于 120,000 的下次预留。 [账本与金额](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/database/migrations/0138_ai_gen1_invocation.sql#L223) · [预算准入](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/ai_foundation/executor/budget.rs#L25) · [定义重判标识](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/ai_foundation/topic_research_automation/definition_repair.rs#L165)

同日成功的 308 笔都携带同一份 48 项主题目录。用冻结的派发目录重建模型字段，紧凑 JSON 为 47,698 字节，项目估算器读数 18,421。它高于该日评论调用的整个实测平均输入 12,755，不能直接当作供应商计量。以下以每次重复目录及公共前缀 **10,000 token** 为情景参数，给出同等工作量的一天。作者、评论实测平均缓存读命中分别约 12,081 和 11,780，提供量级参照，无法精确拆出目录成本。 [主题载荷](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/ai_foundation/topic_research_packet/assignment.rs#L159) · [模型字段裁剪](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/ai_foundation/topic_research_packet.rs#L105) · [输入估算器](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/ai_foundation/transport.rs#L119)

| 同等工作量情景 | K=3 | K=6 |
|---|---:|---:|
| P1 评论归属，32 个窗口合批后的调用数 | 11 | 6 |
| P1 少发重复公共输入 | 210,000 | 260,000 |
| P2 作者归属，276 个窗口合批后的调用数 | 92 | 46 |
| P2 少发重复公共输入，拆分净额计算前 | 1,840,000 | 2,300,000 |
| P2 同时计入作品研究要点的新调用，每个旧作者窗口净增加 6,000 token 的情景 | 净省 184,000 | 净省 644,000 |

P2 的 6,000 是敏感性参数，涵盖重复发送的作品证据、独立提示和输出变化，需同篇对照验证。按上表参数，P2 净额的盈亏线约为每旧作者窗口 6,667 / 8,333 token。P1 与 P2 合计情景为每日约 **39.4 万 / 90.4 万**，实际取决于合批填充率、上限触发和输出变化。这里只计算成功样本，失败预留节省、重判避开重新生成研究要点及任务间额度迁移均未计入。分别看 `topic_research` 和新增研究要点账本，以及二者合计，才能区分额度转移与净节省。

#### 12.10.3 评论研究请求的前缀

执行器先以冻结系统提示构造单独的系统消息，配置有 Skill 时把 Skill 附在系统提示之后。本样本 22 笔使用同一任务配置，Skill 为空。可编辑的任务指令放在用户 JSON 内。当前 serde_json 未启用 `preserve_order`，用户消息实际按键名序列化为 `catalog → contract → instruction → responseRequirements → targets → workContext`。适配器的新 Agent 每次收这两部分，`cacheRetention='none'` 表示没有显式请求 SDK 缓存保留，供应商返回的缓存命中仍由用量回执记录。 [请求组装](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/ai_foundation/executor/service/research_call.rs#L70) · [序列化载荷字段](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/ai_foundation/comment_understanding/contract.rs#L54) · [适配器消息](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/apps/pi-adapter/src/adapter.mjs#L188)

领域目录不超过 200 条时用全量、按定义创建顺序排列。超过上限时，实际目录取评论向量召回和同作品已有支持问题的选集，再保留原目录顺序。22 笔都是召回模式，展示 25–130 条，22 份有序问题引用集合两两不同。作品语境来自该单元的冻结 L1，包含摘要和选定知识单元，同一 L1 可以复用。目标数组中的清洗评论、父评论语境和局部别名随单元而变。把变量最早的目录放在用户消息前面，让固定指令和固定结构要求落在许多不同的前缀之后。 [全量目录与顺序](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/ai_foundation/comment_understanding/catalog.rs#L35) · [召回选集](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/ai_foundation/executor/service/comment_understanding.rs#L318) · [冻结作品语境](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/ai_foundation/comment_understanding/context.rs#L18)

建议先用显式顺序序列化固定合同、任务指令、响应要求，再放目录、作品语境、目标评论。保留目录集合、别名映射和检查合同，避免为扩大缓存故意塞回复杂的全量目录。用冻结问题引用重建原有目录，并离线比较前后 22 个请求的可共用前缀。12 笔有用量的样本中，首笔之外的 11 笔各多出约 1,103 个估算单位，合计约 12,133。若供应商实际新增命中其中四分之一至一半，以原 69,895 输入为分母，15.57% 可达到约 **19.9%–24.3%**。这是情景预估，实际依赖缓存分块、命中有效期和模型端点，现有用量无法证实收益。优先比较完成率、语义结果与样本内加权命中率。

#### 12.10.4 部署脚本的端口校验

运行态使用独立容器、外置数据卷和回环端口 55433。默认 `local-runtime.sh migrate` 却会先启动 Compose 的 `postgres`，再把该服务的发布端口与运行态 `POSTGRES_PORT` 比较。实测新启动的 Compose 容器没有发布该端口，校验在读写迁移台账之前中止。这是迁移入口选择了另一套数据库，保留端口校验有助于避免误写。同步脚本已能按 `LINGGAN_POSTGRES_CONTAINER` 读取独立库的迁移台账。 [默认迁移入口](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/scripts/local-runtime.sh#L307) · [端口校验](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/scripts/local-runtime.sh#L92) · [运行同步检查](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/scripts/runtime/sync.sh#L79)

建议给迁移命令增加显式的外置运行库入口，由选定的发布 checkout 读取运行态合同并验证回环端口、容器数据挂载、数据库身份和排空凭证。统一复用原有迁移顺序、单文件事务及校验和台账。Compose 路径仍从 Compose 读取端口和凭据。手册按入口写明备份、排空、迁移、安装和身份复核，外置入口失败时保留诊断。可先更新手册把当前维护步骤记录下来。脚本实现后，用独立的可丢弃数据库证明错误目标会在写入前拒绝，同一迁移重复执行能核对台账。

#### 12.10.5 次日核验与 Mog 决定

17:13 截面有 63 个候选整理自动条目待领取，含 53 个新配置替换条目。替换条目派发与结算均为 0。三个旧整理条目的午夜退避见 §12.9，新配置尚无预算拒绝实证。8 个 ADHD 主题窗口均定到 12 月 9 日 00:00，按窗口清单保留此基线。评论研究下次每日清单是 12 月 9 日 09:00。该时点尚未到，实际清单 3:1 和入图结果待次日核查。

- 晨间每日清单用持久化的 `generated_at` 作截止点。按首次入库包时间重分前 24 小时与历史，逐位置检查前三新后一旧、队内首次入库与同作品相邻、一侧不足补齐。分别报告首次入库数、入选数及提交状态。
- 候选整理按来源批次与登记号核查真实派发、结算和延期。如果未触发预算拒绝，将该分支标为未触发。关联午夜等待的八个主题窗口核查 12 月 9 日派发及结论，评论只有写出实际主题归属时才计入图。 [每日清单截止点](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/ai_foundation/comment_understanding/automation.rs#L277) · [评论清单排序](https://github.com/Himog0921/linggan-intelligence/blob/55f4d6df/crates/intelligence/src/ai_foundation/comment_understanding/automation.sql#L15)

| 决定 | 可选项与建议 |
|---|---|
| 供应商故障定位 | 可以只看后续自然调用，或授权采集不含正文与密钥的连接、首字节、断开原因和终帧关联。建议先保留单次尝试并做关联取证，拿到逐连接证据再决定是否调整线路或重试。 |
| 缓存与主题额度 | 可以先批准固定指令前置对照，或维持现行顺序只观测。建议固定样本对照，同时优先验证完成率。P1 合批按已定范围推进对照，P2 在同篇双任务实测前仅作容量估算。预算调整仍单独确认。 |
| 下次迁移 | 可以先补手册，或补手册同时授权独立迁移入口的实现与隔离测试。建议后者，关闭本次已复现的目标选择缺口。 |
| 持续增量 | 可以按 §7.6 留在每日模式等待实测，或在领取和整理均稳定后另行授权试点。建议先完成次日实测。正式归并继续由人工确认。 |

## 核对依据

- 归属与研究要点：`crates/intelligence/src/ai_foundation/topic_research_packet/assignment.rs`、`assignment_criteria.txt`、`topic_research_packet.rs`（`publish_in`）
- 研究要点结构与校验：`crates/intelligence/src/topic_map_research_analysis/schema.rs`、`topic_map_research_analysis.rs`
- 入队：`topic_research_automation/candidates.sql`、`comments.rs`、`comment_candidates.sql`、`definition_repair.rs`、`definition_candidates.sql`
- 派发与执行：`ai_foundation/executor/queue.rs`、`executor/topic_resolution_order.sql`、`executor/service/topic_research.rs`、`admission.rs`、`batch_store.rs`
- 接纳与目录：`crates/intelligence/src/topic_map_core/acceptance.rs`、`crates/intelligence/src/topic_catalog.rs`
- 读取：`topic_map/read.rs`、`topic_map/core_read/projection.rs`、`topic_map/store.rs`、`topic_map/direction_history.rs`
- 存储：`database/migrations/0176_topic_research_execution.sql`、`0247_ai_returned_response.sql`、`0250_retire_topic_review_stages.sql`
- PR E 与 D9–D11：`executor/budget.rs`（`admit_in`）、`linggan_ai_budget_day`（`0131_ai_gen1_provider.sql`）、`executor/service/research_call.rs`、`executor/service/comment_problem_consolidation.rs`、`topic_research_automation/comment_candidates.sql`（3:1 穿插先例）、`executor/queue.rs`（`CLAIM_BASE`、`CLAIM_ORDER`）、`executor/selected_collection_item.sql`、`executor/comment_understanding_order.sql`、`comment_understanding/automation.rs`、`comment_understanding/automation/submission.rs`、`comment_understanding/publish.rs`、`comment_understanding/consolidation_queue.rs`、`database/migrations/0135_ai_gen1_batch.sql`（`item_count`）、`0239_comment_research_automation.sql`、`0241_comment_selection_submission.sql`、`apps/web/src/pages/corpus/comments/CommentAutomation.tsx`
- 先例：[评论理解合同](../../data-contracts/comment-understanding.md) §1 的研究单元结构；`0230_comment_understanding.sql` 的任务登记写法
