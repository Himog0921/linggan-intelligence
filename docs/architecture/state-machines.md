# Linggan 状态机清单（第一批 5 台）

> 状态: 权威当前
> 最后核对: 2026-11-30
> 适用范围: 采集任务、工单、AI 批次、观察目标、研究底稿这 5 个对象的"状态全集、谁能改、合法转移、写入点"；第 7 节另记三个容易读错的名字（同样只描述现状）；不覆盖第一批之外的其它状态机，不定义新规则
> 事实来源: `database/migrations/` 0005–0193 的 CHECK 约束与触发器（含被后续迁移 DROP 替换的旧定义）、`crates/evidence` 与 `crates/intelligence` 当前代码、`apps/web` 当前展示逻辑；逐条证据标在每节末尾
> 冲突时以谁为准: 数据库约束与当前代码（二者本身冲突时，数据库为准，因为它是最后一道闸）；本文只描述现状，不改变现状

## 0. 这份文档回答什么

一个"状态机"就是一件东西从开始到结束能经过的几种状态。本项目几乎所有状态都只写在数据库的 `CHECK` 里和代码的 `WHERE` 守卫里——**值域是明确的，但"什么情况允许从 A 变到 B"没有写在任何一处**，散在 2–9 个文件里。

本文对每台机器只写 5 件事：

1. 这个对象是什么（一句话）
2. 有哪几个状态（状态集合表）
3. 谁允许改（哪个命令 / 哪个后台模块）
4. 合法转移（A→B 可以，A→C 不行）
5. 写入点在哪几个文件

本文**不是**数据库设计文档（DDL 在 `database/migrations/`），**不是**新规则（不改变任何行为），**不是**一次性报告。

第 7 节单独收集三个"名字看似一个意思、实际是另一个意思"的地方。它们不是新的状态机，而是读状态时最容易踩的坑。

自动检查：`node scripts/check-state-machines.mjs` 把本文"状态集合"表与数据库约束、代码枚举逐项比对，任何一边多出或缺少一个值都会报错。检查范围与盲区见第 6 节。

## 1. 采集任务 collection_run

**是什么**：用户点一次"抓这个领域 / 这个作者"产生的任务。它有两个互不替代的轴——用户意图（`control_intent`）和系统进度（`phase`）。

### 状态集合

| 表 | 列 | 允许状态 |
| --- | --- | --- |
| collection_run | control_intent | `running`, `paused`, `stopped` |
| collection_run | phase | `discovery`, `materials`, `ended`, `blocked` |
| collection_run_order | stage | `discovery`, `detail`, `comments`, `supplement` |

### 合法转移

| 从 | 到 | 条件 | 写入点 |
| --- | --- | --- | --- |
| `running` | `paused` | 用户点暂停 | `collection_run.rs:471` `command_run` |
| `paused` | `running` | 用户点继续 | 同上 |
| `running` / `paused` | `stopped` | 用户点停止 | 同上 |
| `stopped` | 任何 | **数据库拒绝**：`stopped collection run cannot restart` | `0125_collection_single_run.sql:72-74` 触发器 |
| `discovery` | `materials` | 发现工单完成，且不是"作者预览" | `collection_run_progress.rs:92` |
| `discovery` | `ended` | 发现工单完成，且来源是 `creator_preview` | 同上 |
| `discovery` | `blocked` | 发现工单被取消 | `collection_run_progress.rs:68` |
| `materials` | `ended` | 所有作品都已收完或已放弃 | `collection_run_progress.rs:239` |
| `blocked` | 任何 | **无写入点**——`blocked` 目前是终点 | 生产 Rust 代码里写 `phase='blocked'` 仅 1 处 |

### 谁允许改

- 用户命令：`command_run`（暂停 / 继续 / 停止 / 调整篇数上限）
- 后台推进：`advance_runs` → `freeze_discovery` / `queue_materials`（`collection_run_progress.rs`）。两个驱动：API 进程里每 15 秒一次的推进循环（`collection_run_api.rs:80-99`），以及 worker 的关键词补采步骤（`apps/worker/src/keyword_details.rs:17`）。两边靠一把咨询锁互斥，同时跑也安全。
- 页面显示是**再算一遍**，不是直接读：`ended = (control_intent='stopped' OR phase='ended')`、`needs_attention = (phase='blocked' OR 任一作品有 gap_reason)`（`0125:191-192`），前端 `tasksApi.ts:61-68` 又按自己的顺序重排成中文标签。

### 写入点

