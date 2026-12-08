# 评论理解合同（Comment Understanding V2）

> 状态: 代码事实优先
> 最后核对: 2026-11-30（G4 需求定义向量、召回与向量配对）
> 适用范围: `comment-understanding.v1`、`comment-problem-consolidation.v1`、研究单元、需求身份与派生状态（迁移 `0230`–`0233`）；需求定义向量与 `comment_embedding`（迁移 `0252`）
> 事实来源: `database/migrations/0230_comment_understanding.sql`、`crates/intelligence/src/ai_foundation/comment_understanding/`、[实施计划](../plans/active/comment-understanding-v2-001.md)
> 冲突时以谁为准: 当前 migration/代码/隔离 PostgreSQL 测试；语义标准以计划第 3 节为准，提示词是它的实现

迁移 `0232` 在候选代码中退役旧评论三阶段，清除空阶段表。研究、目录历史、主题研究和机会卡使用 V2 结果或有效支持。HTTP 和任务行为见[研究自动化执行合同](research-automation.md)。

## 1. 一次调用与一个研究单元

一个研究单元是同一作品的若干条评论，对应**一个 batch item、一次模型调用**。目标（评论）仍是各自独立的 `linggan_comment_research_request`；单元只固定共享的 L1 上下文和模型看到的需求目录。

| 表 | 含义 |
|---|---|
| `linggan_comment_research_unit` | `unit_ref`、`item_ref`、`domain_ref`、`work_ref`、`l1_request_ref` |
| `linggan_comment_research_unit_target` | 单元内的评论：`request_ref` 唯一，`position` 从 1 起 |
| `linggan_comment_research_unit_dispatch` | 派发时的 `invocation_ref` 与 `catalog_problem_refs`（有序，别名 `p<n>` 即第 n 个） |

数据库保证：L1 请求与单元同作品、同领域；目标是同作品、同领域、同批次的 `comment-understanding.v1` 请求。`request` 的批次、命令和 `result` 的调用不再唯一，一次调用的结果按评论各写一行。

## 2. `comment-understanding.v1`

模型端载荷（`payload()`）：`contract`、`workContext`、`catalog`（`ref` 为 `p1…`，含 `label/actor/goal/barrier/context`）、`targets`（`targetKey` 为 `t1…`，含 `researchText` 与 `parentContext`），任务指令放在 `instruction`，固定的输出与证据要求放在 `responseRequirements`。模型看不到任何 UUID。

响应（Schema 由 `response_schema()` 生成）：`newProblems[]`（`newKey/label/actor/goal/barrier/context`）与 `targets[]`（`targetKey/outcome/reason/reasonCode/signals[]`）；信号为 `kind/proposition/evidence/problem`，`problem` 为 null 或 `{ref,newKey}` 恰好一个非 null。

接纳（`accept_unit()`）按最小单位降级：

| 缺陷 | 后果 |
|---|---|
| 不是合法 JSON、合同名不符、顶层字段缺失或多余 | 整个单元失败：`unit_output_invalid` |
| 目标缺失 / 重复 / 字段不合法 / outcome 与 signals 不一致 | 该目标失败：`target_missing` / `target_invalid` |
| 所有信号都被丢弃 | 该目标失败：`target_all_signals_invalid` |
| 证据在**本条评论清洗后文本**里不是唯一连续片段；kind 非法；同 kind 同位置重复 | 丢弃该信号，计入 `droppedSignals` |
| 归属格式无效、目录别名不存在、新定义未声明、定义无效或重复声明、主动暂缓 | 信号保留，去掉归属，`eligibilityState = deferred_context` |
| 单条目标超过 12 条信号 | 只检查前 12 条，其余计入 `droppedSignals` |

归属暂缓原因分别记录为 `problem_assignment_shape_invalid`、`problem_catalog_alias_unknown`、`problem_new_key_missing`、`problem_new_definition_invalid`、`problem_new_key_duplicate`、`no_problem_assignment`。多条评论明确请求同一资源、目标和障碍相同时，共用一个定义。单独回复口令时，按评论本身可确定的意图判断。

每个信号的命题只表达本条证据能够完整支持的意思。接纳器验证证据片段的位置与来源。命题语义需要通过样本评估。没有被信号引用的 `newKey` 不建需求。输出被截断（`unit_truncated`）由调用方依据 finish_reason 判定，不在接纳器内。

## 3. 存储的单条结果

