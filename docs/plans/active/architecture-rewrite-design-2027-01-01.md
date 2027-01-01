# 下一轮架构重写设计方案（Phase 5 – Phase 8）

> 状态: 活跃计划
> 最后核对: 2027-01-01
> 适用范围: Phase 1–4 产品减法完成后的核心模块架构重写与彻底单轨收口（采集调度内核、API 薄层化、运营台与创作彻底单轨、前端语料与样式系统收敛）
> 事实来源: 当前分支 `ecf964dc`（Phase 1–4 实测代码树）、`scripts/check-crate-architecture.mjs`、`scripts/clippy-baseline.json` 与 `database/migrations/0320..0322`
> 冲突时以谁为准: 以用户在本 PR 中的评审批注、执行时主干代码事实及实测回归结果为准。本方案合入或评审通过前，不启动任何本方案内的代码修改。

---

## 1. 背景与现状基线（Phase 1–4 完成后的真实版图）

Phase 1–4 已在无双轨残留的前提下完成第一轮产品减法与测试底座重写：

- **净删代码**：`origin/main (51470f53)..HEAD (ecf964dc)` 累计 `447 files changed, +2,589 / -74,727`（净减 **-72,138 LOC**，净删 **246 个文件**）。
- **数据库瘦身**：通过 append-only、无 `CASCADE` 迁移 `0320..0322` 共清理 **75 张退役表**（`creator_research` 4 张 + 旧 `content_workbench` 20 张 + 旧 `topics/operating_direction` 51 张）以及 `0307` 挂在核心表上的全部 `lgi_topic_map_mark_v1` 写入触发器，当前库剩余 **343 张活跃表**。
- **工程编译提速**：Rust 集成测试 binary 从 **92 → 7**，增量重编提速 **7.26×**（`64.95s -> 8.94s`），Workspace Clippy 降至 **180 条**（0 regressions）。

### 1.1 当前实测代码分布（已跟踪代码文件，不含 `docs/` 与 `references/`）

| 区域 | 代码行数（LOC） | 文件数 | 架构状态判定 |
| --- | ---: | ---: | --- |
| `crates/intelligence` | 123,683 | 483 | `insights` (33.8K)、`ai_foundation` (15.7K) 健康；`ops_ledger` (11.3K)、`content_workbench*` (5.2K)、`ops_content_lens` (4.1K) 含历史包袱 |
| `apps/web` | 117,145 | 865 | `corpus/evidence` (20.4K/163文件)、`ops` (13.3K)、遗留 `pages/workbench/` (6.6K/50文件) 与超大 CSS 模块是主要复杂度来源 |
| `crates/evidence` | 94,320 | 183 | 4 大核心单文件巨石合计 **12,617 LOC**；`collection_user_order` 仍存 `legacy` 双轨视图分支 |
| `plugins` | 66,330 | 297 | 独立浏览器插件（含 `releases/` 历史 zip 制品）；默认不纳入核心后端重写，仅评估制品清理 |
| `apps/api` | 46,587 | 121 | `local_web.rs` 单文件 **3,569 LOC**；19 个生产文件含 **96 处直连 `sqlx::query*`** |
| `database/migrations` | 26,703 | 319 | append-only 不可变历史账本（严禁修改历史文件） |
| `scripts` / `apps/worker` / `apps/cli` / `crates/contracts` / 其他 | 36,380 | 225 | 仅随核心域清理联动瘦身（如 `ops_history_import.rs`） |
| **合计（含插件与迁移）** | **511,148** | **2,493** | **核心应用代码（不含插件与迁移）：~418K LOC** |

### 1.2 实测定位的 4 大核心架构债