`crates/evidence/src/collection_run.rs`、`crates/evidence/src/collection_run_progress.rs`（共 2 个文件）

### 已知缺口

暂停后阶段标签仍可能前进一次：`advance_runs` 的筛选条件（`collection_run_progress.rs:16`）为"`running` 且处于 discovery/materials"**或**"discovery 且发现工单已完成"，后者没有检查暂停。影响限于：暂停期间仍可能完成一次"发现→材料"的冻结（`scope_frozen_at` 会被写上）。材料阶段的后续排队有 `control_intent='running'` 守卫（`:32-36`），所以不会继续派发工作。

## 2. 工单 collection_work_order

**是什么**：授权"去做一件具体采集"的凭据。一张工单从排队到结束是一条队列状态；授权本身由"租约"承载，租约到期就失效；租约下面挂着真正要执行的任务；详情页另有一张会话表防重复导航。

这一节涉及 4 张表，它们是一层套一层的关系，不是同一层状态。

### 状态集合

| 表 | 列 | 允许状态 |
| --- | --- | --- |
| collection_work_order | queue_state | `legacy`, `queued`, `leased`, `completed`, `cancelled` |
| collection_work_order_lease | release_reason | `completed`, `partial`, `expired`, `revoked`, `station_unavailable`, `dispatch_start_failed`, `execution_locator_unavailable`, `input_blocked` |
| collection_work_order_lease_task | execution_state | `pending`, `in_progress`, `completed`, `unavailable`, `blocked`, `input_blocked` |
| collection_detail_page_session | state | `authorized`, `navigation_started`, `navigation_committed`, `delivery_pending`, `finished`, `stopped` |
| collection_detail_page_session | stop_reason | `navigation_state_unknown`, `owner_unavailable`, `page_unavailable`, `risk_stop`, `delivery_terminal`, `detail_page_url_invalid` |

租约表没有 `state` 列：它用 `released_at` 是否为空表示"还活着"，`release_reason` 表示"为什么结束"，并且数据库强制"未结束的租约一张工单最多一份"（`0010_work_order_lease.sql:33-34` 唯一索引）。`release_reason` 从 4 个值长到 8 个值；迁移 0097 加的 `input_blocked` 明确是"停"，不是"可重试的冷却"（`0097:172-173` 注释）。

### 合法转移（queue_state）

| 从 | 到 | 条件 | 写入点 |
| --- | --- | --- | --- |
| 新建 | `queued` | 工单入队 | `work_order_lease.rs` / `acquisition_chain.rs` |
| `queued` | `leased` | 某台工位领到租约 | `work_order_lease.rs:356`、`acquisition_chain.rs:2541` |
| `leased` | `queued` | 租约到期、释放或工位下线 | `dispatch.rs:1661`、`dispatch.rs:2177`、`work_order_lease.rs:639` |
| `leased` | `completed` | 任务全部完成 | `dispatch.rs:1497`、`dispatch.rs:1565`、`work_order_lease.rs:459` |
| `queued` | `cancelled` | 工单过期、任务被停止或调度失败 | `dispatch.rs:2202`、`acquisition_chain.rs:3516`、`collection_run.rs:474` |
| `leased` | `cancelled` | 租约期间的止损 | `dispatch.rs:1576`、`dispatch.rs:2222` |
| `completed` | `cancelled` | **唯一反直觉的一条**：发现"没有任何执行任务真的完成"时，把已完成降级为取消 | `dispatch.rs:1425-1428` |
| `legacy` | 任何 | 不新增，只是 0036 迁移之前历史行的默认值 | `0036_monitor_scheduling_clarity.sql:123` |

`lease_task.execution_state` 是 6 个值，不是"只有进行中和完成"：`0019` 最初写成 `IN ('pending','in_progress','completed')`，`0045` 换成 OR 等式形式并加入 `unavailable`（页面被确认不存在），`0047` 加入 `blocked`（有界重试后仍读不到页面），`0097` 加入 `input_blocked`（缺必需执行输入，从未打开过页面）。后三次都是"先 DROP 同名约束再 ADD"，所以约束名一直是 `collection_work_order_lease_task_execution_state_check`，值集在增长——只看第一次定义会得到过时的三值域。失败明细另记在 `collection_work_order_lease_task_dispatch_failure`（`0033`）。它也不是严格单向——派发失败但租约仍有效时，`in_progress` 会退回 `pending`（`dispatch.rs:1202`），前提是这条任务还没被包回执结束。