写入 `linggan_comment_research_result.result`，合同名 `comment-study.semantic.v2`，沿用 v1 全部字段，并增加结构化原因：

`outcome`、`reason`、`reasonCode`、`signals[]`（`kind`、`proposition`、`sourceRef`、`evidenceSpan{start,end}`、`problemFrame`（恒为 null）、`eligibilityState`、`eligibilityReason`、新增 `problemRef`）、`droppedSignals`。

只有 `no_signal` 才能保存 `reasonCode = promotion`。其余新格式结果使用 null。兼容仍省略该字段的旧格式响应，结果也保留缺省。评论目录优先读取该字段，只有缺少该字段时才使用有限的正向理由匹配。

信号序号是它在 `signals[]` 中的下标，对应 `linggan_comment_problem_membership.signal_ordinal`（0–11）。

## 4. 需求身份与派生状态

需求（Problem）是稳定身份：`linggan_comment_problem_definition.problem_ref` 唯一，V2 不修改定义。**候选/正式不存储**，由视图实时推导；合并只追加重定向，旧定义与支持保留。

| 视图 | 含义 |
|---|---|
| `linggan_comment_problem_active_redirect` | 未被撤销的重定向 |
| `linggan_comment_problem_resolution` | 每个需求 → 当前活的需求 |
| `linggan_comment_current_research` | 每条评论（领域、作品、评论 ID）当前算数的研究：最新一条有成功结果的 V2 请求；已被限制的评论不算；更新的失败请求不抹掉旧成功 |
| `linggan_comment_problem_support` | 经重定向解析后的有效支持 |
| `linggan_comment_problem_current` | 每个活的需求一行：`state`、`signal_count`、`comment_count`、`author_count`、`work_count`、`last_researched_at` |

状态：`author_count ≥ 2` 为 `formal`，否则 `candidate`。作者按（平台，作者 ID）去重；作者为空的评论计入评论数，不计入作者数。**正式化不代表市场规模、普遍性或商业价值。**

重定向写入由触发器校验：同领域；`from` 与 `to` 都不能已有生效的重定向；按领域咨询锁串行化。因此图中不会成环。撤销写入 `linggan_comment_problem_redirect_revocation`。

## 5. 候选整理与人工归并

执行器使用 `comment-problem-consolidation-review.v1` 对冻结配对产出建议。模型给出 `same`、`different`、`narrower` 或 `uncertain`，并为主体、目标和障碍分别给出关系。程序校验每个引用对应的维度和字段存在性。仅当一方缺少主体字段时，可用该方明确指出主体的名称作为证据。消除缺失或错用的引用后，裁决与有效依据冲突时降为 `uncertain`。程序检查结构与引用，语义正确性通过复核验证。 对模型使用单独的 `comment-problem-pair-judgment.v2` 回包合同。每项只含配对键、裁决和三个关系枚举。执行器从冻结定义生成字段引用并保存既有复核回执，模型无需逐侧重复字段名。模型收到包含完整 JSON 示例的系统指令。JSON 对象模式仍由本地验证做结构和字段检查。回执保留结构化依据、模型原裁决和较窄方向，不留模型自由文本。

自动整理以研究批次为单位。全部单元终止且本次新建过候选时，创建一个自动整理批次。管理员可以在取消从未派发的旧整理批次时，通过取消命令的 `replacementTaskConfigRef` 指定已生效的新配置，随后按该配置登记一次替代批次。普通取消、已派发及派发状态不明的批次均不进入替换。原登记与回执保留。设置运行配置 `LINGGAN_COMMENT_CONSOLIDATION_PILOT_BATCH` 为一个源研究批次 UUID 时，停止自动入队，候选整理执行器只派发通过准入且与该批次关联的试跑任务。手动试跑要求源批次已结束、属于请求领域、产生过候选且未关联整理批次。试跑沿用候选整理的全部准入规则，向量闸门关闭时等待。配置值无效时暂停整理。配对由程序提出，分两种模式，派发记录的 `pairing_mode` 和回执 `pairingMode` 写明本次用了哪一种（Mog 2026-11-30 选择根治方案（G4））：