1. **采集/调度内核巨石 + 双轨视图**：`collection_control.rs` (4,034L)、`acquisition_chain.rs` (3,760L)、`dispatch.rs` (2,894L)、`work_order_lease.rs` (1,929L) 合计 **12,617 LOC** 耦合在 4 个单文件中；同时 `collection_user_order` 视图仍保留 `UNION ALL legacy` 分支，每次查询/聚合都需跨两套路径拼接。
2. **API 适配层越界与巨石入口**：`apps/api/src/local_web.rs` 高达 **3,569 LOC**，把路由装配、媒体分片上传、站点签入、采集目标表单、关键词归档混在同一文件；全 `apps/api/src/` 仍有 **19 个生产文件、96 处直连 `sqlx::query*`**（`API_DIRECT_SQL_BASELINE`），导致权限、业务不变量与 HTTP 适配层缠绕。
3. **运营台（`ops`）历史导入残留 + `/ops/creation` 遗留桥接未彻底单轨**：
   - `/ops/io` 页面已废弃重定向，但后端与 worker 仍保留整套一次性历史导入与对账管道（`import_{plan,diff,store,batch}.rs`、`export_rows.rs`、`plan_rows.rs`、`dedupe.rs`、`reconciliation.rs`、`ops_history_import.rs`）；前端 `LedgerPage.tsx` (1,266L) 用 40+ 个 `kind ===` 条件分支塞进 3 类台账，`Ops.module.css` 膨胀至 **2,173 LOC**。
   - Phase 3 退役了旧工作台 20 张表后，V13 `WritingPage` / `WritingAssetsPage` 与 `ops/PublicationDetail.tsx` 仍反向依赖 `apps/web/src/pages/workbench/`（**6,623 LOC / 50 文件**，含 `workbenchModel.ts` 1,040L）以及后端 `crates/intelligence/src/content_workbench*`（**5,239 LOC / 13 文件**），名义上仍存在 `workbench` / `writing` 两套目录心智。
4. **前端语料域与样式层过度碎片化 / 膨胀**：`pages/corpus/evidence/` **20,372 LOC 分散在 163 个文件**（大量 `<35L` 微文件 + 20 份独立 `.module.css`）；`CollectionSurface.module.css` (2,141L)、`CreatorDrawer.module.css` (994L)、`CreatorsPage.module.css` (968L)、`WritingEditor.tsx` (1,006L) 存在大量重复布局与状态样板。

---

## 2. 架构重写原则与硬约束

1. **严格单轨制**：绝不引入新的兼容桥接层或长期 V1/V2 并存开关；每完成一个阶段即删除旧路径与对应测试债。
2. **领域真实性红线不变（遵循 `AGENTS.md`）**：
   - 保持未知态（`unknown` / `NULL`）不被压平为 `0`、`false`、`[]` 或 `100%`；
   - 保持批次各层结果与证据 append-only 语义，不压缩为有损 `ok: bool`；
   - 前端保持中文优先交互、`formatting.ts` 边界工具和 `--lgi-*` LIDS Token 规范。
3. **结构重构与行为变更解耦**：同一模块先做「零行为变更的结构拆分 + 全量现有测试等价通过」，再做「双轨统一 / 数据库迁移 / 死代码退场」，确保每次 diff 可读、可独立回滚。
4. **棘轮只紧不松**：每完成一个阶段，同步收紧 `scripts/check-crate-architecture.mjs`（如 `API_DIRECT_SQL_BASELINE`）、`scripts/clippy-baseline.json` 与 `docs/architecture/state-machines.md`，防止新债回流。
5. **实证验收**：所有性能收益（查询耗时、页面加载/包体、编译时间）必须提供重构前后的同条件实测数据，禁止用「编译通过」替代实库行为证明。

---

## 3. 分阶段架构重写蓝图（Phase 5 → Phase 8）

```mermaid
flowchart LR
    P5["Phase 5: 采集/调度内核重写 + collection_user_order 单轨化"]
    P6["Phase 6: apps/api 薄层化 + 直连 SQL 棘轮清零"]
    P7["Phase 7: ops 瘦身 + /ops/creation 彻底单轨化"]
    P8["Phase 8: 前端语料/样式收敛 + Clippy 清债"]

    P5 --> P6 --> P7 --> P8
```