`detail_page_session.state` 是"授权→导航→交付"五步链，只有 `dispatch.rs` 一个写入点。

### 谁允许改

- 用户命令：停止采集任务（连带取消其名下排队中的工单）、撤销目标
- 后台调度：`dispatch.rs`（派发 / 回收 / 到期 / 止损）、`work_order_lease.rs`（发租约 / 释放）
- 插件回执：`acquisition_chain.rs`（领取、提交结果）

### 写入点

`queue_state` 有 7 个文件可写：`dispatch.rs`、`work_order_lease.rs`、`acquisition_chain.rs`、`collection_run.rs`、`topic_map_collection_search.rs`、`topic_map_research_collection.rs`、`apps/api/src/local_web/collection_control_surface_view.rs`（建单时直接插入状态）。另有 `collection_control.rs`、`keyword_archive_detail.rs`、`patrol_scheduler.rs` 三个文件会 `UPDATE collection_work_order` 的其它列，并把 `queue_state=...` 当条件用，但不写这一列。`detail_page_session.state` 只有 `dispatch.rs` 1 个。

### 已知缺口

`queue_state` 没有单一闸门。上面那张"合法转移"表是从各文件自己的 `WHERE queue_state=...` 守卫里反推出来的——**没有任何一层能拒绝一张表里没写的转移**。新增一条转移路径时，只要写对 `WHERE` 就能生效。下面新增的转移闸门只在这条语句同时写明了原状态和目标状态时才能拦住它。

租约释放后，名下任务的 `execution_state` **不会被收口**，这是现行合同，不是遗漏（2026-11-30 核对，库里约 3500 条）：

- `settle_work_orders_after_release`（`work_order_lease.rs`）注明"租约本身和它名下的任务都保持为不可变历史，这里只动工单的队列态"。所有释放路径（完成、`partial`、`input_blocked`、到期、工位下线、派发失败重排）都只动租约与工单；任务停在释放那一刻的最后状态。
- `unavailable`、`blocked`、`input_blocked` 本身就是终态，各自说明了原因，不属于"中间态"。
- 真正停在中间的只有 `pending`／`in_progress`。六个值里没有一个能如实表达"租约结束前没轮到它"：记成 `blocked`／`unavailable` 会把"没开始"说成"试过失败"，记成 `completed` 是制造成功。派发失败重排时工单回到 `queued`，下一份租约领的是新任务，旧任务不会再被领取（领取要求活租约）。
- 读取方一律把任务状态与 `lease.released_at` 联合判定：`content_reobservation.rs` 把"释放 + `pending`"读成 `EXPIRED_WITHOUT_RECEIPT`，并有用例钉住"释放不改写已说明原因的终态"；`collection_task_read.rs` 用 `has_live_lease` 区分"进行中"与"租约过期"。

所以按任务状态做就绪或积压视图时，必须同时要求租约未释放（`released_at IS NULL`）；只数 `execution_state IN ('pending','in_progress')` 会把历史租约算成积压。若将来要在任务层直接表达"租约结束时未执行"，需要新增状态值（迁移 + 本表 + 读取方），属于合同变更，不在既有值里挑一个代替。

### 转移闸门（自动检查）

`node scripts/check-state-machines.mjs` 除了比对状态取值，还比对"代码里写的转移"与上面那张合法转移表：

- 读到 `UPDATE collection_work_order … SET queue_state='X' … WHERE … queue_state='Y'` 时，`Y→X` 必须在上面登记过；`WHERE` 写成 `queue_state IN ('Y','Z')` 时逐个检查。没登记就报错。
- 语句没有写明原状态（`WHERE` 里没有 `queue_state='…'`）也报错：这种写入本身就绕过了闸门，要么补上原状态，要么登记。
- 目标状态由参数给出（`SET queue_state=$2`）时静态判不出值，必须登记在下面这张表；条数要和代码里实际出现的条数一致，新增或删除都会报错（防止登记过时）。

| 文件 | 目标 | 条数 | 说明 |
| --- | --- | --- | --- |
| `crates/evidence/src/work_order_lease.rs` | `$2` | 1 | 空任务列表的两条出路：`leased→completed` 与 `leased→cancelled`（`work_order_lease.rs:289-300`），两条都已在上表登记 |

挡不住的情况：`INSERT` 建单（按列位置对表不可靠）、转移发生的时机（原状态写对了但时机不对，静态看不出来）、以及用 `format!` 拼出来的语句（目前没有这种写法；一旦出现，脚本会以"无法识别"报错而不是放过）。