- **向量配对（`vector`）**：`comment_embedding` 闸门开启时使用，与目录大小无关。范围是本次研究批次新建、当前仍为候选的需求；领域级手动整理为领域当前全部候选，新的在前。手动单批试跑只以指定研究批次新建且当前仍为候选的需求为起点，两种入口都在全领域当前需求中找近邻。每个候选取余弦相似度最高的 `PAIR_TOP_K`（8）个当前需求，相似度不低于 `PAIR_FLOOR`（0.45）。逐个候选加入，单次调用最多 400 个配对、200 个需求；装不下的候选计入回执 `deferredCandidates`，还没有向量的计入 `unvectoredCandidates`，都不会被配对。载荷额外列出 `pairs`（`pairKey`、`left`、`right`），模型只判断列出的配对。向量配对只读已存的定义向量，从不调用本机运行时。领域内还有当前定义缺向量时，整理条目以等待原因 `comment_vectors_pending` 延后，不计费，由执行器的维护步骤（§12）补齐后再领取，不退回全量模式。相似邻居在准备事务之前、不持有重定向锁时排好；准备事务在锁内只按当时的需求状态过滤并套用上限。
- **全量配对（`full`）**：G4 之前的模式，只在 `comment_embedding` 闸门关闭时使用。读取完整 V2 目录，上限 150 个候选、200 个需求，超过上限以 `comment_catalog_too_large` 跳过。枚举至少一方为候选的需求对。超过每次 400 对的上限时整批以 `comment_catalog_too_large` 跳过。

配对键为 `q<a>-<b>`（`a<b`，按载荷目录的序号），派发记录冻结每个别名对应的两个需求。每次最多提出 400 对，零配对以 `comment_consolidation_no_pairs` 跳过。载荷使用需求名称、主体、目标、障碍和短别名。

单批试跑写入逐对回执而不写重定向。指定源批次可分别提交一次普通向量试跑和一次固定对照。固定对照使用请求的 `evaluationPairs`，最多 16 对同领域当前需求，绕过向量检索。它不占用普通试跑位或正式整理位，`output.pairingMode` 为 `fixed`。既有派发表对非向量方式仍记录 `full`。人工预期和真实评论原文不进入模型载荷。有效回执覆盖全部派发键，区分 `decided`、`uncertain`、`omitted` 和 `filtered`。 可解析的回包保留全部逐对结果。全部漏答或过滤时，批次以 `ai_output_invalid` 失败，仍保留逐对回执。整批格式、合同名或数组形状错误时，仅显示派发数量和失败位置。诊断保留固定代码，不留模型原始回包。

普通手动或历史自动整理同样只写判定回执。普通模式下，人工通过 `POST /redirects/approve` 确认一对有依据的 `same`。服务器在领域锁内校验成功调用、判定合同、冻结配对、人工操作范围、两方当前状态与撤回资格。每次确认只追加一条重定向及命令回执，由现有作者数和创建时间排序决定存活方。试跑与旧回复不可用作批准依据。撤销继续通过 `revoke_redirect` 追加异常处置事件。
## 6. 任务与失败码

`comment_understanding` 已注册：生命周期 `active`，开关关闭，预算 `unconfigured`，未绑定模型，提示词 v1 为草案；批次只允许 `interactive`，外发材料类别为 `note_material` 与 `comment_material`，两类许可都要有才能派发。入队只通过 `comment_understanding::start`，不能走通用的批次创建。

失败码：`unit_output_invalid`、`unit_truncated`、`target_missing`、`target_invalid`、`target_all_signals_invalid`（已在迁移中注册）；单元在调用前被跳过时写在条目上的 `comment_l1_unavailable`、`comment_catalog_too_large`、`comment_embedding_unavailable`（召回所需的本机向量运行时正在退避、额度已用完或本次编码失败）、`ai_source_unavailable`；目标在结算时评论已不可读的 `comment_publication_withheld`。等待原因（条目延后、不计费）：`comment_vectors_pending`（定义向量尚未由维护步骤补齐）、`comment_recall_input_changed`（召回后、派发前评论文本发生变化）。

## 7. 规划与启动（T0）

`preview(domain, selections, rerun)` 与 `start(Start)` 共用一个规划函数。选择项是 `(workRef, sourceRef, observationRole)`，一次最多 1000 条。