---

### Phase 5：采集/调度内核重写与 `collection_user_order` 单轨化

**目标**：拆解 `crates/evidence` 4 大单文件巨石（12,617 LOC → 职责内聚的模块目录），消除重复 SQL 与参数排列包装，并终结 `collection_user_order` 的 `legacy` 双轨视图。

#### Step 5A：零行为变更的模块化重构（4 巨石 → 14 个高内聚模块）

| 原巨石文件（现行行数） | 目标目录与模块拆分 | 核心重写动作 |
| --- | --- | --- |
| [acquisition_chain.rs](../../../crates/evidence/src/acquisition_chain.rs) (`3,760L`) | `acquisition_chain/` → `admit.rs`、`capacity_merge.rs`、`ops_publication.rs`、`progressive.rs`、`queries.rs` | 提炼统一 `AdmitCommand` + `admit_in_tx`，合并多套参数排列包装与 `ops_publication` 中重复的 `INSERT INTO collection_work_order` 逻辑；核实并清理 0 调用方包装函数。 |
| [collection_control.rs](../../../crates/evidence/src/collection_control.rs) (`4,034L`) | `collection_control/` → `credentials.rs`、`station_capacity.rs`、`monitor_rules.rs`、`manual_observe.rs`、`baseline.rs` | 统一 3 套重复站点容量校验；将 `apply_manual_observe_command`（当前由同文件 `L1863` 调用）与规则状态机边界清晰隔离，消除超长事务函数。 |
| [dispatch.rs](../../../crates/evidence/src/dispatch.rs) (`2,894L`) | `dispatch/` → `scheduler.rs`、`page_session.rs`、`risk.rs`、`failure_requeue.rs` | 合并 3 套失败落库与重排路径；把翻页会话状态机与风控暂停判定从调度主循环剥离。 |
| [work_order_lease.rs](../../../crates/evidence/src/work_order_lease.rs) (`1,929L`) | `work_order_lease/` → `lifecycle.rs`、`task_expansion.rs`、`queries.rs` | 分离租约状态迁移（claim/renew/expire/complete）与任务展开逻辑。 |

#### Step 5B：`collection_user_order` 视图单轨化（需实库回填迁移 `0323`）

- **现状核实**：`collection_user_order`（见 [0317_optimize_collection_summary_views.sql](../../../database/migrations/0317_optimize_collection_summary_views.sql) 与 [0318_fix_collection_user_order_dedup.sql](../../../database/migrations/0318_fix_collection_user_order_dedup.sql)）存在 `UNION ALL legacy` 分支，因为巡检调度、渐进深采、运营发布同步、作品重观察等写入路径创建 `collection_work_order` 时未统一签发 `collection_run` + `collection_run_order`。
- **目标架构**：
  1. 在 `acquisition_chain/admit.rs` 的唯一工单受理入口中，所有来源工单统一绑定轻量 `collection_run` + `collection_run_order` 记录（按来源类型标注 `run_kind`，不改变用户可见语义）；
  2. 新增迁移 `0323_unify_collection_user_order.sql`（无 `CASCADE`）：一次性为历史遗留无 `collection_run_order` 映射的工单补齐归属记录，并 `CREATE OR REPLACE VIEW collection_user_order / collection_user_summary / collection_user_package`，彻底移除 `UNION ALL legacy` 分支。
- **验收门禁**：
  - `cargo test -p linggan-evidence --offline --locked` + 全量采集 PG 集成测试（`collection_dispatch_sequence_postgres`、`collection_control_postgres`、`collection_single_run_postgres`、`content_reobservation_postgres`、`keyword_archive_postgres`）；
  - 同数据集下对比重构前后 `collection_user_summary` / `collection_user_order` 的 `EXPLAIN (ANALYZE, BUFFERS)` 逻辑读块与耗时，以及结果集 100% 逐行等价。