## 3. AI 批次 linggan_ai_batch / item

**是什么**：一批 AI 调用任务（默认 50 条一轮），由执行器从队列里领取、调用供应商、回写结果。这是全库约束最严的一台机器。

### 状态集合

| 表 | 列 | 允许状态 |
| --- | --- | --- |
| linggan_ai_batch_control | state | `open`, `completed`, `cancelled`, `failed` |
| linggan_ai_batch_item_control | state | `pending`, `running`, `succeeded`, `failed`, `skipped`, `cancelled` |
| linggan_ai_executor_instance | state | `running`, `draining`, `drained`, `lost` |

### 合法转移（item）

| 从 | 到 | 条件 | 写入点 |
| --- | --- | --- | --- |
| `pending` | `running` | 执行器原子领取，租约 30 秒 | `executor/queue.rs:105` |
| `running` | `succeeded` | 供应商返回可用结果 | 各执行分支（见下方写入点） |
| `running` | `failed` | 供应商明确失败；或租约过期且**已经调用过**（记 `ai_dispatch_unknown`） | `executor/queue.rs:143` |
| `running` | `pending` | 租约过期但**从未调用过**供应商 | 同上 |
| `pending` | `cancelled` / `skipped` | 批次取消；且必须从未调用过（`attempt_count=0`） | `executor/queue.rs:73` |
| 任何 | 任何 | 数据库拒绝 11 类非法组合，例如"`running` 必须有租约"、"`succeeded` 必须有输出"、"`skipped` 必须 `attempt_count=0`" | `0135_ai_gen1_batch.sql:56-66` |

批次自身的 `state` 不是写出来的，是**触发器算出来的**：`round_no*50>=total` 就 `completed`（`0137_ai_gen1_round.sql:67`）。另有熔断：失败率超过 30% 记 `failure_ratio`，连续 2 轮无可用输出记 `no_usable_output`（`:45-58`），并拒绝在还有条目 `pending`/`running` 时关闭批次（`:85-94`）。

### 谁允许改

只有 AI 执行器（`ai-executor` 常驻进程）。用户侧能做的只有"取消批次"，最终也由执行器写。

### 写入点

`linggan_ai_batch_control` 1 个文件（`batch_store.rs`）；`linggan_ai_batch_item_control` 8 个文件（`batch_store.rs`、`executor/queue.rs`、`writing.rs`、`probe.rs`、`ocr_recognition.rs`、`receipt.rs`、`service/work_comparison.rs`、`service/research_call.rs`）。

### 已知缺口

- **`state='lost'` 名字误导**：执行器"还活着没有"的判定靠心跳（30 秒内）+ 数据库锁，不看这个列（`0139_ai_gen1_executor.sql:33-45`）。`lost` 只在"新执行器接管时"给上一任贴上，是历史标记，不能当"死活"读。
- **`failed` + `ai_dispatch_unknown` 不等于"确定失败"**：它表示"发过请求但不知道对方有没有执行"，重试可能重复调用、重复计费。这一条只写在代码注释里（`executor/queue.rs:143` 附近），没有进入任何约束。

## 4. 观察目标 collection_observation_target

**是什么**：一个要长期盯住的对象（作者 / 关键词 / 领域）。它有一套**明确设计过**的状态机：当前状态是一行摘要，每一步变化另存一条转移记录。

### 状态集合

| 表 | 列 | 允许状态 |
| --- | --- | --- |
| collection_observation_target | lifecycle_state | `pending_decision`, `archiving`, `archived`, `monitoring`, `paused`, `dismissed` |

### 合法转移

| 从 | 到 | 条件 | 写入点 |
| --- | --- | --- | --- |
| `pending_decision` | `archiving` | 用户决定建档 | `acquisition_chain.rs:2736` |
| `pending_decision` | `dismissed` | 用户忽略 | `collection_target.rs:1153` |
| `archiving` | `archived` | 建档完成 | `work_order_lease.rs:521` |
| `archiving` | `monitoring` | 建档转监控 | 同上 |
| `monitoring` | `paused` | 全域暂停 | `patrol_scheduler.rs:591`、`:666` |
| `paused` | `monitoring` | 恢复监控 | `patrol_scheduler.rs:579`、`:649` |
| `monitoring` | `dismissed` | 用户忽略 | `collection_target.rs:1153` |

### 谁允许改