- 资格：V1 来源门，差别是不读研究底稿、允许评论者作者未知；能确认来自创作者本人的评论排除，作品作者或评论者身份未知仍可研究。作品必须有可用的 L1 Core（`core_cards_in` 的第一张，其 `analysisRef` 即 L1 请求 ID），否则计入预览的 `waitingL1`。
- 不进计划：已有成功结果（除非 `rerun`）、已在排队或运行、上一次调用结果未知（`ai_dispatch_unknown`）。
- 切分：按作品分组，每单元最多 `UNIT_MAX_TARGETS`（20）条且不超过输出估算上限；之前因输出被截断失败的评论，每次失败容量减半，最小为 1；作品评论多的先执行。
- `planHash` 不含随机单元 ID；启动重算并比较，不一致为冲突。启动在同一事务里写一个批次、每单元一个条目和 `unit` 行、每条评论一行 `request` 与 `unit_target`，按领域加咨询锁避免两个启动规划同一批评论。命令幂等。

预览返回：`planHash`、`knowledgeCutoff`、`taskConfigRef`、`taskRevision`、`selectedCount`、`researchableCount`、`unitCount`、`expectedModelCalls`、`workCount`、`waitingL1`、`alreadyResearchedCount`、`alreadyQueuedCount`、`dispatchUnresolvedCount`、`excludedCounts`、`units`。

## 8. 执行（T1、T2）

同一领域同一时间只执行一个单元（领取条件，`executor/comment_understanding_order.sql`）。

准备（一个事务）：核对任务配置与外发许可、单元与请求属于本次批次；逐条重读评论，不可读的写入失败结果；读冻结的 L1 卡并投影为作品语境；读需求目录；组装载荷并创建调用；**在调用之前**写入 `unit_dispatch`（有序目录、`catalog_mode` 和召回所用的模型版本）。

需求目录有两种模式（Mog 2026-11-30 选择根治方案（G4））：

- **全量**：当前需求数不超过 `CATALOG_FULL_MAX`（200）时，目录全部放入。
- **召回**：超过 200 条、召回已由**真实评论评估**通过门槛（§12，以当前运行版本附带的门槛回执为准）且 `comment_embedding` 闸门开启、运行时未在退避、额度未用完时使用。条目本身不补算定义向量：领域还有当前定义缺向量时，单元以 `comment_vectors_pending` 延后、不计费。向量齐备后，准备事务之前用本机 WeMM 计算本单元每条待发送评论清洗后文本的向量（一次请求，最多 20 条），期间与模型调用一样每 5 秒续租条目。评论向量只在本次执行的内存里，不写入任何表。准备事务内，每条评论取相似度最高的 `RECALL_TOP_K`（25）个需求；本作品已有有效支持的需求全部先放入，其余按名次轮流（各评论第 1 名，再各评论第 2 名……）补足，总数不超过 `CATALOG_RECALL_CAP`（150）。入选需求仍按创建时间排序并编为 `p1…`。闸门关闭或召回未通过门槛时，超过 200 条的单元照旧以 `comment_catalog_too_large` 跳过；运行时正在退避、额度已用完或本次编码失败时，以 `comment_embedding_unavailable` 跳过。两种跳过都发生在模型调用之前。召回名次和相似度依赖 MPS 上的 bf16 计算与当时的目录，按设计不保证逐位复现；审计依据是派发记录冻结的目录（`catalog_problem_refs`）和模型版本。

成功单元的回执增加 `catalog{catalogMode,catalogShown,catalogTotal}`。

结算（一个事务）：重读评论，调用期间被撤回的评论写 `comment_publication_withheld`；识别截断（适配器的 `output_limit` 失败或 `finish_reason=length`）为 `unit_truncated`；否则用 `accept_unit` 接纳，顶层不可用或全部目标未接纳为 `unit_output_invalid`，逐条失败码单独保留；成功则 `publish_in` 写入每条评论的结果、新需求（每个被引用的 `newKey` 一个）和支持关系，失败则给每条已发送的评论写失败结果。调用账本、批次条目状态在同一事务里结算。

## 9. 运行回执与取消

`read_run(domain, batch)`：每个单元的状态与失败码、目标按状态和失败码的计数、模型调用数与输入输出 Token（来自调用账本）。`cancel`：停止后续派发。已经发出的调用仍结算用量，取消后不接纳其尚未发布的结果。

## 10. 下游读取

`comment_research::current_source_in(request)` 是 Topic Map、Topic 评论来源和评论概览读取"某条研究对应的评论"的唯一入口：V1 研究按冻结输入复核；V2 研究只要求评论仍可读，L1 与清洗版本不作为有效性条件。三处 SQL 以"该请求有成功结果行"判断成功，不看同批次其他条目的状态。评论目录的"最近一次研究"状态对 V2 请求从单元条目与结果行推导。