---

### Phase 6：`apps/api` 薄路由化与直连 SQL 棘轮清零

**目标**：彻底解决 `apps/api/src/local_web.rs`（3,569L）单文件膨胀和业务 SQL 泄漏到 HTTP 适配层的问题，把 `API_DIRECT_SQL_BASELINE` 从 **19 文件 / 96 处**压到 **0**。

#### 6.1 拆解 `apps/api/src/local_web.rs`（`3,569L` → `<400L` 纯路由装配）

按现有函数职责边界，拆为 6 个薄 HTTP 适配文件（仅负责鉴权提取、参数校验、错误码映射与 JSON/Redirect 响应）：

| 新模块 | 承载的原 `local_web.rs` 职责 |
| --- | --- |
| `local_web/router.rs` | `LocalWebState`、中间件装配与 `Router` 挂载（入口主文件 `<400L`） |
| `local_web/station_api.rs` | `station_register` / `claim_window` / `check_in` / `claim`、`collection_issue_lease` |
| `local_web/ingress_api.rs` | `discovery_ingress`、手动/生产者任务创建、`start_*_attempt`、`submit_*_package` |
| `local_web/media_upload_api.rs` | `claim_media_acquisition`、`start/append/finalize_media_upload`、下载失败上报与会话守卫 |
| `local_web/collection_targets_form_api.rs` | `collection_target_create` / `rule_command` / `assign_domain` / `patrol_toggle` / `delete` / `retire_materials` |
| `local_web/keyword_archive_api.rs` | `read_keyword_archive`、`request_keyword_deep_archive`、`collection_archive_request` / `deepening` |

#### 6.2 清零 `API_DIRECT_SQL_BASELINE`（96 处 → 0 处）