- 用户命令：`transition_target`（`collection_target.rs:762`）、建档 / 忽略入口、监控规则命令（`collection_control.rs:1987`）
- 后台：巡查调度器自动暂停/恢复（`patrol_scheduler.rs`）、建档完成回写（`work_order_lease.rs`）

### 写入点

5 个文件：`collection_target.rs`、`acquisition_chain.rs`、`work_order_lease.rs`、`patrol_scheduler.rs`、`collection_control.rs`。

### 已知缺口

- **没有一层校验 `from → to`**：数据库只约束了"值合法"（严格说，转移表自己的 `from_state` / `to_state` 连值域约束都没有），没有约束"这一步转移合法"。上表是从代码里反推的，不是被强制的。
- **转移日志可追加、可整目标删除，但不能改写**：`0195_observation_transition_immutable.sql` 起，对该表的 `UPDATE` 会被数据库拒绝。`DELETE` 仍然允许，因为产品删除整条观察目标时会连带删除它的历史（`collection_target.rs:1147`，从叶子往根删）。`0005` 注释里"只追加"的措辞也因此不再准确：准确说法是"只能追加，或随目标整体删除"。

## 5. 研究底稿 linggan_material_unit / reading

**是什么**：一篇作品的可读材料（正文、图片、音频、视频帧）以及由它生成的标准化底稿。它同时存在**两套"这一列能不能用"的说法**，这是本文最需要记住的一条。

### 状态集合

| 表 | 列 | 允许状态 |
| --- | --- | --- |
| linggan_material_unit | source_state | `present`, `known_empty`, `not_acquired`, `not_applicable`, `restricted` |
| linggan_material_unit | adoption | `automatic`, `human_adopted`, `human_edited` |
| linggan_material_unit | verification | `unchecked`, `verified` |
| linggan_material_reading | publication | `automatic`, `human_edit` |
| linggan_material_reading_selection | event | `initialization`, `automatic`, `adopt`, `edit`, `keep`, `source_changed` |

代码里还有两套不在数据库里的值域：

| 代码 | 枚举 | 允许状态 |
| --- | --- | --- |
| crates/evidence/src/dossier_input.rs | ColumnState | `available`, `not_provided`, `not_acquired`, `waiting`, `known_empty`, `terminal_failure`, `restricted`, `not_adopted`, `not_connected`, `needs_relayer`, `invalid_source` |

第二套是底稿读取页的"整篇就绪"口径，**7 个值来自 `research_dossier/coverage.rs:47-63`，未纳入自动检查，需人工核对**：`not_applicable`、`restricted`、`known_empty`、`not_acquired`、`available`、`partial`、`not_processed`。

两套口径的关系：`ColumnState` 有 11 个值，但**只有 3 个**会挡住整篇就绪（`waiting` / `restricted` / `not_acquired`，`dossier_input/read.rs:70-97`）。其余 8 个（含 `terminal_failure`、`invalid_source`）不挡。这是 2026-10-25 设计审查后**有意为之**的决定：部分列不可用不应该抹掉已有的合格内容，`ready` 只等于"没有未就绪理由"（`dossier_input/identity.rs:12-14`）。

### 合法转移

| 对象 | 变化 | 条件 | 写入点 |
| --- | --- | --- | --- |
| material_unit | `source_state` 改变 | 来源版本变化（重新采集 / 来源失效） | `material_reading.rs:173`，与 `source_version` 同一条语句写入 |
| material_reading | 新增一条读法 | **只插入，不更新**：同一材料可以有多份读法，由"采用"选择哪一份 | `material_reading/write.rs:164`、`material_reading/review.rs:250` |
| reading_selection | 6 种事件 | 初始化 / 自动 / 采用 / 编辑 / 保留 / 来源变化 | `0146_research_dossier_v2.sql` |

### 谁允许改

- 自动流程：材料入库、AI 识别、自动读法生成
- 用户：采用（adopt）/ 编辑（edit）/ 保留（keep）三种人工动作

### 写入点

`crates/evidence/src/material_reading.rs`、`material_reading/write.rs`、`material_reading/review.rs`（unit 1 个文件，reading 2 个文件）。

### 已知缺口

两套口径并存：`ColumnState`（11 值，描述"这一列"）和 coverage（7 值，描述"这一类来源"），页面在不同区域各用一套。二者不冲突，但同一个"没有"在不同地方叫不同名字。

另一个实例：`publication` 在 0146 建表时有 3 个值（含 `candidate`），0168 迁移把它收窄成 2 个值。0168 的整体注释说明这是一次"一份现行读法 + 可选人工编辑"的模型调整，但没有单独记录"`candidate` 这个状态消失了"——如果只看页面或接口，不会知道它已经不在了。这正是本文第 6 节自动检查要盯住的那类漂移。