Opportunity 从有效支持视图读取 V2 归属并保留原始支持键。当前指标和原声排除已失效或已移到另一需求的提及。研究单元和整理成功后请求刷新，撤销由现有周期刷新发现。机会卡仍按自身的分期、来源和作者资格计算指标。


需求的定义来源被限制后，历史身份和重定向记录保留。模型目录排除该定义。当前需求通常省略该定义。若仍有合并可撤销，列表及详情保留屏蔽定义和原声的撤销入口。重定向历史和机会卡只显示撤回提示。Opportunity 继续按可见评论计算支持。若研究单元派发后目录中的定义被撤回，该响应只结算用量，停止接纳。

## 11. 本机 V2 HTTP 入口（G5）

以下路径以 `/api/local/comment-research/v2` 为前缀，沿用本机同源访问与禁止缓存约束。所有写命令使用命令编号，回执表示提交或取消请求已受理。

| 方法与路径 | 事实和动作 |
|---|---|
| `POST /preview`、`POST /runs` | 批量选择预览与原计划启动。运营可从预览为缺 L1 的作品调用现有内容理解预览和提交。 |
| `GET /runs`、`GET /runs/{batch}`、`POST /cancel` | 领域内最近运行、单元和评论回执、失败重选项、用量和取消。 |
| `GET /latest`、`GET /overview` | 评论最近执行和当前可展示结果分开读取。概览展示当前 V2 信号、正式需求与候选数量。 |
| `GET /problems`、`GET /problems/{problem}` | 当前需求列表、作者与作品计数、最多三段代表原声、重定向和撤销历史。 |
| `POST /consolidation`、`POST /redirects/revoke` | 手动提交候选整理，在当前领域撤销已发生的合并。单批试跑要求 `judgmentOnly: true`，且 `researchBatchRef` 与运行配置相同。逐对回执从 `GET /runs` 读取。 |

以下列表字段为增量字段，旧客户端可以忽略：

- `GET /runs` 的每个运行包含 `targetCount`（本批次评论数，即单元目标数）、`workCount`（涉及作品数）、`unitCounts` 与 `outcomes`。`unitCounts` 按单元条目状态计数：`completed`=succeeded，`failed`=failed，`pending`=pending+running，`cancelled`=cancelled+skipped，四项之和等于本领域单元数。`outcomes` 只统计状态为 succeeded 的单元写入的结果行，按结果 `outcome` 分为 `signals`、`needsContext`、`noSignal`；失败目标不计入。
- `GET /problems` 的每个需求包含 `summary`。需求定义没有单独保存的描述，服务端用 actor、goal、barrier 组成一句话（如「<actor>希望<goal>，但<barrier>。」）。goal 与 barrier 都为空时为 NULL；定义来源已撤回时也为 NULL。
- `GET /overview` 包含 `researchBreakdown` 与 `recentSignals`。`researchBreakdown` 对 `corpusSummary.eligibleCommentCount` 的同一批可研究评论按优先级互斥分段：`withResult` 为存在当前成功结果（与目录 `studyState=studied` 同口径），`running` 为无成功结果且有排队或运行中的研究，`never` 为从未发起研究，`failedWithoutResult` 为其余评论，即最近一次研究失败或被取消且没有成功结果。四段之和等于 `eligibleCommentCount`。`recentSignals` 从概览已有的当前有效结果中选取，最多 5 条，按结果写入时间 `acceptedAt` 倒序排列。每条包含 `requestRef`、`proposition`、`kind`、`authorDisplayName`（来自该评论最新观察，可为 NULL）、`acceptedAt` 与 `commentKey`，不返回评论者外部 ID。来源资格与 `solutionPreview` 相同：使用相同的结果选择，并经过 `current_source_in` 复核。
- `POST /preview` 增加逐作品计划 `groups` 与排除明细 `excludedTargets`。`groups` 每项包含 `workRef`、`workTitle`、`selectedCount`、`researchableCount`、`unitCount`、`alreadyResearchedCount`、`waitingL1`（布尔）、`activeCount`（排队或运行中，对应 `alreadyQueuedCount`），另有对账用的 `waitingL1TargetCount`、`dispatchUnresolvedCount`、`excludedCount`（来源闸门排除数）。每个作品的 `selectedCount` 等于其余六项计数之和；各项跨作品求和分别等于预览顶层的 `selectedCount`、`researchableCount`、`unitCount`、`alreadyResearchedCount`、`alreadyQueuedCount`、`dispatchUnresolvedCount`、`waitingL1.targetCount` 与 `excludedCounts` 各项之和。`workTitle` 与评论目录同源；只为本领域作品读取，否则为 NULL。作品按可研究数、所选数倒序，再按 workRef 排列。`excludedTargets` 按选择顺序列出未进入计划的选择，每条包含 `workRef`、`sourceRef`、`commentExternalId` 与一个 `reason`，判定顺序和取值为：来源闸门码（与 `excludedCounts` 键相同，如 `creatorVoice`、`source_unavailable`）→ `waiting_l1` → `already_queued` → `dispatch_unresolved` → `already_researched`。来源闸门拒绝的评论只在其作品属于本领域时给出 `commentExternalId`，否则为 NULL。明细最多 200 条，`excludedTargetsTruncated` 表示是否截断。计数始终覆盖全部选择。预览仍在只读事务中完成，不写入任何记录。
- `GET /runs/{batch}` 的每个单元增加 `workTitle`（与评论目录同源，可为 NULL）与 `outcomes{signals,needsContext,noSignal}`。`outcomes` 只统计该单元写入的结果；单元未成功时为 NULL。两个字段都不包含评论者外部 ID。