- 将 [check-crate-architecture.mjs](../../../scripts/check-crate-architecture.mjs#L72-L93) 中登记的 19 个 API 生产文件里的 `sqlx::query*` 按领域归属全部下沉：
  - **采集/达人/证据/媒体类（58 处）** → 下沉至 `crates/evidence`（覆盖 `local_web.rs`、`browser_station*`、`collection_*`、`creators.rs`、`material_projection.rs`、`research_dossier.rs`）；
  - **运营/笔记任务/成员创作类（38 处）** → 下沉至 `crates/intelligence`（覆盖 `ops_api.rs`、`ops_sync_api.rs`、`note_jobs*`、`creation_members.rs`）。
- 同步将 `scripts/check-crate-architecture.mjs` 中 `API_DIRECT_SQL_BASELINE` 清零（任何新加入 `apps/api/src/` 的生产代码直连 SQL 将直接被 CI 拦截）。

#### 6.3 统一 API 测试脚手架

- 在 `apps/api/src/local_web/test_harness.rs` 抽取统一 `TestApp`（登录会话 cookie、JSON 请求/断言、状态码检查），逐步收敛 `ops_native_api_tests.rs` (4,249L)、`creator_preview_proof_tests.rs` (1,545L)、`ops_auth_tests.rs` (1,473L)、`tests.rs` (1,404L) 的重复样板。
- **验收门禁**：全部 HTTP 路由路径、状态码、错误码、响应 JSON 结构 100% 不变；`apps/api` 全部单测 + PG HTTP 集成测试全绿；`node scripts/check-crate-architecture.mjs` 在零基线下 PASS。

---

### Phase 7：运营台（`ops`）瘦身 + `/ops/creation` 彻底单轨化

本阶段以「彻底消灭历史双轨目录与废弃管道」为目标，分为 **7A（运营台）** 与 **7B（创作单轨）** 两个子阶段（涉及 3 项产品切口，见第 5 节 Q1–Q3 待用户拍板）。

#### Step 7A：运营台（`ops`）后端与前端重写

1. **清理废弃 `/ops/io` 一次性历史导入管道（约 `-3,500`～`-4,100` LOC）**：
   - `/ops/io` 页面已重定向废弃，但后端仍维护 `ops_ledger/{import_plan,import_diff,import_store,import_batch,export_rows,plan_rows,reconciliation,dedupe}.rs` 与 `apps/worker/src/bin/ops_history_import.rs`（以及相关测试）。
   - 确认不再重跑历史表格导入后，删除上述导入/对账代码与 worker binary（`linggan_ops_import_batch` 表如仍被历史账号外键引用则保持表结构不动或按 Q1 归一化）。
2. **双源账号/发布数据归一化（可选，依赖 Q1 拍板）**：
   - 若将历史 `source_system='content_workbench'` 记录一次性迁移对齐至原生字段模型，可同步移除 `ops_ledger/native/imported_{device,status}.rs`、`read/*.rs` 中大量双源 `CASE WHEN` 分支及前端重复的「导入 vs 原生」编辑弹窗（再减 `-1,500`～`-2,200` LOC）。
3. **运营台前端重写（`-1,200`～`-1,800` LOC）**：
   - 拆解 [LedgerPage.tsx](../../../apps/web/src/pages/ops/LedgerPage.tsx) (`1,266L`) 为 3 个薄视图（`AccountsLedgerView`、`PublicationsLedgerView`、`DailyLedgerView`）+ 1 个共享 `<LedgerTable>` 骨架；
   - 抽取统一 `useOpsMutationDialog` 替代 11 个弹窗里重复的提交态/错误提示/关闭保护状态机；
   - 拆分 [Ops.module.css](../../../apps/web/src/pages/ops/Ops.module.css) (`2,173L`) 为壳层样式 + 列表/详情/弹窗三份精简样式表，删除无引用规则；拆分 `pages/ops/api.ts` (`872L`) 按子域组织。

#### Step 7B：`/ops/creation` 彻底单轨化（清空 `apps/web/src/pages/workbench/` 目录）

**现状核实**：Phase 3 退役了旧工作台 AI/导出/恢复/预算/事实卡后，目前仅剩下：
- 前端 `apps/web/src/pages/workbench/`（`6,623 LOC / 50 文件`）：其中 `assets/`（`3,646L`）是 `WritingAssetsPage` 资产中心本身，`review/`（`470L`）、`renderer.ts`（`303L`）、`AccountPicker.tsx`（`48L`）、`CreationPublicationButton.tsx`（`72L`）被 `WritingPage` 复用，而 `workbenchModel.ts`（`1,040L`）、`workbenchApi.ts`（`212L`）、`memberWorkbenchApi.ts`（`94L`）主要桥接旧 `linggan_creation_work` 历史运营稿。
- 后端 `crates/intelligence/src/content_workbench*`（`5,239 LOC / 13 文件`）与 `apps/api/src/local_web/content_workbench_api.rs` / `creation_members.rs`。

**目标架构**：
1. **资产中心与共享组件正式归位 `pages/writing/`**：将 `WritingAssetsPage` 及其 `assets/`、`review/`、`renderer.ts`、`AccountPicker.tsx`、`CreationPublicationButton.tsx` 迁入 `apps/web/src/pages/writing/`，彻底消灭 `pages/workbench/` 目录名与反向引用。
2. **历史运营稿（`linggan_creation_work`）收口（按第 5 节 Q2 决策执行）**：
   - **方案 A（推荐，彻底单轨，净减 ~8K–11K LOC + 退场剩余旧 `linggan_creation_*` 稿件表）**：停止在 `WritingPage` 中读写旧 `linggan_creation_work`（保留 `POST /ops/api/creation/sources/resolve` 素材解析接口迁移到 `creation_assets` / `writing` 模块），移除 `CreationList` / `HistoryEditor` / `HistoryDelivery` 对旧 `workbench` 稿件表的写入与桥接，清理 `PublicationDetail.tsx` 对 `workbenchApi.readRevision` 的耦合，通过迁移 `0324` 退场剩余旧稿件表。
   - **方案 B（保守只读）**：仅删除全部旧稿件写入与编辑逻辑（砍掉 `workbenchModel.ts` 80% 与写入 API），保留一个 `<200L` 的极简只读历史快照视图给 `PublicationDetail` 查阅历史版本。

---

### Phase 8：前端语料/样式系统收敛、大组件治理与工程清债

**目标**：在不改变任何页面视觉、交互与 LIDS 规范的前提下，消灭前端过度碎片化与巨石样式表，收口全仓工程债。

1. **`pages/corpus/evidence/` 收敛（20,372 LOC / 163 文件 → 目标 ≤90 文件，净减 `-2,500`～`-4,500` LOC）**：
   - 合并 24+ 个 `<35L` 的过度碎片微文件（只包一层透传组件或单函数工具）；
   - 将 20 份独立 `.module.css` 收敛为 5–6 份特性样式表，清理实测无引用 CSS 类；
   - 提炼共享 JSON decoder 原语压缩 `evidenceDecode.ts` (`453L`) 及分散的防御性解码样板；去重 4 份高度重叠的 `EvidencePage*.test.tsx` 与 `evidenceFixtures.ts` (`502L`)。
2. **其余巨石前端文件拆分与样式去重**：
   - `pages/collection/CollectionSurface.module.css` (`2,141L`) 拆分为 4 个子页面样式并提取重复卡片/状态栏样式到共享原语；
   - `pages/corpus/creators/{CreatorDrawer,CreatorsPage}.module.css` (`1,962L`) 去重共享抽屉/列表样式；
   - `pages/writing/WritingEditor.tsx` (`1,006L`) 拆分编辑工具栏、引用侧栏与正文编辑区状态，消除单组件千行状态耦合。
3. **工程债清零收口**：
   - 将 `scripts/clippy-baseline.json` 存量诊断从 **180 条**持续压降至 **<50 条**（优先清零 `crates/contracts`、`crates/storage-postgres`、`apps/worker`、`apps/cli`）；
   - 同步刷新 `docs/design/lids/`（执行 `node scripts/lids.mjs sync && node scripts/lids.mjs check`）与 `docs/architecture/project-architecture-atlas.html`（按重写后真实代码与表结构重新生成）；
   - 按第 5 节 Q4 决定是否把 `plugins/linggan-intelligence-browser/releases/` 历史 `.zip` 制品移出 Git 跟踪。

---

## 4. 预期收益汇总（保守 / 激进双口径）

| 阶段 | 核心目标 | 净减代码（保守） | 净减代码（激进） | 关键结构/性能收益 |
| --- | --- | ---: | ---: | --- |
| **Phase 5** | 采集/调度 4 巨石拆分 + `collection_user_order` 单轨化 | `-1,800` | `-3,800` | 4 个 12.6K 巨石拆为 14 个高内聚模块；砍掉采集摘要视图 `legacy` 双轨分支 |
| **Phase 6** | `local_web.rs` 拆分 + `apps/api` 直连 SQL 清零 | `-2,000` | `-3,500` | `local_web.rs` `3,569L -> <400L`；`API_DIRECT_SQL_BASELINE` `96 -> 0` |
| **Phase 7** | `ops` 废弃导入清理 + `/ops/creation` 彻底单轨 | `-6,500` | `-18,000` *(含 Q1/Q2/Q3 全选)* | 清零 `pages/workbench/` 目录；清理废弃 `/ops/io` 后端；`LedgerPage`/`Ops.module.css` 瘦身 |
| **Phase 8** | 前端语料/样式收敛 + Clippy 清债 | `-3,500` | `-6,500` | `corpus/evidence` 文件数砍半；巨石 CSS 拆分；Clippy 基线 `180 -> <50` |
| **Phase 5–8 合计** | **核心架构重写** | **`-13,800`** | **`-31,800`** | **叠加 Phase 1–4（`-72,138`）与 PR #823，实现架构边界彻底清晰 + 单轨制收口** |

> [!NOTE]
> **关于「代码量与性能」的诚实说明**：Phase 1–4 已完成最大头的产品减法（`-72K LOC`、`-75 表`、测试编译 `7.26×`）。Phase 5–8 的核心价值不仅是再减 `14K–32K LOC`，更是把剩余核心系统从「多轮迭代留下的巨石 + 跨层 SQL + 隐性双轨」重写成**边界清晰、单轨维护、可被人和 AI 快速定位修改的长期架构**。

---

## 5. 需要你审查拍板的 4 个关键切口（Q1 – Q4）

请在审查本 PR 时确认以下 4 项决策，审批通过后我将按 **Phase 5 → Phase 6 → Phase 7 → Phase 8** 逐阶段独立分支、独立验证推进：

1. **Q1（Phase 7A — `/ops/io` 废弃导入管道 & 历史双源归一化）**：
   - **(A 推荐)** 彻底删除已废弃 `/ops/io` 背后的历史导入/对账代码与 `ops_history_import` worker，同时把历史 `source_system='content_workbench'` 账号/发布数据一次性归一化到原生模型，撤掉全部双源 `CASE WHEN` 分支；
   - **(B)** 只删导入管道代码，保留数据库双源只读兼容逻辑。
2. **Q2（Phase 7B — 旧 `linggan_creation_work` 历史运营稿收口）**：
   - **(A 推荐，彻底单轨)** 迁出 `WritingAssetsPage` 与共享组件到 `pages/writing/` 后，彻底退役旧 `linggan_creation_work` 读写桥接、`content_workbench*` 后端核心与剩余旧稿件表，彻底清空 `pages/workbench/`；
   - **(B)** 迁出资产中心并删除全部旧稿件写入，但保留一个 `<200L` 的极简只读历史版本查看接口给 `PublicationDetail` 使用。
3. **Q3（Phase 7C — `/ops/content` 内容回溯 `ops_content_lens` 去留）**：
   - **(A)** 保留 `/ops/content`（`ops_content_lens`，4,074L Rust + 907L Web），仅纳入样式与 API 薄层规范；
   - **(B)** 一并退役 `/ops/content`（若业务已不再使用该功能，可额外净减 `~5,000 LOC`）。
4. **Q4（Phase 8 — `plugins/linggan-intelligence-browser/releases/` 历史 `.zip` 制品）**：
   - **(A 推荐)** 仅保留 `release-manifest.json` 指向的最新版本或移至 GitHub Releases，清理 60+ 份历史 `.zip` 压缩包减少仓库体积；
   - **(B)** 保持 `plugins/` 目录完全不动。

---

## 6. 通用验收与回退门禁（每阶段强制执行）

- **静态与治理门禁**：`bash scripts/ci-preflight.sh origin/main`、`node scripts/check-crate-architecture.mjs`、`node scripts/check-migration-manifest.mjs origin/main`、`node scripts/check-state-machines.mjs`、`node scripts/check-repo-invariants.mjs`、`node scripts/lids.mjs check`、`node scripts/check-workspace-clippy.mjs`。
- **Rust 与前端构建/测试**：`cargo check --workspace --all-targets --offline --locked`、`cargo test --workspace --offline --locked`、`npm --prefix apps/web run typecheck && lint && build`、全量 Vitest 回归。
- **实库 PostgreSQL 证明**：任何涉及 SQL、视图、迁移或事务顺序的阶段，必须在独立临时库（`./scripts/local-runtime.sh --database <ephemeral> migrate` + `LOCAL_001_PROOF_DATABASE_URL`）跑通对应 `#[ignore]` 集成测试并附上实测结果，严禁触碰开发库。
- **独立可回退**：每个 Phase 单独分支与原子提交（结构重构与数据迁移分步提交），若出现性能回退或契约偏差可按单 Phase 精确回退。