## 6. 自动检查做什么、不做什么

检查脚本：`node scripts/check-state-machines.mjs`（可用 `--list` 打印它认到的全部条目）。

**做**：

1. 本文每张"状态集合"表 ↔ 数据库 `CHECK` 的实际值集，逐项比对（多一个、少一个都报错）。两种写法都认：`col IN (...)` 与 `col = ANY (ARRAY[...])`，以及"状态机式"的 `(col = 'a' AND …) OR (col = 'b' AND …)`——后者是 `0045`/`0047`/`0097` 改 `execution_state` 时用的写法，只认 `IN` 会得到过时的三值域。
2. 后一次迁移改了同一列时，判据跟着迁移的写法走：`DROP`（含 `DROP CONSTRAINT %I` 循环这种动态写法）之后有可读新定义，就取新定义；只 ADD 了一个更宽的值集而没 DROP 旧约束，报"实际生效的是两者交集"；DROP 之后没有可读新定义，报"无法验证"。
3. "代码"表 ↔ Rust 枚举的实际变体，逐项比对。
4. 扫描生产 Rust 代码里"更新本文所列数据表"的 SQL，凡在 `SET` 或条件里用等号写出、比较了不属于本文该列状态集合的字面量，报错。按表归属，不会把别的表的同名列混进来；字符串按词法切分（跳过注释、字符字面量、裸字符串），不会因为某行里的一个引号而漏掉后面的语句。
5. 工单的 `UPDATE … SET queue_state='X' … WHERE … queue_state='Y'` 必须与第 2 节的合法转移表一致；目标为参数（`$2`）的写入按第 2 节的登记表核对条数（见"转移闸门"）。

**不做**（刻意不做，因为静态看不出来，硬做只会产生误报）：

- 不检查"合法转移"的**时机**：原状态和目标状态都写对了，但这次转移该不该在此时发生，需要运行期信息，静态扫描给不出可信结论。第 5 条只核对"这一对是否登记过"。
- 不覆盖本文五节之外的其它状态机（媒体作业、评论研究、主题图谱、运维发布等）。
- 不检查 coverage 的 7 值口径（第 5 节已标注人工核对）。
- 不检查绑定参数（`$2` 之类）里的状态值——这类值最终仍会被数据库 `CHECK` 拒绝，风险由数据库兜底。工单的这类写入例外：第 5 条要求它按条数登记，因为工单 `queue_state` 的取值集合里每一对都要在转移表里找得到。
- 不检查 `INSERT … VALUES ('x')` 与 `CASE … THEN 'x'` 里的状态值：前者要按列位置对表，后者无法判断是不是在写状态列，硬做只会产生误报。
- 只用一个等式表达的值域（`CHECK (col = 'x')`）不当成完整值集：它可能是更宽条件的一支。这种列若被登记进本文，脚本会以"找不到 CHECK"报错，而不是猜。

**验证方法**：在任意一处写一个假状态，运行脚本必须变红。已实测五类漂移各自变红、还原后变绿：迁移新增值（`9999` 临时迁移加 `'stuck'`）、代码字面量写错（`queue_state='complet'`）、文档多写值（`'ghost'`）、枚举新增变体（`GhostState`）、代码写了一条未登记的转移（`leased→legacy`）。`scripts/check-state-machines.test.mjs` 里另有 27 条针对解析边界的用例（单值收窄、`ANY(ARRAY)`、动态 DROP、无 DROP 的放宽、同一条语句里 DROP+ADD、带载荷的枚举变体、注释里的引号、`IN` 列表的原状态、参数目标的登记与条数）。

## 7. 三个容易读错的名字

这一节不是新的状态机，而是三处"名字像一件事、实际是另一件事"的地方。读代码、看接口返回、数统计时先对照这里，可以省掉一次误判。

### 7.1 AI 执行器的 `state = 'lost'` 不是"它挂了"

- 写入只有一处：新执行器接管时，把上一任从 `running`/`draining` 改成 `lost`（`crates/intelligence/src/ai_foundation/executor.rs:167`）。
- "谁算当前的主人"不看 `state`：`0139_ai_gen1_executor.sql` 的 `linggan_ai_executor_is_owner` 同时要求 `state='running'`、心跳在 30 秒内、持有会话锁。心跳停了的 `running` 行同样不是主人。
- 所以：`lost` 只说明"它被接管过"，是历史标记；反过来，看到 `running` 也不能当成活着。判断存活只看心跳和锁。