评论目录可按已提交的筛选和排序生成研究清单。运营选择检查的前 100、300、500 或 1,000 条结果。清单从筛选首页开始，沿目录游标读取，加入可选评论的来源引用。任一页失败时整份清单作废。清单留在当前领域的工作台会话，运营用同一份清单预览并确认启动。缺 L1 时沿用内容理解入口，L1 就绪后可用原清单重新预览。生成清单和预览均不提交评论研究任务。

列表和详情中的需求状态均由有效支持实时推导。展示代表原声前重检来源资格，再按已保存信号的字符范围取原文。V1 HTTP 保留到后续退役阶段。

### 研究记录的自动化设置

每个领域可在「评论研究 → 研究记录 → 自动化设置」选择每天一次或持续增量。默认关闭，初始设置为北京时间 09:00 每天一次，每份清单最多 300 条。持续增量需同时开启自动提交，可设 10–720 分钟的间隔，默认 30 分钟。两种方式的评论上限均可设为 1–1,000 条。

首次启用记录增量起点。到点后，执行器使用目录现有清洗规则补齐增量评论的索引，每次最多处理 200 条，两种方式均以选择截止点前 24 小时划分新评论和历史评论。清单按三条新评论穿插一条历史评论，一边不足时另一边补齐。每组按各作品最早入库时点排序，同一作品的评论相邻，再按评论首次入库时间排序。清洗尚未完成时，同一时间槽在后续扫描继续准备。清单以作品和评论的稳定身份去重，超出每份清单上限和以后恢复目录资格的评论可进入后续清单。暂停保留增量起点和历史清单，恢复后继续处理积压。每天一次按每份清单的上限取数，空批也有记录。错过的多个时间槽在执行器恢复后合为一次扫描。

持续增量以计划槽前 10 分钟为共同截止时点，用于清洗、目录查询和首次接纳过滤。清洗完成后，有符合条件的评论才写入清单。每个已完成或空的时间槽从本次结束起按间隔计划下一次。上限按领域、按清单生成时所在的当地自然日累计，同一自然日内已生成的清单计入额度。当天改时区时，当前额度窗口持续到原时区的次日零点，再启用新时区。切换后按新时区当日完整窗口计数，纳入日期重叠部分已生成的清单。模型预算继续按北京时间独立计算。暂停保留运行方式、间隔和积压，持续增量恢复时须重新开启自动提交。

开启自动提交时，若领域目录超过全量上限且召回模式不可用（§8），本次清单的评论不提交，标为 `admission_blocked`（原因 `comment_catalog_too_large`），之后定期复查。已提交但单元在任何模型调用之前以 `comment_catalog_too_large` 或 `comment_embedding_unavailable` 跳过的评论，回到清单等待重新提交；跳过的批次、请求和条目失败码保持原样。`comment_embedding_unavailable` 的复查不早于 15 分钟，也不早于运行时退避结束。召回模式是否可用同时考虑运行时退避和当日额度，二者任一不满足时评论留在 `admission_blocked`，不创建批次。暂停的自动化不复查。