### 7.2 任务接口里的 `queue_state` 不是工单的 `queue_state`

- 读取模型写的是 `lease_task.execution_state AS queue_state`（`crates/evidence/src/collection_task_read.rs:275`），同一文件的 `:107` 与 `:119` 用这个别名算"进行中 / 租约过期"。
- 这个字段的值域是租约任务的六个值（`pending`、`in_progress`、`completed`、`unavailable`、`blocked`、`input_blocked`），**不是**工单的五个值（`legacy`、`queued`、`leased`、`completed`、`cancelled`）。
- 两个字段同名、值域不同，不能互相比较，也不能拿一处的取值去套另一处的转移规则。

### 7.3 三层各有一个 `completed`，只有最里层代表"这件活干完了"

| 层 | 字段 | 写 `completed` 的实际含义 |
| --- | --- | --- |
| 工单 | `collection_work_order.queue_state` | "这一轮派发结束了"，**不一定全成**。三个写入点都写它：全部任务完成时（`crates/evidence/src/work_order_lease.rs:459`）、租约记为 `partial` 时（`crates/evidence/src/dispatch.rs:1497`）、租约记为 `input_blocked` 但有任务完成过时（`dispatch.rs:1565`）。此外在"没有任何任务被接收"的收尾里，它还可以被从 `completed` 降级为 `cancelled`（`dispatch.rs:1425-1428`）。 |
| 租约 | `collection_work_order_lease.release_reason` | "所有任务都是完成态"，区别于 `partial`（有任务缺输入/不可用）、`input_blocked`、`expired`（`work_order_lease.rs:445-457`、`dispatch.rs:1489-1495`、`dispatch.rs:1555-1562`）。 |
| 租约任务 | `collection_work_order_lease_task.execution_state` | 这一件活真的做完了（`work_order_lease.rs:409`）。 |

三层同名不同义，统计"完成了多少"时选错一层，得到的数字就不同：按工单数会混入 `partial`/`input_blocked` 收尾的轮次，按租约数只算整轮全成，按租约任务数才是逐件的口径。写任何"完成率"之前先明确用的是哪一层。

## 8. 洞察研究版本与用途

| 表 | 列 | 允许状态 |
| --- | --- | --- |
| insights_research_policy_revision | purpose | `operating`, `expression`, `disabled` |
| insights_research_source_version | kind | `title`, `body`, `image`, `comment`, `transcript` |
| insights_research_object | kind | `block`, `task`, `material`, `proposal`, `judgment` |
| insights_research_revision | state | `not_run`, `queued`, `running`, `waiting`, `ready`, `partial`, `no_signal`, `failed`, `stale`, `unavailable` |
| insights_research_revision | origin | `imported`, `computed`, `reviewed`, `fixture` |
| insights_research_dependency | role | `support`, `limit`, `counter`, `context`, `expression` |
| insights_research_brief_item | slot | `conclusion`, `construction`, `readers`, `expression`, `task`, `judgment` |
| insights_research_fulfillment | basis | `existing`, `shared`, `produced` |

用途与研究版本只追加，登记与执行分层。未配置用途时不创建默认行，模型派发开关保持关闭。`not_run` 可从缺少记录投影，`queued`、`running` 留给有真实执行依据的后续流程。

领域层校验直接前版，统一写入新版本、逐片段依赖、当前指针及审计。依赖组内前提全部成立才可使用该组。撤证时优先停用失效的组，保留独立充分的组。只剩有效部分时状态为 `partial`，全部失效时进入 `stale`。恢复来源须经复核，历史版本保持原样。

## 9. 洞察增量研究与履约

| 表 | 列 | 允许状态 |
| --- | --- | --- |
| insights_research_request | status | `pending`, `cancelled`, `blocked`, `fulfilled` |
| insights_research_change | state | `received`, `applied`, `retry`, `blocked` |
| insights_research_need | lane | `A`, `B` |
| insights_research_need | state | `pending`, `reused`, `joined`, `queued`, `waiting`, `blocked`, `handed_off`, `running`, `available`, `partial`, `failed`, `superseded`, `cancelled` |

- 成员登记仅从 pending 进入终态。本人撤回为 cancelled，权限或用途已不允许为 blocked。所有必需问题均有当前可读证据时才转 fulfilled。即使撤证也保留当时的完成事实。历史登记和启用前登记只预览。
- change 由原事务登记。领取时暂记 retry 并设下次可领取时间。完成规划后记 applied，表示本次变化已处理。缺前置条件可等待重试，范围不再允许则 blocked。重新开启需要复核策略、来源和成员权限。
- A 代表作品问题。已有有效结果走 reused，实际在途关联走 joined，有正式执行依据才显示 queued 或 running。缺材料、预算或调度许可保留 waiting。失败和部分交付独立记录，保留有效同级结果。
- B 按发言和必要语境建目标，handed_off 只表示待后批接收。已有理解结果仍需复核原句和归属。旧依据被新版本取代记 superseded，无剩余消费者且尚未发送记 cancelled。
- 0302 只支持明确启用域的非付费接收。实际模型调用依旧由原供应任务执行。真实用量按 invocation_ref 查有效预算视图，保留迟到回执、未知金额和失败记录。先按原任务核对，再按成员与区块查受益关系。

## 10. 评论研究单元与独立发言

| 表 | 列 | 允许状态 |
| --- | --- | --- |
| insights_comment_b_unit | origin | `legacy`, `synthetic`, `pending`, `codex_session`, `production` |
| insights_comment_b_unit | stage | `comment`, `discovery` |
| insights_comment_b_unit | state | `planned`, `running`, `succeeded`, `partial`, `failed`, `dispatch_unknown` |
| insights_comment_b_unit_target | state | `planned`, `running`, `accepted`, `needs_context`, `failed`, `dispatch_unknown`, `withheld` |

已计划不代表已派发。一个单元内独立验收每个目标，已接收的结果不因同包失败而重试。生产处理统计区分带原调用引用的复用结果和已验收的 Codex 会话结果。缺语境等待新证据，派发未知保留待核。发现任务单独记录，不自动升格为行业判断。

P16 本机导入使用 `insights_p16_comments`，仅处理启用只读研究且禁止派发的经营域中四个指定档案的待理解评论。用 `--export` 导出当前证据和确认过的语境，用 `--check <文件>` 在回滚事务中验证，校验通过后用 `--commit <文件>` 登记。每条记录先复核当前观察、唯一原文片段及其上下文，再生成逐条结果和可核查材料。会话来源保存模型名称和批次文件摘要，材料账本来源记为 `computed`，供应任务、模型调用和用量引用为空。当前观察上的相同结果重复提交会复用已有条目。

## 11. 选题、个人组合与经营判断

| 表 | 列 | 允许状态 |
| --- | --- | --- |
| insights_topic_feedback | kind | `misassigned`, `mixed_people`, `not_transferable` |
| insights_review_observation | role | `support`, `limit`, `counter`, `context` |
| insights_review_decision | action | `keep`, `amend`, `withdraw`, `pending` |

- 选题以经营域和经确认的读者、场景、决定、回答范围归并。当前有效证据满足多作品验证或单篇高讨论任一路径可从候选升为正式，两路均不满足则退回候选。归档保留身份，复评时重新核对来源。表达参照无需求票。
- 个人组合以成员和选题为键，只在本人明确保存后追加版本。共享写案更新不会替换已选内容。撤证后按位置重验，仍有独立证据的片段保留。登记缺项只产生或复用研究意向。
- 判断提议保留最初的条件、样本、竞争解释、区分信号、观察截止时间和下次复核条件。新增材料供比对，不自动修正结论。维持和修正写入已审判断，撤回停用判断，继续观察只记录裁定。来源失效时停用相关表述，保留仍有权查看的修订历史。

## 12. 洞察研究自动派发与原作归题

| 表 | 列 | 允许状态 |
| --- | --- | --- |
| insights_research_dispatch_receipt | state | `returned`, `failed`, `dispatch_unknown`, `withheld` |
| insights_research_work_task_check | state | `waiting`, `published`, `partial`, `no_new`, `held`, `failed`, `withheld` |

- 0310 不改变 0301 的只读开关。独立审批限定经营域、当前策略修订、作品范围、新增数量、有效期、任务绑定与预算。关闭或过期后停止新派发，已发生调用仍计入原账。
- 巡检只安排工作并接收回执。AI 执行器负责实际调用。生产评论单元使用 production 来源。每个目标分别核实证据、归属和权限后才能发布。未知派发不得自动当成未调用。
- 原作按任务记录未满足、已发布、部分、无新增、暂缓、失败或隔离。发布候选后仍需独立核实读者支持，原作不会成为读者票。评论研究无需等待原作成题。