开启自动提交后，原自动清单中已确认派发且结算为 `provider_network_error` 或 `provider_stream_interrupted` 的失败评论，可按原排序进入下一份合格清单一次，计入新清单所属自然日的额度。生成与提交均核对原评论自己的调用回执。成功、部分接纳、派发未知及其他失败仍按原规则处理。原清单和调用回执保留，回补创建独立调用，每笔调用各尝试一次。

清单按顺序保存评论的稳定身份和生成时的来源引用。打开清单时按稳定身份读取当前可读的来源版本。受限来源从读取结果中移除。预览重检资格和 L1，运营可补 L1 后在原清单重试预览。未授权自动提交的清单，继续使用现有预览和确认启动流程。

| 方法与路径 | 事实和动作 |
|---|---|
| `GET /automation` | 当前领域设置、下一次计划时间和历史清单。设置含 `cadence`、`intervalMinutes` 及待生效时区对应的 `quotaTimeZoneEffectiveAt`。可用 `before` 翻页。 |
| `POST /automation` | 使用命令编号和设置版本保存或暂停。可传 `cadence`（`daily` 或 `incremental`）和 `intervalMinutes`。省略时沿用当前设置。 |
| `GET /automation/selections/{selection}` | 读取当前领域的一份清单，供原有预览使用。 |

## 12. 需求定义向量与 `comment_embedding`（G4）

Mog 2026-11-30 选择根治方案（G4）：目录超过上限时不再整单元等待，而是用本机向量召回和配对。向量只用于排序和召回，"是不是同一个需求""评论支持哪个需求"仍由模型按 §2、§5 的合同判断，由本 crate 接纳。

**存储（迁移 `0252`）。** `linggan_comment_problem_definition_vector` 每个需求定义、每个固定模型版本一行：`definition_ref`、`model_revision`、`text_version`（`comment-problem-definition-text.v1`）、`text_sha256`、`vector(512)`（单位长度）。编码文本为"需求：label / 主体：actor（为空时省略）/ 目标：goal / 障碍：barrier"，不含 `context`，也不保存文本本身。只为需求定义存向量，**不为评论存向量**。定义与向量都只追加。定义来源被撤回时，向量与定义一样保留，所有读取都经 `linggan_comment_problem_withdrawn_source` 排除。

**运行时与闸门。** 编码只使用 `pi_adapter` 中固定版本的本机 WeMM-Embedding-2B（`bbd6cd4b…`，document 模式），不外发。`comment_embedding` 任务在 `0252` 中由冻结改为已接入（`comment-embedding.local-wemm.v1`），开关保持关闭、预算未配置、不绑定模型。每次编码请求前都要通过闸门：任务已接入、执行合同一致、预算已配置、未绑定供应商模型、全局 / 执行器 / 任务三层开关全部开启。闸门在一个短事务里登记 `linggan_comment_embedding_call`（用途 `definition_vector` 或 `recall_query`、领域、模型版本、文本条数和字符数，不含文本），登记后才调用运行时，调用结束写 `linggan_comment_embedding_outcome`，结果为 `ok`、`runtime_failure` 或 `rejected`。只有运行时明确以 `invalid_request` 拒绝这份输入，或输入超出本地边界时，才记为 `rejected`。其余情况都记为 `runtime_failure`，并替换运行时进程，例如进程无法启动、中途退出、超时、`runtime_failed`（含内存压力）、`invalid_embedding_output`、请求编号不符、输出无法解析或过大、向量不合格。每次请求期间，运行时进程从适配器的共享槽位取出，读到本请求编号的回答后才放回。请求被取消、超时或失败时，该进程随之被终止（`kill_on_drop`），后续请求不可能读到前一请求的回答。登记后、写结果前进程被中断时，该次调用保持已计费但没有结果，既不算成功也不算失败。不持有事务调用运行时。本机运行时没有供应商 token 计量，所以 `capped` 预算按预算日累计的编码字符数计算，AI 设置对该任务显示"每日字符上限"；超过时拒绝（`daily_budget_exhausted`），调用失败时登记不撤回。自上次成功以来连续出现 `runtime_failure` 时，运行时退避 15 分钟，逐次加倍，最长 4 小时（`linggan_comment_embedding_backoff_until()`）；退避期间不编码、不计费。`rejected` 不触发退避：补算定义向量时整批被拒，就拆成逐条重试，保留能编码的；单条仍被拒的定义追加一条 `linggan_comment_problem_definition_vector_rejection`（只存哈希）。拒绝在生效期间（晚于最近一次重试，见视图 `linggan_comment_problem_definition_vector_active_rejection`），该定义对该模型版本不再重试，也不再算作缺失，所以不会让领域一直等待；它不参与向量配对和召回。拒绝可以这样看到：维护步骤出现拒绝时打一行结构化日志 `event=comment_definition_vector_rejected`；向量配对回执和召回单元回执含本领域的 `rejectedDefinitions`。操作员用 `linggan-comment-definition-vectors --retry-rejected <原因> --apply` 为生效中的拒绝追加 `linggan_comment_problem_definition_vector_retry` 记录，下次补算时重新编码；仍被拒绝就再追加一条拒绝。两张表都只追加、不删除。向量、拒绝、重试的键都不含 `text_version`：目前只有一种定义文本，将来引入新文本版本前必须先迁移这些键。

**谁来编码。** 定义向量只由执行器的维护步骤和操作员回填计算。维护步骤每 5 秒最多一次，在工作循环之外运行：闸门开启、未退避、额度未用完时，为最早缺向量的领域补最多 64 条（两次请求）。研究单元和整理条目从不补算定义向量，缺向量时只延后（§5、§8）；研究单元只编码自己的评论文本，并在编码期间续租。

**启用条件分开。** 打开 `comment_embedding` 只启用向量维护和 T3 向量配对。T1 召回还需要一份**真实评论**的门槛记录；生产执行器随发布版本读取门槛回执，旧版的合成回执只用于回归。

**召回门槛（2026-11-30 审阅决定）。** 计划 G4 要求参考集上前 `RECALL_TOP_K` 命中率不低于 95%。`recall_reference/qualification.json` 必须带 `provenance`；以 `SYNTHETIC` 开头的记录永不放行召回。真实记录至少要有 150 条已标注评论（`REAL_EVALUATION_MIN_COMMENTS`，对应计划 §7.4 的参考集规模），样本更少时不放行。仓库内的 `reference_set.json` 是合成夹具：220 条需求定义和 177 条评论，全部由 Claude 编写并按计划 §3.4 标注，不读取任何数据库或真实评论。它在本机 WeMM 上前 25 名命中 177/177、第 1 名 162/177，只证明评估流程和记录完整，作为回归夹具保留。合成记录用哈希绑定这份夹具。所有记录都绑定模型版本、编码文本版本和 K，运行时重算命中率，任一不一致即关闭召回。

**ADHD 小批候选（2026-12-05）。** 本机参考集含 207 项当前需求及 150 条真实评论。既有评论理解 V2 的有效需求归属提供预期标签。整体前 25 项命中 145/150。独立于需求定义生成的 72 条命中 67 条，其余 78 条是定义的来源评论，命中 78 条。整体达到既定门槛，来源评论占比和历史模型标签会影响外推。该回执用于受控试跑发布审阅。合成门槛回执保存在 `synthetic_qualification.json`，继续校验原合成夹具。

**如何产生真实评估（不提交原文）。** 经 Mog 授权后，在本机把有限数量的真实评论与当时的需求定义按 `comment-recall-reference.v1` 的结构整理为私有文件，放在 Git 之外（例如本机 `artifacts/private/`），并按 §3.4 标注期望需求，`provenance` 写明来源、时间和标注者，不以 `SYNTHETIC` 开头。然后运行 `G4_RECALL_REFERENCE_IN=<私有文件> G4_RECALL_QUALIFICATION_OUT=<输出> cargo test -p linggan-intelligence --lib evaluate_recall_reference_set_with_the_local_runtime -- --ignored`。该评估只调用本机 WeMM，不连数据库，输出只含 provenance、私有文件哈希、条数和名次。只提交这份输出替换 `qualification.json`；提交即启用召回的显式决定，需按保护车道审阅。原文和私有文件不入 Git，按敏感材料规则处置。

**回填。** `linggan-comment-definition-vectors` 是操作员命令，只接受回环 PostgreSQL。默认 `--dry-run` 按领域统计缺向量的当前定义，不启动运行时、不写入。`--apply` 通过同一闸门计算，闸门关闭时拒绝，每轮最多 1024 条直到补齐；它不持有执行条目，不受条目租约限制。没有回填时，执行器维护步骤也会以每步 64 条的速度补齐。
