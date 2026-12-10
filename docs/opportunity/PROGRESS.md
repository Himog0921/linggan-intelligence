# PROGRESS

> 状态: 活跃计划
> 最后核对: 2026-11-13
> 适用范围: 机会卡任务的执行状态、验证结果与遗留问题。
> 事实来源: 实际执行的命令、测试输出与勘察结果。
> 冲突时以谁为准: RECON.md、DECISIONS.md 与实际命令输出。

## 2026-11-12 T0.1 代码库勘察

- 状态：done
- PR：无（T0.1 只新增文档，未提交；工作树基线 `main@ad19a4d7`）
- 结果：`docs/opportunity/RECON.md` 已按附录 A 填写；所有条目给出 `文件路径:行号` 或实际命令输出。现有测试运行 `cargo test --workspace --no-fail-fast`：1 个失败、其余通过；失败为 `apps/api/src/local_web/creator_lifecycle_tests.rs:214-232` 的 `target_route_never_reflects_an_invalid_selected_work`（期望 200，实际 503）。`cargo fmt --check` 在既有测试支持文件上失败；`apps/web/node_modules` 与 `apps/web/dist` 不存在，前端 typecheck/lint/test/build 未运行。T0.1 未修改任何代码、未执行 migration、未写数据库。
- 数据：迁移目录 196 个 SQL 文件（数字前缀 0001–0195；0064、0065 各有两份），当前链头 `0195_observation_transition_immutable`；未统计真实业务数据量（T0.1 不读生产数据）。
- 遗留：T0.2 需先回答 Q-01（评论无 `published_at`）与 Q-09（`observed_at` 命名冲突）；T0.3 需回答 Q-03（无 Rust 日期库）；R14 需回答 Q-02（无通用特性开关）；T0.5 需回答 Q-06/Q-07；T0.6 需回答 Q-08；§6.2.1 需回答 Q-04/Q-05；T2.2 需回答 Q-10。详见 `docs/opportunity/QUESTIONS.md`。

## 2026-11-12 T0.1b 基线同步与补充勘察

- 状态：done（勘察完成；Q-11、Q-12 已由 D-021、D-022 答复）
- PR：无（T0.1b 只更新文档，未修改代码；工作树 `.worktrees/opportunity-card-20261112`，分支 `claude/opportunity-card-20261112`，基线 `origin/main@4d65e506`）
- 同步：主工作树 `docs/README.md` 同时有他人未提交改动和上游改动，无法 `pull --ff-only`；按 D-001 停止并询问后，负责人选择独立 worktree。主工作树未改动。迁移文件 203 个（0001–0202），本地 ledger 头 `0202_topic_core_merge_prompts`。
- 差异：`ad19a4d7..HEAD` 在勘察路径中变更 143 个文件（intelligence 97、local_web 16、evidence 14、migrations 7、data-contracts 7、web app 2；`env.example`/`Cargo.toml`/`package.json` 0）。新增 migration 0196–0202 只涉及内容理解、topic research、ops 交接与 AI 任务/外发约束；未改评论/作品/领域/问题表结构。
- 测试：新基线 `cargo test --workspace --no-fail-fast` → `111 passed; 1 failed; 127 ignored`，失败仍是 `creator_lifecycle_tests::target_route_never_reflects_an_invalid_selected_work`（`apps/api/src/local_web/creator_lifecycle_tests.rs:226:5`，503 vs 200）；`cargo fmt --check` 仍 exit 1，首处 diff 在 `crates/evidence/tests/support/standard_dossier_fixture.rs:31`。与 T0.1 基线属同一失败集合。
- 数据（只读 `SELECT`，仅聚合数字）：
  - first_admission 覆盖 29017/29017 个稳定身份（100%），观察 31771 条；`observed_at` 全部可解析为 `timestamptz`。
  - 评论平台时间：comments+replies 包 31809 条记录中，13 位 epoch 仅 45 条（0.14%），31764 条为 0（采集时间回退）；`publishedAtText` 100% 有值但多为展示日期/相对文本。
  - 每篇作品评论数：1735 篇，P50=14、P90=30、最大 731；1450 篇有 ≥2 个评论包，单作品最多 28 包；1478 个身份（5.1%）在 ≥2 包中被重复观察；多包作品的 28423 个身份中 11643 个（41.0%）首次入档晚于该作品最早的评论包，说明重复采集会补到新评论。
  - `linggan_material_domain_usage.created_at` 可用于 `as_of`，但 legacy 回填行的时间是迁移时间。
  - 0064 problem 表不再被生产代码写入；0177 无合并/取代/问题级撤销语义，且 `problem_ref UNIQUE` 使 `def_version` 不会变化。
  - OCR/转写存储已存在（`linggan_material_derived_text`、`linggan_material_reading`、`linggan_note_material_fragment`）。
  - HMAC 实现私有，可按 D-013 改 `pub`；`model_secrets` 无通用读取函数。
- 遗留：Q-11 由 D-021 答复（v1 保持 `work_published_cohort`，不解析展示文本，采集侧修复移交），并由 D-028 进一步定为目标口径、纳入阶段 C；Q-12 由 D-022 答复（以代码实际缺省为准，提取共享 `pub` 解析函数）。详见 `docs/opportunity/DECISIONS.md`、`docs/opportunity/QUESTIONS.md` 与 `docs/opportunity/RECON.md` §7。
- 遗留（运维）：支持目录解析在 `model_secrets`、`media_worker_support`、`paddle_ocr.py` 等处存在多处副本；按 D-022 不在本项目内合并。

## 2026-11-12 文档同步：D-021 至 D-031、手册 v1.3 与阶段 C

- 状态：done（仅文档更新；未修改代码、未执行 migration、未写数据库）
- 内容：按负责人提供的更新版替换 `DECISIONS.md`（D-001 至 D-031）、`playbook.md`（v1.3）与 `GLOSSARY.md`（追加 D-028 至 D-030 术语）；同步更新 `QUESTIONS.md`（Q-11/Q-12 已答复）、`RECON.md` §7.10 与本文件。
- 影响：新增阶段 C（C1–C4）采集侧任务、`period_basis = comment_published` 目标口径、`linggan_material_comment_platform_time` 只追加表、生产参数恢复为测试参数值、`collection_below_target`/`collection_protocol_changed` 等 flags。
- 未开始：C1 及之后、T0.2 与其他实现任务；等待负责人明确授权。
- 已确认（四参数签名）：资格函数与排除函数统一为 `(domain_ref, as_of, tz, period_basis)`，返回字段 `work_published_at` 改为 `period_anchor_at`；§6.2.1 为唯一签名，§6.2.3 示例、T0.2 任务卡与 D-012 已同步。另约定 `tz`/`period_basis` 只从 `metric_definition.params` 读取，C3 之前传 `comment_published` 必须报 `comment_published_basis_not_ready`，不得回退，需测试覆盖。

## 2026-11-12 C1 采集侧勘察

- 状态：done（只读勘察；未修改代码、未访问平台、未写数据库）
- 结果：`docs/opportunity/RECON.md` 新增 §8“采集侧补充勘察”，覆盖 C1 的六项：排序方式、30 条上限、版本字段、`publishedAt` 类型与校验、`0048` 时间提取复用、重新采集入口与控制。
- 关键事实：
  - 小红书评论请求不带排序参数，`sortMode` 固定 `unknown`；能力登记只证明默认顺序，平台是否支持时间排序未验证。
  - 30 是标准详情窗口硬上限（`localExecutionSupport.js:23`、`:177-181`），批量/深采可通过 `commentLimit` 配置。
  - 包 `contractVersion` 固定 `linggan.producer.capture-package.v1`；`commentCollection.version` 固定为 1 且 Rust 校验恰好等于 1；插件版本不写入包。
  - 包合同不校验单条评论 `publishedAt`；插件缺失时写 `0`，改为 `null` 只影响插件规范化与新增 fixture。
  - `0048` 的毫秒 epoch 判定可复用为 C3 投影语义，但当前写在视图里，不是独立函数。
  - 按作品补评论走 `deepen_comments`，一次最多新增 30 条；授权、风险暂停、安装冷却与并发控制共用现有采集链。
- 遗留：`QUESTIONS.md` Q-13（评论排序协议）待负责人裁定；C2 在 Q-13 裁定前不开始。

## 2026-11-12 Q-13 裁定

- 状态：done（文档更新）
- 结果：负责人选 A，固定平台默认顺序，`collection_protocol.sort_mode = "platform_default"`；见 D-032。`QUESTIONS.md` Q-13 已标记答复，`DECISIONS.md`、`docs/README.md` 同步。

## 2026-11-12 C2 插件写入评论时间并去掉回退

- 状态：实现与本地验证完成；未合并、未发布、未访问平台、未执行真实采集、未写数据库。
- 代码：
  - 小红书与抖音评论映射：只有数值型平台字段可作为时间来源，秒值乘 1000，写入毫秒 epoch；缺失、0、无效值或展示文本写入 `null`。删除展示文本 `Date.parse` 推导。
  - `recordNormalization.js`：删除 `record.publishedAt || record.createdAt` 回退；`publishedAt` 只接受正数，否则 `null`，不再写 0 或采集时间。
  - 评论包新增 `collectionProtocol: { version: 1, sortMode: "platform_default", singleRunLimit, triggerSource }`；顶层字段存在即标记 C2 之后的时间语义，旧包无该字段仍被接收。
  - 调用方传入 TaskSpec：`scheduled` → `scheduled`，带 `incrementalCommentBudget` → `incremental`，本地手动 → `manual`；无法判断 → `unknown`。`singleRunLimit` 取 receipt 的 `requestedLimit`，全量遍历为 `null`。
  - Rust `producer_runtime`：`collectionProtocol` 可选；存在时校验仅用于 comments/replies、版本为 1、排序为 `platform_default`、上限为 `null` 或 1–2048、触发来源为闭集，并要求非空 `publishedAt` 是毫秒 epoch（≥ 1e12）；旧包跳过这些校验。
- 验证：
  - 插件测试（`TZ=Asia/Shanghai npm run test:linggan`）：333 passed, 0 failed。未设 TZ 时 `xhs-note-collector` 的既有“昨天/小时前”测试因本机时区为 PST 失败，与 C2 无关。
  - `npm run check:contracts`、`npm run build`：通过。
  - `cargo test -p linggan-contracts`：通过，新增 `collection_protocol_marks_c2_packages_while_pre_c2_packages_stay_acceptable`。
- 新增测试：
  - 带 `create_time`（秒）与带毫秒值样例映射为毫秒 epoch；无时间样例为 `null`，不等于采集时间；仅有展示文本时为 `null` 且保留 `publishedAtText`。
  - `createdAt` 存在时 `publishedAt` 仍为 `null`；0 视为未知；显式平台时间保留。
  - 评论包携带协议字段；scheduled/incremental/manual/unknown 与全量无上限样例。
- 遗留：独立审查与合并授权；C3 投影器需按 `collectionProtocol.version` 选择时间语义，旧包按 0/缺失处理。

## 2026-11-12 T0.3 口径定义与周期工具

- 状态：实现与隔离库验证完成；未合并，未在共享库或生产库执行 migration，未写真实数据。
- 数据库（`database/migrations/0203_opportunity_metric_definition.sql`）：
  - 按 D-004 使用 `public` schema 与表名前缀：`linggan_opportunity_metric_definition`、`linggan_opportunity_metric_definition_current`；`singleton` 约束保证只有一个当前版本。
  - seed 写入生产参数 v1，数值与 §6.3 固定测试参数集一致（含 `period_basis = work_published_cohort`、`period_tz = Asia/Shanghai`），并指向当前版本。
  - 按 D-020 新增 `linggan_opportunity_period_start(ts timestamptz, tz text) RETURNS date` 与 `linggan_opportunity_period_bounds(p date, tz text) RETURNS TABLE(start_utc timestamptz, end_utc timestamptz)`；时区只由参数传入，函数内不写死。
  - 按仓库约定登记到 `apps/api/src/local_web/full_schema_fixture.rs`（`include_str!` 与 sha256 台账 `1ee95ccf…`）和 `scripts/local-runtime.sh` 的 `apply_migration_once`；未执行到任何共享库或本地运行库。
- Rust（`crates/intelligence/src/opportunity.rs`、`opportunity/metric_definition.rs`）：
  - `load_current_metric_definition` 从当前版本读取 `params`；缺失返回 `opportunity_metric_definition_missing`，读取失败返回 `opportunity_metric_database_unavailable`。
  - 逐项校验：`z` 为正有限数；计数类参数大于 0；比例类参数在 0–1；`period` 只接受 `week`；`period_basis` 只接受 `work_published_cohort`/`comment_published`；`week_start` 只接受 `monday`；`gate_classes` 非空、不重复且只含 `answers`/`mentions`；不合法返回 `opportunity_metric_definition_invalid` 并拒绝加载。
  - 业务模块不含时区字符串或周期常量；`Asia/Shanghai` 只出现在 seed 数据与测试参数集中。
- 验证：
  - `cargo test -p linggan-intelligence --lib --locked`：335 passed, 0 failed, 10 ignored。
  - `cargo test -p linggan-intelligence opportunity:: --locked`：3 passed，覆盖固定测试参数集加载、逐项非法值、缺失字段与未知字段。
  - `scripts/test-opportunity-postgres.sh`：隔离容器内 2 passed，覆盖 §6.4.3 四条周期边界（含 `period_bounds` 的 UTC 起止）与 seed 加载；修改 seed 的 `z = 0` 后加载被拒绝。容器、卷与数据库在退出时删除并校验。
- 遗留：独立审查与合并授权；迁移应用到任何共享/生产数据库前需单独授权。下一步 T0.2（评论事实视图与资格函数）。

## 2026-11-12 T0.2 评论事实视图与资格函数

- 状态：实现与隔离库验证完成；Q-14 已答复，暂停期数据不触发 D-024 停止条件（D-033），任务完成。未合并，未在共享库或生产库执行 migration，未写真实数据。
- 数据库（`database/migrations/0204_opportunity_comment_eligibility.sql`）：
  - 新增 `linggan_opportunity_observed_at(text)`：解析失败返回 `NULL`；按 D-018，`observed_at` 的文本到 `timestamptz` 转换只出现在本迁移。
  - 视图 `linggan_opportunity_comment_fact`：按 `(content_ref, comment_external_id)` 聚合成一行；`first_observed_at` 取首入档包 `accepted_at`，无首入档行时回退最早可解析 `observed_at` 并置 `first_observed_backfilled = true`；同时输出 `first_observed_parseable`、`commenter_external_id_conflict`（§6.2.1）、`is_reply`、观察次数与不可解析观察数。评论者取值优先首入档包，否则按最早观察时间与包/材料引用排序。
  - 唯一内部实现 `linggan_opportunity_comment_eligibility(domain_ref, as_of, tz, period_basis)`：`comment_published` 直接报 `comment_published_basis_not_ready`（不回退）；未知口径报 `unknown_period_basis`；空时区报 `period_tz_required`。按 D-023 处理 `created_at <= as_of` 与 legacy 行；周期锚点取 `as_of` 前最新有 `published_at` 的详情观察；排除原因使用闭集并固定优先级：`not_in_domain_primary`、`work_author_unknown`、`period_anchor_missing`、`observed_at_unparseable`、`restricted`、`creator_self`。
  - 对外两个包装函数 `linggan_opportunity_eligible_comments` 与 `linggan_opportunity_eligibility_exclusions` 均只调用上述内部实现，等式“有效 + 各原因排除 = 全部候选”由结构保证。
  - 按仓库约定登记到 `apps/api/src/local_web/full_schema_fixture.rs`（sha256 `2ad6bda8…`）与 `scripts/local-runtime.sh`；未执行到任何共享库或本地运行库。
- 证明（隔离 PostgreSQL 容器，`scripts/test-opportunity-postgres.sh`）：
  - 4 passed, 0 failed；新增两条 T0.2 证明（§8.2 数据集、口径拒绝），T0.3 的周期边界与 seed 加载继续通过。
  - §8.2：有效 5800；`not_in_domain_primary` 3、`work_author_unknown` 5、`period_anchor_missing` 4、`observed_at_unparseable` 0、`restricted` 2、`creator_self` 1；候选 5815 = 5800 + 15；回填有效 10；回复 50；评论者冲突 0；`as_of = 2026-11-11` 时有效 5803。追加一条不可解析 `observed_at` 后，`observed_at_unparseable` 变为 1，候选变为 5816。
  - `comment_published` 对两个对外函数均报 `comment_published_basis_not_ready`。
- 真实库只读统计（仅 `SELECT`，`default_transaction_read_only=on`；0203/0204 未应用，资格逻辑以只读 CTE 复刻）：
  - `first_observed_at` 来源：稳定身份 29017；首入档包 29017（100%）；回退可解析 0；回退不可解析 0；观察 31771 条；不可解析观察 0。
  - 评论者一致性（§6.2.1）：稳定身份中评论者冲突 0（无多值、无“有值/空值”混合）。
  - 回复占比（D-025）：有效评论 22003 条，其中回复 4858 条，22.08%；可区分。
  - D-024 第 4 款分布：按最近 12 个自然周计算为 0 个领域-周（最新周期锚点 2026-10-21，落在当前周回溯 12 周窗口之外）；改用数据中最近 12 个有数据周期（2026-07-27 至 2026-10-12）：
    - 领域-周 33 个；周 n 的 P25 = 27、P50 = 57、P75 = 211；最小 4，最大 1390。
    - 有数据领域 3 个：ADHD 周中位 530.5（12 周）、考研自习 29.5（10 周）、自闭症干预 39.0（11 周）；第 4 个领域无有效数据。
    - 多数（3 个中的 2 个）领域周 n 中位数低于 100。负责人说明前端采集已手动暂停一个多月，数据库反映暂停状态，不是项目设计或采集能力的结论；暂停期数据不作为停止条件（Q-14 / D-033），保持周周期继续推进。
  - 作者 90 天窗口：有有效评论的作者 417 个；作者有效评论数 P25 = 3、P50 = 11、P75 = 23，最小 1、最大 825；按 `creator_min_n = 50`，充足 15 个、样本不足 402 个。
  - 各证据等级的问题数：无法产出。当前库只有 `linggan_comment_problem_*` 表，没有 evidence level 字段，且 `linggan_comment_problem_definition` 为 0 行；机会卡的问题与证据等级尚未实现（T1+）。
- 遗留：独立审查与合并授权；迁移应用到任何共享/生产数据库前需单独授权；采集恢复后重跑 D-024 只读报告；C3 需要替换 `comment_published_basis_not_ready` 分支。

## 2026-11-12 T0.4 统计函数模块

- 状态：实现与单元测试完成；未合并。纯函数模块，不访问数据库、不读取配置。
- 代码（`crates/intelligence/src/opportunity/stats.rs`，由 `opportunity.rs` 重导出）：
  - `wilson_interval(k, n, z)`：按 §6.4.1 实现；`n = 0` 返回 `EmptySample`，`k > n` 返回 `CountExceedsTotal`，`z` 非有限或非正返回 `InvalidZ`；不把错误改成默认值。
  - `rate_per_1k(k, n)`：`n = 0` 返回 `None`。
  - `evidence_tier(input, params)`：按 `mentioners_total`、`min_total_for_significant`、`min_k_significant`、`min_n_period` 与 Wilson 下界相对基线的比较返回 `candidate` / `established` / `significant`。
- 测试（`cargo test -p linggan-intelligence --lib opportunity::stats --locked`）：
  - 7 passed, 0 failed。
  - §6.4.2 全部 12 条 Wilson 标准答案（容差 `1e-6`）与三类错误情况通过。
  - §6.4.4 全部 7 条证据等级标准答案通过。
  - 三条性质测试使用固定种子各生成 10,000 组 `0 <= k <= n <= 100000`：区间包住点估计、固定 `n` 时 `k` 增大下界不减小、固定比例时 `n` 翻倍区间宽度不增大。RECON §4.8 未发现现成性质测试库，因此未新增依赖，使用测试内的固定种子 LCG。
- 遗留：独立审查与合并授权。

## 2026-11-12 T0.5 问题登记与谱系

- 状态：实现与隔离库验证完成；未合并，未在共享/生产库执行 migration，未写真实数据。
- 数据库（`database/migrations/0205_opportunity_problem_taxonomy.sql`）：
  - 新建 `linggan_opportunity_taxonomy_version`、`linggan_opportunity_problem`、`linggan_opportunity_problem_lineage`；按 D-014，`source_ref = problem_ref`、`source_definition_ref = definition_ref`、`level = 1`、`parent_id = NULL`，类型跟随现有表使用 uuid。
  - `linggan_opportunity_sync_problems()` 从 0177 的 `linggan_comment_problem_definition` 登记问题；同一 `source_ref` 的 `source_definition_ref` 变化时 `def_version` 加 1，未变化不写。迁移末尾执行一次同步。
  - 谱系关系为闭集 `merge` / `rename` / `split`；跨领域关系被拒绝；同一 `operation_ref` 的一次合并或拆分只递增一次领域 `taxonomy_version`；`rename` 不递增。0177 没有合并、改名或拆分语义，因此真实同步只登记问题，不写谱系（D-014）。
  - `linggan_opportunity_resolve_problem_id(id)` 沿 `merge` / `rename` 链返回当前问题与完整路径；遇 `split` 返回所有直接子问题及路径，交给调用方；成环报 `problem_lineage_cycle`，不进入死循环。
  - 按仓库约定登记到 `apps/api/src/local_web/full_schema_fixture.rs`（sha256 `8e7a8ce8…`）与 `scripts/local-runtime.sh`；未执行到任何共享库或本地运行库。
- 验证（隔离 PostgreSQL 容器，`scripts/test-opportunity-postgres.sh`）：
  - 5 passed, 0 failed；新增 T0.5 证明覆盖直达、两跳合并、改名后合并、拆分、成环五种情况。
  - 同步：首次登记 2 条，重复执行 0 条；`definition_ref` 变化后 `def_version` 从 1 变为 2。
  - 版本：一次 2 行拆分只递增 1 次；两次合并、两次成环边、拆分与改名混合后，领域版本为 7。
  - 真实库只读：`linggan_comment_problem_definition` 当前 0 行，因此现有问题登记数为 0，与评论研究一致；这不是同步失败。
- 遗留：独立审查与合并授权；真实库问题数随 0177 数据增长后需重跑同步。

## 2026-11-12 T0.6 评论者哈希

- 状态：实现与单元测试完成；未合并。未写真实数据，未读取真实评论者标识。
- 代码（`crates/intelligence/src/opportunity/commenter_hash.rs`，由 `opportunity.rs` 重导出）：
  - `CommenterDigest::hash(Some(author_external_id))` 返回 `hmac_sha256_hex(secret, author_external_id)` 的小写十六进制（64 字符）；`digest_version()` 固定返回 `commenter-hmac-sha256-v1`。`author_external_id` 为 `None` 时返回 `None`，调用方据此写 `commenter_hash = NULL`、`excluded_reason = 'commenter_unknown'`。
  - 密钥路径固定为 `<support_dir>/opportunity/commenter-digest.key`，要求 `<support_dir>` 与 `opportunity` 目录均为私有目录、密钥文件为私有文件；密钥少于 32 字节时拒绝。没有空密钥回退，也不生成密钥。
- 密钥解析：
  - 从 `crates/intelligence/src/model_secrets.rs` 提取 `pub fn support_dir()`，`model_secrets` 自身改用同一函数；优先级与默认值保持不变：非空 `LINGGAN_SUPPORT_DIR`，否则 `$HOME/Library/Application Support/Linggan Intelligence`，两者都为空时返回 `None` 并拒绝启动。未新增第二份路径解析。
  - 失败原因区分 `SupportDirUnset`、`SupportDirUnavailable`、`KeyUnavailable`、`KeyTooShort`；错误文本包含解析后的路径与最小字节数，不含密钥内容。
- 加密实现：
  - 复用 `crates/evidence/src/collection_control.rs` 的 `hmac_sha256_hex`，仅将其与 `collection_control` 模块导出改为 `pub`，行为未变；`linggan-evidence` 的 RFC 4231 向量测试继续通过（1 passed）。未复制加密代码。
- 测试（`cargo test -p linggan-intelligence --lib opportunity::commenter_hash --locked`）：
  - 8 passed, 0 failed。
  - 同一 ID 与同一密钥得到相同哈希；不同密钥得到不同哈希；`None` 仍为 `None`；31 字节密钥被拒绝且错误文本含最小 32 字节；缺失密钥报错含解析路径；私有目录中的密钥可加载并得到相同哈希。
  - 原始 ID 不出现在哈希、`Display`、`Debug` 或版本字符串中；模块内没有任何 `println!` / `eprintln!` / `log::` / `tracing::` / `dbg!` 输出语句，该断言通过扫描模块源码在测试中执行。
- 验证：
  - `cargo test -p linggan-intelligence --lib --locked`：351 passed, 0 failed, 10 ignored。
  - `bash scripts/ci-preflight.sh origin/main`：通过（51 项脚本测试全过）。
- 遗留：独立审查与合并授权；机会卡写入与计算任务接入时必须调用 `CommenterDigest::load()` 并在失败时拒绝启动，不得自行读取密钥或退回空密钥。

## 2026-11-12 T0.7 测试数据集与不变量检查

- 状态：实现与隔离库验证完成；未合并，未在共享/生产库执行 migration，未写真实数据。
- 数据集构建器（`crates/intelligence/tests/support/opportunity_dataset.rs`）：
  - §8.2 的种子 SQL 从集成测试移入可复用模块，`DOMAIN`、`AS_OF`、`period_tz`、`period_basis` 与手册一致。
  - 所有人工标识改为稳定摘要：包、任务、尝试、材料、详情、评论、领域用途的 UUID 由 `md5(<固定文本>)::uuid` 派生；固定时间的 `created_at` 显式写入。运行结果不再依赖 `gen_random_uuid()` 或当前时钟。
  - 连续两次构建分别写入两个独立隔离 schema；对内容、详情、领域用途、评论、首入档、限制、任务、尝试、捕获包、处置记录与 `linggan_opportunity_comment_fact` 做逐行 `row_to_json` 排序后摘要，两次结果相同，且有效评论数与排除计数一致。
- 不变量检查（`crates/intelligence/src/opportunity/invariants.rs`）：
  - 按 §8.3 登记 I1–I10（含 I6b）。每条检查有稳定 id、名称、依赖表与只读计数 SQL；依赖表不存在时输出 `available = false`、`violations = 0` 与 `missingTables`，不伪装成通过。可用检查出现违规时报告 `failed`。
  - 当前迁移集内只有 I8（谱系不成环）可执行；I1–I7、I6b、I9、I10 依赖的度量子表、判定表、提及表、创作者密度表、机会卡表与质量门尚未在 T0 建表，因此明确标为不可用。
  - I8 使用递归 CTE，合并/改名边走满 100 层上限，成环返回违规行数而不是死循环。
- 命令（`apps/worker/src/bin/opportunity.rs`，二进制 `linggan-opportunity`）：
  - `linggan-opportunity check-invariants [--schema SCHEMA]` 读取 `LINGGAN_LOCAL_DATABASE_URL`；默认连接当前 schema，`--schema` 仅用于隔离证明库，schema 名经过仓库既有的安全校验。
  - 输出 JSON：每条检查的 `id`、`name`、`available`、`violations`、`missingTables`，以及 `totalViolations`、`incomplete`。有违规时退出码失败；仅有不可用检查时退出成功，由 `incomplete` 明示。
- 验证（`scripts/test-opportunity-postgres.sh`）：
  - 7 passed, 0 failed；新增两条 T0.7 证明：两次构建摘要一致、不变量在 §8.2 数据集上全为 0。
  - 人为写入两条互指的 `merge` 谱系后，I8 报告违规且 `failed = true`；删除谱系后恢复为 0。
  - 脚本在测试后以 `check-invariants --schema opportunity_t07_invariants` 调用命令，JSON 中 11 条检查全部 `violations = 0`，退出成功。容器、卷与数据库在退出时删除并校验。
  - `cargo test -p linggan-intelligence --lib --locked`：352 passed, 0 failed, 10 ignored。
  - `bash scripts/ci-preflight.sh origin/main`：通过（51 项脚本测试全过）。
- 遗留：独立审查与合并授权；后续阶段建表后，相应检查自动从 `available = false` 变为可执行，需在 CI 中重新确认全为 0；I10 的 `quality_gate` 表名按手册原文登记，实际建表时若命名不同需同步更新登记。

## 2026-11-12 C3 平台时间投影与校验

- 状态：投影、校验与只读报告实现完成；隔离库验证通过。未合并，未在共享/生产库执行 migration，未写真实数据。
- 数据库（`database/migrations/0206_comment_platform_time.sql`，sha256 `031971ac…`）：
  - 新建只追加表 `linggan_material_comment_platform_time(content_public_ref, comment_external_id, published_at, precision, source_package_ref, protocol_version, created_at)`，以评论身份为主键；`precision` 当前只允许 `millisecond`；更新与删除由既有 `linggan_plugin_runtime_forbid_mutation()` 拒绝。
  - 表名按 D-028 原文固定，不使用 `linggan_opportunity_` 前缀；这是 D-005 对象命名规则的一处明确例外，已在迁移头注释中记录。未 `ALTER` 任何现有评论表。
  - `linggan_opportunity_project_comment_platform_times()` 只扫描 `collectionProtocol.version = '1'` 且 `sortMode = 'platform_default'` 的评论包；按 `accepted_at, package_ref` 顺序调用逐包投影，因此同一身份以第一条有效值为准。`publishedAt` 必须是数字且落在 `[1000000000000, 253402300800000)` 的毫秒 epoch 区间（与 `0048` 的上界一致）；缺失、为 `null` 或超界时跳过，不写入 0、也不使用采集时间。返回 `(inserted, conflicts)`；`conflicts` 是同一身份在不同包中出现多个不同 `published_at` 的身份数。
  - 包内记录与评论按 `record_ordinal = ordinality - 1` 对齐，跟随 C2 采集记录从 0 开始编号的既有约定。
  - `linggan_opportunity_comment_eligibility()` 现已接受 `comment_published`：该口径的周期锚点取平台时间；无平台时间时写 `comment_time_unknown` 排除原因。排除顺序为 `not_in_domain_primary` → `work_author_unknown` → `comment_time_unknown` → `period_anchor_missing` → `observed_at_unparseable` → `restricted` → `creator_self`。未知口径仍明确报错，不会悄悄退回按作品发布周计算。
  - `linggan_opportunity_platform_time_coverage(domain, as_of, tz, periods)` 按工作发布周口径统计每周有效评论数与其中有平台时间的数量，分母为 0 时 `ratio = NULL`。
  - `linggan_opportunity_platform_time_display_comparison / agreement / mismatches` 只在核对时读取展示文本，比较本地月日与可选年份；展示文本不写入任何时间列。
- 代码：
  - `crates/intelligence/src/opportunity/platform_time.rs`：包装投影、覆盖率、展示文本一致率与不一致明细，以及 `timing_violations`（`published_at > first_observed_at` 的行数）；`current_as_of()` 从数据库时钟生成 UTC 文本。日期与时间仍以文本返回，不新增日期库依赖。
  - `crates/intelligence/src/opportunity/invariants.rs`：新增 I11 `platform_time_not_after_first_observation`，把 C3 第一条验收固定为每次不变量检查都会执行的项目。I11 不在手册 §8.3 的 I1–I10 列表中，属于 C3 验收的补充检查；I1–I10 的 id、名称与 SQL 未改。
- 命令（`linggan-opportunity`）：
  - `project-platform-times [--schema SCHEMA]`：执行全量投影，输出 `inserted` 与 `conflicts`。
  - `platform-time-report --domain UUID [--as-of RFC3339] [--tz TZ] [--periods N] [--schema SCHEMA]`：输出最近 N 周（默认 12）的每周覆盖率、展示文本一致率/不一致明细与时间违例数。`--tz` 未给时从当前 `metric_definition.params.period_tz` 读取，不在代码内写死；`--as-of` 未给时取数据库当前时间。存在时间违例时退出码失败。
  - `check-invariants` 行为不变，现在会额外输出可用的 I11。
- 验证（`scripts/test-opportunity-postgres.sh`，隔离 PostgreSQL 容器）：
  - 11 passed, 0 failed。新增 C3 覆盖：口径不回退、投影幂等与冲突计数、第一条值优先、毫秒区间越界跳过、每周覆盖率、展示文本同日一致与逐条不一致、I11 检测。
  - 口径不回退：投影前 `comment_published` 有效评论为 0，5807 条候选因 `comment_time_unknown` 排除；投影后有效 5803 条，仅 1 条缺时间被排除。工作发布周口径始终为 5800，未受新表影响。
  - 幂等与冲突：首次投影 `conflicts = 0`，第二次 `inserted = 0`；追加一个给出不同时间的后到包后 `inserted = 0`、`conflicts = 1`，表中仍保留第一条时间 `2026-10-27T00:01:00Z`。
  - 毫秒区间：把 `c-work-2-1` 的 `publishedAt` 改成上界 `253402300800000` 后，投影不报错且跳过该条；同一包内 `c-work-2-2` 正常写入。
  - 覆盖率：12 周中 5 周有数据；有效评论合计 5800，有平台时间 5799；唯一不足周为 `2026-10-26`（1200 条中 1199 条）。
  - 展示文本：5799 条参与核对，5798 条同日一致（99.9828%），不一致仅 `c-work-1-17`（展示文本 `01-01`，实际 10-27），逐条列出。
  - I11：正常数据 0 违例；人为写入晚于 `first_observed_at` 的时间后 I11 = 1、报告 `failed = true`，命令报告 `timingViolations = 1`。
  - 测试数据集新增 C3 覆盖层（`build_platform_times`），只为评论包补协议标记与毫秒记录，不改变 T0.7 的 `build()` 结果与指纹。
  - 脚本在测试后以 `platform-time-report` 调用 `opportunity_c3_basis` schema，实际输出 12 周覆盖率、99.9828% 一致率与 0 时间违例。
  - `cargo test -p linggan-intelligence --lib --locked`：352 passed, 0 failed, 10 ignored；`cargo test -p linggan-contracts --lib --locked`：25 passed, 0 failed。
  - `bash scripts/ci-preflight.sh origin/main`：通过（51 项脚本测试全过）。
- 独立审查（2026-11-12）：未发现阻断或重大问题；两条 minor 已修复。
  - `publishedAt` 此前只有下界。包合同与 `0206` 投影 SQL 均已补上 `< 253402300800000` 上界（与 `0048` 一致），并新增越界跳过证明；越界值不再可能让整次投影因 `to_timestamp` 溢出而回滚。
  - `DECISIONS.md`、`QUESTIONS.md` 与 `docs/README.md` 的索引范围从 D-032/Q-13 更新为 D-033/Q-14。
- 未完成项：
  - C3 目标中的“影子模式下同步计算并保存这一口径的指标”尚未实现。当前迁移集没有 `linggan_opportunity_problem_metric_period`（T0.7 不变量输出已确认 I1–I3 不可用），该表由 T1.2 创建；在表存在前无法保存影子指标，不能只在内存计算后声称完成。待 T1.2 建表后接入 `comment_published` 的影子计算与保存。
- 遗留：独立审查与合并授权；影子指标依赖 T1.2；采集恢复后按 C4 补齐历史，并每周报告各领域覆盖率；切换口径需负责人批准并新增版本，不得直接改当前指针。

## 2026-11-12 C4 真实重采集（第 1 轮）

- 状态：真实采集与覆盖率报告完成；评论平台时间仍然拿不到，已登记 Q-15。未修改代码、未新增迁移。
- 授权与前置：负责人授权真实重采集；插件扩展已重新加载到当前工作树构建（`releases/linggan-intelligence-browser-v0.8.65`，manifest 0.8.66）。系统代理故障（CN 域名全部 503）由负责人修复后复测：直连 `baidu 200`、`xiaohongshu 302`。
- 执行方式：`POST /api/local/collection/material-deepening` 提交 3 个 `deep_archive` 批次，每个 4 个作品，`commentLimit = 30`、`replyExpandLimit = 2`、媒体/OCR/ASR 关闭；三批依次准入并全部执行完毕。
- 批次结果（数据库实测）：
  - ADHD `264f61a5-44f0-40e4-aa1a-49c0362c33c2`：4/4 作品；`content_detail` 4 包（4 条记录，全部有作品级 `publishedAt`）、`comments` 4 包 40 条记录、`replies` 4 包 39 条记录；12/12 任务完成，派发失败 0。该批在扩展重载前执行，包内无 `collectionProtocol`，`publishedAt` 写 `0`，不进入 C3 投影。
  - 考研自习 `50f53929-e41c-4698-a978-c0dcaec17476`：3/4 作品；`content_detail` 3 包（3 条，全部有作品级 `publishedAt`）、`comments` 3 包 30 条、`replies` 3 包 26 条；9/9 任务完成，派发失败 0。
  - 自闭症干预 `8439bab9-1557-4a16-b9f2-d174c640b8dc`：3/4 作品；`content_detail` 3 包（3 条，全部有作品级 `publishedAt`）、`comments` 3 包 30 条、`replies` 3 包 30 条；12 个任务中 9 个完成、3 个 `input_blocked`，派发失败 1（`execution_input_missing`）。
  - 两批各放弃 1 个作品：考研 `230037d0-cea7-4fe2-b0b2-6ca50dc5e79e`、自闭症 `4ce71ef6-07b4-4d89-9826-19db7db132b8`。两者在 `collection_execution_input_eligibility` 中均为 `input_blocked / execution_input_missing`（无可用签名定位器，分别冻结于 14:21:45 与 15:36:12），admission 按既有输入闸跳过，不是采集失败。
  - 风险冷却与暂停：本轮 `collection_installation_risk_cooldown` 0 行、活跃 `collection_risk_pause` 0 行、今日 `collection_installation_risk_signal` 0 条。
- 评论平台时间（关键事实）：
  - 重载后两批的评论包已带 `collectionProtocol.version = 1`、`sortMode = platform_default`（C2 协议生效），但 60 条评论记录和 56 条回复记录**全部**为 `sourceTier = dom`、`qualityReason = api_unobserved_dom_fallback`、`publishedAt = null`。
  - 全库历史（`comments` 2247 包、`replies` 2238 包，共 31928 条记录）：只有 2026-08-31 的 4 个包（用户前台手动批量采集，scope 为 `all_public_comments` / `maximum_quota`）存在 API 记录与毫秒平台时间；其余所有日期，包括全部派发详情会话，API 记录数为 0。
  - 原因定位（代码 + 实测）：插件 API 优先路径在页面中直接 `fetch('/api/sns/web/v2/comment/page', { credentials: 'include' })`，不带小红书签名头（`src/injected/xhsApiCapture.js:368`；`src/platforms/xhs/commentApi.js:803-824`）；未签名请求被平台网关拒绝（实测 HTTP 500 `create invoker failed, service: jarvis-gateway-default`）。派发会话又用 `chrome.windows.create({ focused: false })` 在非聚焦窗口打开详情页（`src/linggan/background.js:1466`），能拿到签名的只剩页面自身分页流量，而现有记录显示该流量没有被捕获到评论快照。
  - 结论：当前插件版本在派发会话中无法取得评论平台时间；C4 的“新获得平台时间评论数”为 0，`comment_published` 口径仍不可用。已登记 Q-15，等待负责人裁定（修插件 / 暂缓口径 / 先做前台诊断）。
- 覆盖率与不变量（本地运行库，`as_of = 2026-11-12`，`tz = Asia/Shanghai`，`periods = 12`，作品发布周口径）：
  - `project-platform-times`：`inserted = 0`、`conflicts = 0`（没有带协议且 `publishedAt` 有效的记录可投影）。
  - ADHD：12 周内有效评论 7118，有平台时间 0，`ratio = 0.0`；8 周有数据（2026-08-24 至 2026-10-12）。
  - 考研自习：159 / 0，`ratio = 0.0`；6 周有数据。
  - 自闭症干预：282 / 0，`ratio = 0.0`；8 周有数据。
  - 三个领域 `agreement.compared = 0`、`timingViolations = 0`。
  - `check-invariants`：`totalViolations = 0`、`incomplete = true`（I1–I10 依赖的 T1 表尚未建立）；I11 `available = true`、`violations = 0`。
- 操作记录：本地库凭据以容器当前环境为准（工作树 `.env` 的 `POSTGRES_PASSWORD` 与容器内角色口令不一致，直接使用 `.env` 连接会报鉴权失败；本轮连接串从容器环境读取，未写入任何文件）。
- 遗留：Q-15 裁定前，C4 无法产出评论平台时间，`comment_published` 的影子指标仍不可启用；第 2 轮重采集应在插件问题修复后执行，并优先覆盖两个 `input_blocked` 作品（需先获得新的可用签名定位器）。

## 2026-11-12 C3b 日精度平台时间（答复 Q-15）

- 状态：迁移、投影、读取视图与测试实现完成；隔离库验证通过；经负责人授权，已在本地运行库执行迁移与历史回填。未在共享/生产库执行，未发起真实采集。
- 背景：C4 与探针确认派发会话拿不到毫秒 epoch；但只读核查显示 32,219 条评论/回复全部有 `publishedAtText`，日精度可解析率接近 100%。负责人裁定采用日精度（D-034），范围为新采集 + 历史回填。
- 数据库（`database/migrations/0208_comment_platform_time_day_precision.sql`）：
  - 表新增 `source_kind`（`epoch`、`display_full_date`、`display_month_day`、`display_relative`）；`precision` 允许 `day`；`protocol_version` 允许 0（历史包无协议）。
  - 主键改为 `(content_public_ref, comment_external_id, precision)`，历史回填的日精度行不会阻止以后写入精确 epoch。只追加与禁改触发器不变。
  - 新增视图 `linggan_material_comment_platform_time_current`，同一评论毫秒行优先；覆盖率、资格、不变量与时间违例全部改读该视图。
  - `linggan_opportunity_parse_comment_display_date(text, collected_at)` 解析 `YYYY-MM-DD`、`MM-DD`、`昨天`、`刚刚`、`N天前`、`N小时前`、`N分钟前`。`MM-DD` 的年份取采集时刻所在上海年份，候选日期晚于采集日时归入上一年；`N小时前`/`N分钟前` 按实际时长回退；日精度统一存上海当地零点。无法解析的文本返回 `NULL`，不猜测。
  - `linggan_opportunity_comment_collected_at(record, package.accepted_at)` 优先读记录自身 13 位毫秒 `collectedAt`，缺失时退回包裹 `accepted_at`。相对时间按**该条记录的采集时刻**推算，不使用当前时间。
  - epoch 的可信范围保持 C2 规则：协议 v1 包，或无协议但记录 `sourceTier = 'api'` 的历史包。历史 `dom` 回退的 `createdAt` 顶替值不采信，改用展示文本。
  - 投影器分两遍执行：先全部毫秒包，再全部日精度包；冲突只由 epoch 观测计算，日精度不参与。旧的一参重载函数已删除。
  - 展示文本交叉核对只比较毫秒行，避免用日精度值验证自身来源。
- 后续修正（均以独立迁移，0208 保持已应用字节不变）：
  - `0209_comment_display_time_suffix.sql`：真实数据中相对标签会带时分（`昨天 00:04`、`昨天 14:35`），共 2,080 条。解析前剥离末尾 ` H:MM` / ` HH:MM`；标签本身决定日期，时分不改变日精度值。
  - `0210_comment_display_agreement_skips_iso.sql`：API 来源记录的 `publishedAtText` 是自身 epoch 的 ISO 序列化（`2026-08-30T16:06:01.000Z`），不是平台展示标签。此前拿它的 UTC 月日与上海当地日期比较，制造了 14 条假不一致；现在展示核对跳过 ISO 文本。
  - 编号说明：这三条迁移最初写作 0207–0209；合入 `origin/main` 时主干已占用 `0207_topic_single_pass`，故依序后移为 0208–0210，内容字节不变。
- 代码：`platform_time.rs` 与 `invariants.rs` 改读当前视图；测试数据集新增 `build_legacy_day_times()` 覆盖层。
- 验证（`scripts/test-opportunity-postgres.sh`，隔离 PostgreSQL 容器）：
  - 12 passed, 0 failed（原 11 条 + 新增日精度 1 条）。
  - 新增证明：日精度投影写入 10 条（含 `昨天 14:35` 与 `3天前 08:00`），日期分别为 `2026-10-27`、`2026-10-27`、`2026-10-24`、`2026-10-26`、`2026-10-27`、`2026-10-27`、`2025-12-31`、`2026-01-01`、`2026-10-27`、`2026-10-24`；`12-31` 由跨年规则归入 2025；来源分别为全日期、月日、相对时间；`protocol_version = 0`。
  - 日精度值按上海零点存储（`2026-10-27` → `2026-10-26T16:00:00Z`）；只有日精度行时展示核对 `compared = 0`、时间违例 0。
  - 之后补入精确 epoch：日精度行保留，当前视图返回 `precision = millisecond` 的 `2026-10-27T00:01:00Z`。
  - 把一条记录的展示文本改成 ISO 序列化后，展示核对不再把它计入 `compared`，避免 UTC/本地日期差被误报。
  - 改动文件 `rustfmt --check` 通过。
- 本地运行库执行（`linggan_intelligence_dev`，2026-11-12）：
  - 迁移 `0208`、`0209`、`0210` 以事务方式应用，并写入 `linggan_local_schema_migration`；`scripts/local-runtime.sh` 已登记三条迁移。
  - `project-platform-times` 首次 `inserted = 27,730`（日精度 27,689 + 毫秒 41），`conflicts = 0`；应用 `0209` 后再次执行补入 1,373 条，`conflicts = 0`。
  - 最终分布：`display_full_date` 6,173、`display_month_day` 16,784、`display_relative` 6,105、`epoch` 41，合计 29,103 条。
  - 覆盖率：29,104 条评论事实中 29,103 条有平台时间（99.997%）。唯一缺失记录的 `publishedAtText = '2/5'` 实为评论文本被误取为时间（DOM 中真实时间是 `昨天 14:35`），解析器拒绝该值是正确的。
  - 三领域（`as_of = 2026-11-12`，12 周）：ADHD 7,118 / 7,117；考研自习 159 / 159；自闭症干预 283 / 283。`timingViolations = 0`。
  - 展示核对 `compared = 0`：现存 epoch 行的展示文本都是 ISO 序列化，日精度行又不能自证，因此本库无法产生一致率样本；该指标仍由隔离库合成数据覆盖。
  - `check-invariants`：`totalViolations = 0`，I8 = 0、I11 = 0；其余检查因 T1 表未建立而不可用。
- 遗留：独立审查与合并授权；共享/生产库仍需单独授权后才能执行迁移；真实重采集需再次授权，并继续遵守 D-028 的频率、风险冷却与并发上限。C4 第 2 轮可不再以拿到毫秒 epoch 为前置条件。

## 2026-11-13 C4 真实重采集（第 2 轮，日精度）

- 状态：真实采集完成；三个领域各 1 批，日精度平台时间首次在真实回采中按预期落库。未修改代码、未新增迁移。
- 授权与前置：负责人授权真实重采集（沿用 C4 第 1 轮授权范围）。批次按领域轮流、串行执行：前一批租约释放后才提交下一批，未提高并发，未绕过频率、风险冷却或授权。插件 `0.8.66` 在批次开始时心跳正常；三批结束时 `collection_installation_risk_signal` 0 条、`collection_installation_risk_cooldown` 0 行、活跃 `collection_risk_pause` 0 行。
- 作品选择：最近 12 周内发布、领域 `primary` 用途、近 7 天未采过评论、未退役，按 `comment_count` 从高到低；排除第 1 轮两个 `input_blocked` 作品（`230037d0-cea7-4fe2-b0b2-6ca50dc5e79e`、`4ce71ef6-07b4-4d89-9826-19db7db132b8`）。每批 4 个作品，`commentLimit = 30`、`replyExpandLimit = 2`、媒体/OCR/ASR 关闭。
- 批次结果（数据库实测；请求与工单均为实测引用）：
  - ADHD（`request 2d51b359-c632-4db6-9728-373447f15099`，`work_order 2ebfb17f-07f0-4f91-8168-8f663a53462f`）：4 个作品，3 个采集成功。`content_detail` 3 包、`comments` 3 包 30 条记录、`replies` 3 包 28 条记录；12 个任务 9 完成、3 `blocked`；租约以 `partial` 释放。失败 1 个作品 `00685f28-07d8-40fb-b8b2-f8a46f6f83e6`：`detail_page_url_invalid`（`blocked`，预尝试重试预算耗尽），不是输入闸拒绝，也不是限流或冷却。
  - 考研自习（`request 7f9e6e40-971c-4290-8477-48212b6f8001`，`work_order 613e15fc-954e-416b-94d7-66fec1f09b5c`）：4/4 作品；`content_detail` 4 包、`comments` 4 包 33 条、`replies` 4 包 18 条；12/12 任务完成；派发失败 0。
  - 自闭症干预（`request e2d12724-4eda-45b2-8e87-ef26bd0103ca`，`work_order 91539666-18ae-4086-acb6-6f5993f8eeef`）：4/4 作品；`content_detail` 4 包、`comments` 4 包 40 条、`replies` 4 包 40 条；12/12 任务完成；派发失败 0。
- 新获得平台时间的评论：
  - 三批共 11 个 `comments` 包、103 条评论记录，全部带 `collectionProtocol.version = 1`、`sourceTier = dom`、`publishedAt = null`、非空展示文本；`replies` 包同样全部带协议 v1。C2 协议在真实回采中生效，毫秒 epoch 仍不可得（与第 1 轮结论一致），展示文本是唯一可用的时间来源。
  - 每批采集后执行 `project-platform-times`：ADHD `inserted = 19`、考研自习 `inserted = 4`、自闭症干预 `inserted = 37`，合计 60 条，`conflicts = 0`。这 60 条是回采中新出现的评论身份，全部解析出日精度时间（60/60），其中 `display_month_day` 54 条、`display_relative` 6 条。
  - 全部平台时间现为 29,163 条：`display_full_date` 6,173、`display_month_day` 16,838、`display_relative` 6,111、`epoch` 41（`precision = millisecond` 仍为 41）。
- 覆盖率（CLI 默认 `as_of`，`--periods 12`，`--tz Asia/Shanghai`，作品发布周口径）：
  - ADHD：7,137 条有效评论，7,136 条有平台时间（99.986%）；唯一缺失仍在 2026-10-05 周，即 `publishedAtText = '2/5'` 的误取记录。
  - 考研自习：162 / 162（100%）。
  - 自闭症干预：309 / 309（100%）。
  - 三领域 `agreement.compared = 0`（现存 epoch 行的展示文本均为 ISO 序列化，不参与核对）、`timingViolations = 0`。
- `check-invariants`：`totalViolations = 0`，I8 = 0、I11 = 0；其余检查仍因 T1 表未建立而不可用。
- 观察：覆盖率的分母按有效评论口径计算，不完全等于“新增评论身份数”（回复、重复身份与周期归属会改变增量）；本轮只按报告实际返回值记录，不把 60 条新增直接换算为覆盖率增量。
- 遗留：`00685f28` 需要单独判断页面是否已失效（可先看前台是否仍可访问），下一轮不再自动优先重试；`agreement` 仍缺少真实一致率样本；独立审查与合并授权；共享/生产库迁移仍需单独授权。

## 2026-11-13 G0 确认与 T1 工作包

- 负责人确认：G0 与 RECON 按现有证据范围放行。T0.7 的确定性证明和当时可执行的不变量结果有效；因后续表尚未建立而不可用的不变量不视为已经通过，后续任务建表后必须验证。
- 工作包：T1.1 评论提及数据、T1.2 问题指标计算。执行者 Codex；基线 `843e75cc`；T1.1 分支 `codex/opportunity-t11-comment-mention`，worktree `.worktrees/opportunity-t11-comment-mention`。代码与共享装配文件由本工作包独占修改；其他工作树、共享主工作树、本地运行库和生产环境不在写入范围。
- 负责人要求当前代码逻辑一致，不建立两套并行问题身份；采用已存在的 UUID 问题身份，分类版本历史须满足 R12，见 D-035。T1.2 依赖 T1.1；遇到新的规格与现实冲突按 §3.3 停止并询问。
- 授权与边界：可在一次性隔离测试库中执行测试迁移；真实采集、模型外发、本地运行库及生产环境迁移、生产写入和不可逆处置仍需单独明确授权。不得提高采集并发或绕过现有控制。
- Q-16 已答复：按 D-036 从 0177 归属独立计算源侧人数并对账，另列机会卡资格排除及发布门槛差异，不新增持久业务计数。
- Q-17 已答复：按 D-037 以前向迁移修复评论平台时间的 `as_of` 选择；当前视图与资格函数共享选择逻辑。
- Q-18 已答复：按 D-038 使用首次入档包的协议，协议缺失保持未知，指标和基线按协议分组。
- Q-19 已答复：按 D-039 共用按时点事实选择逻辑，历史计算以同一密钥计算该时点身份哈希；首次入档表缺少建立时间的限制明确记录。
- Q-20 已答复：按 D-040 前向修正共享作品作者函数及作品发布时间锚点，补充跨模块回归。
- Q-21 已答复：按 D-041 先选最新合格详情，再检查发布时间；缺失时记 `period_anchor_missing`。
- 当前状态：T1.1、T1.2 已实现并通过隔离验证；D-037、D-039、D-040、D-041 的前置修复随 T1.2 交付。0211–0213 已登记在工作分支的迁移装配文件中；未在本地运行库或生产环境执行。

## 2026-11-13 T1.1 评论提及数据（候选）

- 内容：从 0177 现有归属投影稳定评论与 UUID 问题；记录分类、指标、模型和提示词版本及来源；对每个问题比较源侧与投影侧去重人数，并单列资格和发布门槛差异。已有归属不调用模型；新归属在现有评论研究发布后由同一投影逻辑同步。开关关闭或密钥缺失时不启动机会卡写入。
- 补充保护：重复同步不新增重复行；身份信息更新时更新派生哈希；同版本密钥与既有哈希不匹配时拒绝写入。源与投影集合一致但观察身份冲突时，自动路径仍记录冲突计数。分类版本变更记录可追溯时点，不伪造此前历史。
- 执行 `CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target bash scripts/test-opportunity-postgres.sh`：基础 12 passed，提及专项 4 passed；实际 0177 发布链路使用本机回环合成服务，开启、密钥恢复、关闭、持锁后追平、持表锁时排空五种配置各 1 passed；末尾输出 `Opportunity PostgreSQL proof passed`，并确认临时库、容器和卷已清除。I6、I6b、I8、I11 可用且均为 0；其余依赖尚未建立的表，不记为通过（`incomplete = true`）。
- 执行 `bash scripts/test-local-runtime-schema.sh`：`Fresh and repeat runtime schema migration passed; retired tables absent.` 使用脚本自建的隔离库，并清理其资源。
- 执行 `bash scripts/ci-preflight.sh origin/main`：52 passed，`Preflight passed`；`node --test scripts/ci-select.test.mjs`：21 passed。改动 Rust 文件执行 `rustfmt --edition 2024 --config skip_children=true --check`：退出码 0、无输出。
- 基线 `843e75cc` 与候选分别执行 `CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target cargo clippy -p linggan-intelligence -p linggan-worker --all-targets --locked`：均退出 101，58 项 `too_many_lines` 错误的位置和内容相同（首次均在既有 `linggan-evidence`）；候选加 `-- -A clippy::too_many_lines` 后完成，退出码 0。原始严格 Clippy 未通过，不能称为通过。
- `CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target cargo test -p linggan-worker --bin linggan-opportunity --locked`：1 passed，0 failed。
- 独立审阅完成：此前提出的自动同步、幂等与身份变更、CI 覆盖、分类时间、主调度阻塞、密钥恢复和身份冲突日志问题均已处理；最终增量复核未发现新的阻断问题。审阅者核对代码和测试报告，未独立重跑数据库测试。记录此候选时远端 CI、合并和部署尚未执行；后续 CI 与合并回执见下方「T1.1 / T1.2 合并与 T1.3 待决」。只使用合成数据与隔离测试数据库；未对本地运行库或生产环境执行迁移，也未进行真实采集或模型外发。

## 2026-11-13 T1.2 问题指标计算

- 工作分支 `codex/opportunity-t12-problem-metrics`，基于 T1.1 提交 `67ebfb57`；工作树 `.worktrees/opportunity-t12-problem-metrics`。前向迁移 0212 修复 D-037、D-039、D-040、D-041 的时间选择；0213 建立协议维度指标、影子版本关联与全局密钥校验标记，已登记装配和 checksum。旧迁移字节不变。
- 周期计算从口径定义读取窗口和阈值；同协议单独计算分子、分母、Wilson 区间、基线和累计人数。缺少评论者身份保留在分母，未知协议单独成组；空分母输出空区间和原因，基线不足不判显著。输入未变的问题跳过重算；CLI 支持 `--full` 和不写指标表的 `--preview`。未来时点和用旧时点覆盖新结果均明确拒绝。
- 已启用的现有后台任务按领域串行先同步提及，再计算当前与影子指标；已有归属发布后触发，其他事实变化按现有 `card_rebuild_debounce_seconds` 检查。一个领域的源数据或时点不变量失败不阻止其他领域；每次报告排除、身份冲突和可用的不变量。关闭开关时不启动。首次建立密钥标记前先全库核对旧哈希；无法验证时拒绝，不认领未知密钥。
- 独立审阅发现的影子版本编号占用、缺失影子、未来时点、历史分类不可用、身份冲突、排除零项、时点不变量、历史预览、跨领域故障及密钥一致性均已修正。最终复核未发现新的明确阻断缺陷；审阅者未独立运行数据库测试。
- 运行 `CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target bash /private/tmp/opportunity-t12-logic-proof.sh`：提及 6 passed、时点 3 passed、指标 2 passed；输出 `Opportunity targeted proof passed`，并确认隔离库、容器和卷已清除。定向自动链路另执行 `/private/tmp/opportunity-t12-enabled-proof.sh`：1 passed，覆盖一个领域 I11 违例而健康领域仍更新、无新归属的身份与限制变化。（见 PROOF_INDEX #1、#2）
- 完整隔离回归 `CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target bash scripts/test-opportunity-postgres.sh`：基础 12 passed、提及 6 passed、时点 3 passed、指标 2 passed、共享作者调用 1 passed、实际 0177 合成发布链路五种配置各 1 passed；输出 `Opportunity PostgreSQL proof passed` 与隔离资源清除确认。此后只提取发布测试辅助函数，再执行 `/private/tmp/opportunity-t12-enabled-proof.sh`，1 passed。（见 PROOF_INDEX #3）
- `CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target cargo check -p linggan-worker --bin linggan-opportunity --locked`：`Finished dev profile`，退出码 0；`cargo test -p linggan-intelligence --lib --locked`：371 passed、0 failed、12 ignored；`cargo test -p linggan-worker --bin linggan-opportunity --locked`：2 passed、0 failed。只对改动 Rust 文件运行 `rustfmt --edition 2024 --config skip_children=true --check`，退出码 0、无输出。
- `bash scripts/test-local-runtime-schema.sh`：`Fresh and repeat runtime schema migration passed; retired tables absent.`；`bash scripts/ci-preflight.sh origin/main`：52 passed、`Preflight passed`。脚本自建隔离资源均已清除。
- 严格 `cargo clippy -p linggan-intelligence -p linggan-worker --all-targets --locked` 退出 101：基线与候选均是既有 `linggan-evidence` 的 58 项 `too_many_lines`，位置和内容相同；加 `-- -A clippy::too_many_lines` 后完成，退出码 0。使用 `-- --cap-lints warn` 复核并拆分本次新增长函数；既有大型评论研究集成测试及其他仓库警告仍在，不声称严格 Clippy 全通过。
- I1、I2、I3、I6、I6b、I8、I11 的合成场景结果均为 0；未建表或未实现时点检查的项目标为不可用，报告 `incomplete = true`。历史测试另证明未来才出现的 I11 违例不污染旧时点，已存在于查询时点的 I11 违例会拒绝计算并回滚。
- 已知限制：首次入档表没有建立时间；早于可证明的分类/问题登记或口径定义历史时返回不可用。按领域切换覆盖率与全局 singleton 当前指针不一致，切换任务开始前须按 §3.3 另行裁定。当前为实现并经隔离测试，不代表已合并、部署或获得业务验收；远端 CI 以实际运行结果为准。
- 本任务超出手册建议的单 PR 代码行数：时点选择、协议分组、版本演进、同一事务的不变量与自动刷新必须共同接入并一起验证；拆开会留下无法满足本任务口径的中间结果。

## 2026-11-13 T1.1 / T1.2 合并与 T1.3 待决

- 负责人指示继续推进上一轮建议的下一步。T1.1 [PR #580](https://github.com/Himog0921/linggan-intelligence/pull/580) 以最终 head `67ebfb57` 合并，main 合并提交 `4db4f0c263508187691e314cd437567408769514`；转为 Ready 后的 [Delivery 43467742630](https://github.com/Himog0921/linggan-intelligence/actions/runs/43467742630) 的所有所选任务和 gate 通过。
- T1.2 [PR #581](https://github.com/Himog0921/linggan-intelligence/pull/581) 在 #580 合并后改为以 main 为目标，最终 head `fce43b75` 合并，main 合并提交 `263435f38332f92f49200627bde67c6d875292bb`；重设基线后的 [Delivery 43471357125](https://github.com/Himog0921/linggan-intelligence/actions/runs/43471357125) 的所有所选任务和 gate 通过。合并后的 main 与该 head 的文件差异为 0。
- 执行 `git fetch origin main`，输出 `843e75cc..263435f3  main -> origin/main`；执行 `git worktree add -b codex/opportunity-t13-creator-density .worktrees/opportunity-t13-creator-density origin/main`，输出 `HEAD is now at 263435f3`。共享主工作树的原有未提交改动保持不动。
- T1.3 工作包：执行者 Codex；分支 `codex/opportunity-t13-creator-density`；worktree `.worktrees/opportunity-t13-creator-density`；基线 `263435f38332f92f49200627bde67c6d875292bb`。只使用隔离测试数据库；本地运行库及生产环境迁移、真实采集和模型外发仍需另行授权。
- 状态：**blocked**。D-030 的协议分组与作者集中度表和卡片排序之间缺少规则；事实、选项和建议记录在 Q-22，已向负责人询问。答复前不写作者集中度代码、不修改业务规格。
- 本次文档核对执行 `bash scripts/ci-preflight.sh origin/main`：`tests 52`、`pass 52`、`fail 0`，输出 `Preflight passed; required module proofs and independent review remain separate.`；`git diff --check` 退出码 0。
- 仅合并代码，未部署，也未对本地运行库或生产环境执行迁移；严格 Clippy 的既有基线失败仍按 T1.1 / T1.2 原记录保留。

## 2026-11-13 T1.3 作者集中度工作包

- 负责人答复 Q-22，采用 D-042：按首次入档协议分别计算、存储和组内排序；未知协议单列，后续卡片标明协议且不跨组比较。T1.3 恢复实施。
- 代码范围：作者集中度的前向迁移、共享输入与计算、现有调度接入、隔离 PostgreSQL 与排序验证；继续复用机会卡现有评论资格、按时点身份、问题归属与 Wilson 函数。新迁移同步登记运行脚本及完整 schema fixture。
- 本地运行库和生产环境迁移、真实采集、模型外发仍需另行授权。首次入档记录无创建时间、旧时点不可证明的限制继续保留。

## 2026-11-13 T1.3 作者集中度（候选）

- 前向迁移 `0215_opportunity_creator_problem_density.sql` 建立带协议维度的作者指标表；未知协议为 NULL，唯一约束将未知协议视为同一组。候选原编号为 0214；main 在并行开发中以 `c5899874` 合入内容理解的 0214，故本任务顺延为 0215，内容字节未改。迁移 SHA-256 为 `b8a6a54f6de2edff554d7f4cb633150fdb249c331a160ba2783f794fcc332396`，已同步运行脚本与完整 schema fixture；未执行运行环境迁移。
- 作者指标与问题周期指标共用按时点资格、协议、评论者哈希、问题归属及同一重算事务；作者窗口始终取截至 `as_of` 的作品发布时间。每协议分别累计有效评论和去重提及人数；未知协议单列，组内先区分样本充足与不足，再按手册排序。现有后台刷新、`--full`、增量跳过与不写表的 `--preview` 同步覆盖作者指标；缺少作品发布时间与窗口外样本单独计数。
- 共享 Wilson 函数将零命中下界和全命中上界固定为数学上的 0 和 1，防止浮点残差影响作者并列排序；手册全部原标准答案未更改。I7 已实现按领域和时点检查。
- 标准样本直接重分配既有 W0 评论，在同一隔离库同时验证有效评论 5800、P1/P2/P3 标准答案以及 C1 `k=4 n=60 ci=[0.026229,0.159254] sufficient=true`、C2 `k=3 n=40 ci=[0.025836,0.198642] sufficient=false`。协议已知/未知、跨作品同人去重、未知评论者、撤回、窗口上下边界、历史预览以及增量与全量一致另有独立场景。
- `CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target bash scripts/test-opportunity-postgres.sh`：基础 12、提及 6、时点 3、问题与作者指标 4、共享作者 1 项通过；实际 0177 合成发布链路的 enabled、missing_key、disabled、locked_release、locked_drain 五种状态各 1 项通过。末尾输出 `Opportunity PostgreSQL proof passed` 与 `Opportunity PostgreSQL proof cleanup verified; isolated proof database, container, and volume were removed`。enabled 证明作者指标跟随资格和撤回刷新；disabled 使用有资格素材，后台跨扫描周期后仍无作者指标写入。
- 集成 `origin/main@c5899874` 并顺延迁移后重新执行：`cargo test -p linggan-intelligence --lib --locked` 为 377 passed、0 failed、12 ignored；`cargo test -p linggan-worker --bin linggan-opportunity --locked` 为 2 passed、0 failed。`bash scripts/test-local-runtime-schema.sh` 输出 `Fresh and repeat runtime schema migration passed; retired tables absent.`；全量机会卡 PostgreSQL 证明在 0214 与 0215 装配后再次通过，隔离资源均清除。
- `check-invariants`：I1、I2、I3、I6、I6b、I7、I8、I11 可用且各为 0；I4、I5、I9、I10 尚不可用，报告 `incomplete = true`。I7 的人工制造违规在时点预览中被拒绝并回滚。
- 严格 `cargo clippy -p linggan-intelligence -p linggan-worker --all-targets --locked` 退出 101；与基线逐项比较均为既有 `linggan-evidence` 的 58 项 `too_many_lines`，位置及内容相同。加 `-- -A clippy::too_many_lines` 后退出 0；`-- --cap-lints warn` 用于复核新增长函数，既有长测试仍有告警，不声称严格 Clippy 通过。
- 工作区独立审阅提出标准集和关闭开关负例不足，均已修复并经隔离回归；审阅者只读核对代码与日志，未独立运行数据库测试。最终提交和远端 CI 以 PR 回执为准。
- 本任务单 PR 的代码改动超过手册建议的约 400 行：需要把作者指标与现有输入、双口径重算及事务不变量一起接入，并拆分原有长函数；隔离数据与负例测试另占较大部分。拆成并行实现会使中间版本缺少一致的自动刷新和校验。
- 结果为实现与合成测试候选；未部署、未做真实数据或业务验收。本地运行库及生产环境迁移仍需另行授权；首次入档表没有建立时间的历史限制仍在。

## 2026-11-15 T1.4 精简交付继续

- 负责人要求先只读梳理，再按最小范围实施。原 `codex/opportunity-t14-card-read-model` 工作树、未提交变更和批次／通用历史实验均保留；本分支从本地 `origin/main@7437781b` 提取 T1.4 卡片主链及 D-047、D-050、D-051 已确认的共享来源修复，并仅对当前卡片验证 D-061 短锁。D-052 至 D-060 的批次历史与通用回放工作及 D-061 的通用历史重放未在本分支声称完成，所有裁定仍有效。
- 精简工作包认领：执行者 Codex，分支 `codex/opportunity-t14-minimal`，工作树 `.worktrees/opportunity-t14-minimal`；本工作包独占该工作树的卡片、共享读取、迁移装配及本段记录。原工作树和其他工作树不纳入本包写入范围；提交与审阅以最终回执为准。
- 初始提取将 `0217_opportunity_card_read_model`、`0218_opportunity_author_observation_time`、`0219_comment_current_safe_observation`、`0220_opportunity_valid_work_anchor` 加入运行清单和完整 fixture；后续加入 0221 后执行 `bash scripts/test-local-runtime-schema.sh`，自建隔离容器输出 `Fresh and repeat runtime schema migration passed; retired tables absent.`，并确认自有资源清理。没有执行运行库或生产迁移。
- 当前卡片共用既有问题归属、指标和来源资格；一个 RR 事务在捕获快照时短暂持有已核对来源表锁，随后通过保存点释放锁并用同一快照完成构建。`bash /private/tmp/opportunity-t14-savepoint-snapshot-proof.sh` 输出 `SAME_SNAPSHOT`、`visible_rows = 1` 和 `Savepoint snapshot proof passed`；这是隔离数据库行为，不证明任意历史可重放。来源忙时明确报错，实际访问超出清单时回滚；当前调用链中回滚子事务读取不可由锁审计覆盖，后续修改须重新核查。（见 PROOF_INDEX #4）
- D-062：当前卡片在状态可证明时返回 true/false；固定历史样本无法证明时返回 null，其他内容继续保留。`bash /private/tmp/opportunity-t14-minimal-author-pair-proof.sh` 两项各 `1 passed; 0 failed`。标准 P1 快照仅将七处无法证明的作者状态由 false 改为 null；指标标准答案未变。RLS 受限角色验证输出 `RLS-visible creator is true; hidden and unprovable absence remain unknown`、`1 passed; 0 failed`。（见 PROOF_INDEX #5）
- `bash /private/tmp/opportunity-t14-minimal-lock-proof.sh` 两项各 `1 passed; 0 failed`：来源已有写事务时立即延后；卡片仍在构建时来源写锁已可取得。`bash /private/tmp/opportunity-t14-minimal-role-proof.sh` 输出 `SELECT-only role receives source-lock permission error; no grants were added to it`、`1 passed; 0 failed`。这些角色与写入均为隔离样本，真实应用角色尚未核验。（见 PROOF_INDEX #6、#7）
- 首轮卡片回归为 `20 passed; 2 failed`：两项旧测试期望等待已开始的撤回，而 D-061 要求来源忙时不等待；已改为断言明确忙碌、撤回提交后重建并继续检查不泄漏。`bash /private/tmp/opportunity-t14-minimal-regression-proof.sh` 三项各 `1 passed; 0 failed`，覆盖标准卡片及撤回、已有提及的撤回、未覆盖来源拒绝。完整回归和最终独立复核仍待完成，不能声称 T1.4 已交付。（见 PROOF_INDEX #8）
- 独立预审发现关闭态下旧撤回角色可能因无新 guard 表权限而失败；`bash /private/tmp/opportunity-t14-minimal-disabled-role-proof.sh` 修复前输出 `0 passed; 1 failed`、SQLSTATE `42501`，指出 `linggan_opportunity_card_source_guard`。新增前向候选 `0221_opportunity_restriction_trigger_owner.sql`：沿用原触发器及 guard 逻辑，触发器以受控 owner 执行，校验目标表、固定搜索路径并拒绝额外函数授权；不向原角色授予新表权限。关闭态仍会写 guard，以保护旧快照与首卡撤回竞态，不能称无派生写入。原 WIP 的 0221 是不同迁移，未来整合须顺延未发布候选。（见 PROOF_INDEX #9）
- `bash /private/tmp/opportunity-t14-minimal-trigger-proof.sh` 两项各 `1 passed; 0 failed`，覆盖低权限原角色撤回已有卡片，以及 owner 缺少辅助函数权限时迁移原子拒绝；追加显式 ACL 拒绝后需再跑最终候选。`bash /private/tmp/opportunity-t14-minimal-enabled-restriction-proof.sh` 输出 `1 passed; 0 failed`，覆盖开启时原撤回角色的新增、修改和删除及卡片清理。`bash /private/tmp/opportunity-t14-minimal-trigger-rls-proof.sh` 两项各 `1 passed; 0 failed`，覆盖低权限角色及非超管 trigger owner 看不到反向索引时撤回事务回滚。（见 PROOF_INDEX #10、#11、#12）
- 用户确认的当前时点规则补实际时钟交错：`bash /private/tmp/opportunity-t14-minimal-time-security-proof.sh` 三项各 `1 passed; 0 failed`；其中作者状态在卡片快照后改变，第一张卡保持签发时的 true，下一张返回 false，测试同时检查两张卡的 `asOf` 位于提交标记两侧。受限评论表的 RLS 若可能隐藏撤回行，当前构建明确失败而不将其当作可用原声；`bash /private/tmp/opportunity-t14-minimal-snapshot-unit-proof.sh` 输出 `2 passed; 0 failed`。以上均仅在自建隔离库验证，真实角色、负载和部署未验证。（见 PROOF_INDEX #13、#14）
- 首轮完整回归的指标与卡片测试为 `31 passed; 1 failed`：旧影子版本升级测试刻意移除 0217，但新 0221 依赖 0217；测试装配现同时移除 0221，仍验证原有 0213 升级。该轮脚本清理了自建隔离资源，其余完整回归待重跑结果。
- 独立审阅发现素材库就绪检查残留旧迁移号。`bash /private/tmp/opportunity-t14-minimal-readiness-proof.sh` 修复前为 `0 passed; 1 failed`，修复为 0218／0219 后为 `1 passed; 0 failed`。另以含已选图片阅读单元和实际原声的卡片复现两张媒体来源表未列入短锁：`bash /private/tmp/opportunity-t14-minimal-media-proof.sh` 修复前报 `SourceCoverage`，加入 `linggan_media_derivative`、`linggan_media_ocr_retirement` 后为 `1 passed; 0 failed`，来源覆盖检查仍启用。两次均确认隔离资源清除。（见 PROOF_INDEX #15、#16）
- 最终候选执行 `bash scripts/ci-preflight.sh origin/main`：`tests 52`、`pass 52`、`fail 0`，输出 `Preflight passed`。仅对 38 个改动 Rust 文件执行 `rustfmt --edition 2024 --config skip_children=true --check`：退出码 0；未执行全仓库 `cargo fmt`。逐文件计算 0217–0221 的 SHA-256，五项均在运行清单登记且与完整 fixture 的摘要一致。
- `CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target CARGO_BUILD_JOBS=2 bash scripts/test-opportunity-postgres.sh`：23 组测试合计 `112 passed; 0 failed`，其中机会指标／卡片 `33 passed`、素材库 `22 passed`；合成评论发布的开启、密钥缺失、关闭、锁释放、锁排空及事件门控均通过。脚本输出 `Opportunity PostgreSQL proof passed`，并确认一次性数据库、容器和卷清除；未访问真实模型或采集端。
- 同一隔离回归的 `check-invariants` 返回 `totalViolations = 0`、`incomplete = true`；I1、I2、I3、I6、I6b、I7、I8、I9、I11 可用且违例数为 0，I4、I5、I10 的依赖尚不可用，不能声称这些检查通过。
- `CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target CARGO_BUILD_JOBS=2 cargo test -p linggan-intelligence --lib --locked -- --test-threads=1`：`382 passed; 0 failed; 15 ignored`。`CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target CARGO_BUILD_JOBS=2 cargo test -p linggan-worker --bin linggan-opportunity --locked`：`2 passed; 0 failed`。
- 独立预审复核了卡片复用指标、0221 权限与 RLS 负例、媒体来源和迁移就绪检查；成立的问题已修正并复测，未发现新的实质阻断。最终提交身份、远端 CI、实际运行角色和锁竞争负载仍需分别核对，不能用隔离证明代替。

## 2026-11-15 T1.4 PR 审查增量

- 负责人授权推送、创建 PR 和完成远端 CI／审查，并明确本轮迁移目标仅为本机 Intelligence 运行库。[PR #589](https://github.com/Himog0921/linggan-intelligence/pull/589) 初始 head `cbf58afd2482c7500dfa8fdb5a3d32f856c9257e`；本机账本只读核对至 0216，待迁移为 0217–0221。生产环境不在本轮范围。
- 独立审查发现：0219 排除坏时间的正文来源时，目标作品目录仍用该视图计算“已采评论”，可能把已入档身份显示为 0。该目录改为从既有首次入档身份计数；证据库可阅读正文仍沿用有效来源规则，不新增持久计数。只读聚合核对当前本机 29164 个稳定评论身份均有首次入档和可解析观察；不包含评论内容。
- `CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target CARGO_BUILD_JOBS=2 bash /private/tmp/opportunity-t14-target-count-proof.sh`：修复前 `left: Some(0), right: Some(1)`、`0 passed; 1 failed`；修复后 `1 passed; 0 failed`、`T1.4 target count proof passed`。两次隔离库、容器和卷均确认清理。最终提交、CI 与本机迁移以实际回执为准。（见 PROOF_INDEX #17）
- 修正后执行 `CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target CARGO_BUILD_JOBS=2 cargo test -p linggan-evidence --lib --locked -- --test-threads=1`：`193 passed; 0 failed; 1 ignored`；`bash scripts/ci-preflight.sh origin/main`：`pass 52`、`fail 0`。对本次修改的两个 Rust 文件执行 `rustfmt --edition 2024 --config skip_children=true --check`，退出码 0。
- 首轮 [Delivery 43789943127](https://github.com/Himog0921/linggan-intelligence/actions/runs/43789943127) 的素材读取任务失败：0168 之前的 OCR 测试使用当前材料读取代码，却缺少 0204 的共享时间解析函数。`CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target CARGO_BUILD_JOBS=2 bash /private/tmp/opportunity-t14-ocr-legacy-proof.sh` 在隔离库复现 `1 passed; 3 failed`、函数不存在；测试 fixture 从 0204 原文引用该函数后重跑为 `4 passed; 0 failed`、`T1.4 historical OCR proof passed`。没有修改旧迁移；两次隔离资源均清理。（见 PROOF_INDEX #18）
- 同一远端运行的评论研究任务将需要机会卡开启与密钥的两项 gate 测试放在默认关闭环境，均超时。`scripts/test-comment-study-productization-postgres.sh` 现将普通执行器明确设置为关闭，并用本次自建私有目录及临时随机密钥串行执行两项开启测试；显式覆盖外部测试模式变量。完整隔离脚本在传入不可访问的合成支持目录和相反测试环境变量下运行：11 组共 `31 passed; 0 failed`，输出 `Current comment catalog, three-stage workflow and patrol ownership proofs passed`，自有容器、卷和支持目录已清理。
- 同一远端运行的离线重启追平测试在上海周一超时：样本作品发表于前一天，属于上周，但断言比较本周。`CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target CARGO_BUILD_JOBS=2 bash /private/tmp/opportunity-t14-periodic-minimal-proof.sh` 当地上海周一复现 `0 passed; 1 failed`；修复后沿用原样本，按既有周期函数确定作品发布周，在相同未知协议组的 `series` 比较该周 n，重跑 `1 passed; 0 failed`、`Healthy-domain card refresh proof passed`。隔离资源均已清理；业务周期规则和标准答案未改变。（见 PROOF_INDEX #19）

## 2026-11-15 T1.4 远端验证与本机迁移

- [PR #589](https://github.com/Himog0921/linggan-intelligence/pull/589) 代码提交 `7933ea9ce43254e2b726a7bfd831f46737939ebc` 的 [Delivery 43792955225](https://github.com/Himog0921/linggan-intelligence/actions/runs/43792955225) 完成：所有 13 个所选任务和 `Delivery gate` 均为 `success`。独立审查复核代码与修复增量后没有未解决的明确阻断；审查未独立重跑全部测试。本段是该代码提交后的文档回执，最终 PR head 和 CI 以 PR 检查结果为准。
- 负责人仅授权迁移本机 Intelligence 运行库。迁移前运行 `scripts/runtime/install.sh --target-sha 7437781be37f563b235999eccd62dcf761e14ab9 --prepare-migration`，输出 `巡检/AI已核对排空，四服务已停止；未切换代码或启动服务`；迁移前账本为 `217|0216_content_understanding_core_revision`，进行中的 AI 项及模型调用均为 0。
- 停机后执行 `python3 /private/tmp/opportunity-t14-backup-verify.py`：输出 `restored ledger, source counts and owner/ACL fingerprints matched`、`isolated database restore passed` 和自建隔离容器与卷已清除。加密备份和密钥仅保存在本机私有目录；集群级角色和其他对象未逐一独立验证。
- 执行 `bash scripts/local-runtime.sh migrate`：退出码 0，实际输出 `migration 0217_opportunity_card_read_model applied`、`migration 0218_opportunity_author_observation_time applied`、`migration 0219_comment_current_safe_observation applied`、`migration 0220_opportunity_valid_work_anchor applied`、`migration 0221_opportunity_restriction_trigger_owner applied`。迁移后逐项核对全部已登记文件：`registered=222 ledger=222 missing=0 unrecognized=0 checksum_mismatches=0`；数据库容器及数据库身份与迁移前一致，首次入档评论和当前评论均为 29164。
- 迁移后按原配置恢复 API 和 AI 执行器；`/health` 返回数据库 `READY`、readiness `ready`、web `ready`，运行 revision 仍为 `7437781be37f563b235999eccd62dcf761e14ab9`；巡检与媒体 worker 维持 disabled，恢复后运行中的模型调用和 AI 项均为 0。
- 本机程序没有部署 PR #589，不能将数据库迁移或健康检查称为 T1.4 运行验收。旧程序处理后来出现的坏观察时间时仍有已知限制；PR 未合并，生产环境未迁移，真实采集、模型外发和业务验收均未执行。

## 2026-11-15 T1.4 合并与本机发布

- 负责人授权合并 [PR #589](https://github.com/Himog0921/linggan-intelligence/pull/589) 并发布本机，禁止生产迁移、真实采集和模型外发。最终 head `b022816678ea69c78c2bc4224fe752994108b0cb` 的 [Delivery 43795592936](https://github.com/Himog0921/linggan-intelligence/actions/runs/43795592936) 的 13 个所选任务和 gate 均为 `success`；合并提交 `e0e1db9879ace7e3f2e10f84578c4952ad86bdc8` 与已审 head 的文件树一致。
- 从干净发布源运行 `LINGGAN_RUNTIME_DIR=<既有本机运行工作树> /bin/zsh scripts/runtime/install.sh --target-sha e0e1db9879ace7e3f2e10f84578c4952ad86bdc8`：排空 AI 后输出 `迁移台账已是最新`、`revision e0e1db98 就绪`；API 与 AI 执行器恢复，巡检和媒体 worker 保持禁用。本轮未再次执行迁移。
- 本机机会卡开关设为 `enabled`。此前没有摘要校验记录或评论摘要；按 D-013／D-022 新建 32 字节本机私有摘要密钥，支持目录及密钥目录权限为 0700、密钥为 0600；密钥加密副本已解密比对通过，原运行配置另有私有备份。运行中机会卡门控取得 2 个锁，摘要校验记录为 1。
- `curl -fsS http://127.0.0.1:3001/health | jq -c '{database:.database.state,readiness:.readiness.state,web:.webApp.state,revision:.webApp.runtimeRevision}'` 输出数据库 `READY`、readiness／web `ready`，完整 revision 为 `e0e1db9879ace7e3f2e10f84578c4952ad86bdc8`；运行身份、源码 HEAD、目标 pin 一致，账本 `222|0221_opportunity_restriction_trigger_owner`。
- 从与运行版本同树的发布源运行 `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target cargo build -p linggan-worker --bin linggan-opportunity --locked`，输出 `Finished dev profile`，有 6 条编译警告。在本机库执行 `sync-comment-mentions` 两次，均返回 `sourceMemberships=0`、`inserted=0`、`updated=0`；对已有 ADHD 领域执行 `rebuild-cards --domain 00000000-0000-4000-8000-000000000001 --full`，输出 `cardsBuilt=0`、`changesDeferred=0`。`check-invariants` 输出 `totalViolations=0`、`incomplete=true`；I4、I5、I10 不可用。
- 实际浏览器打开 ADHD 评论研究：用户评论列表显示 18724 条，评论详情及所属作品区域可打开；用户问题页显示 `尚无通过归并核验且来源可读的问题`。同领域 `platform-time-report --tz Asia/Shanghai --periods 12` 对实际来源返回 6189 条合格评论、6188 条有平台时间，`timingViolations=0`；统计窗口和资格不同，不与页面总数直接对比。
- 本机当前研究问题定义、评论归属及机会卡均为 0。T1.5 接口和 T1.6／T1.7 页面尚未实现，故无法验收有内容的机会卡及完整页面业务链；不得把空重建和现有评论页称为机会卡业务验收。复核模型调用记录总数为 192，运行中及排队 AI 项为 0；未主动发起真实采集或模型外发，生产环境未迁移。

## 2026-11-15 T1.5 只读接口工作包

- 负责人确认合并 PR #591，并授权继续实施 T1.5；先一次完成接口代码和必要开发自检，独立 review 与测试审查留待后续。执行者 Codex，基线 `d0f2fbc90ad184470ac60880198e1a8b632f10a3`，分支 `codex/opportunity-t15-read-api`，worktree `.worktrees/opportunity-t15-read-api`。
- 范围为状态、机会列表、卡片和依据只读接口及其现有资格、血缘、开关和分页接线；不新增第二套问题身份、采集或模型逻辑。真实采集、模型外发、生产写入、本机运行库及生产环境迁移和部署均不在本次授权内。
- 实现：状态、机会列表、卡片和评论／作品／作者依据四个只读入口；开关关闭时状态接口仍返回 200，其余入口返回 `opportunity_card_disabled`。列表支持 `period=YYYY-MM-DD`、等级和供给状态筛选；依据保留协议分组信息，作品依据标为 `comment_mention`，不将其解释成已判断的供给。旧问题合并 ID 返回当前 ID 与 `redirectedFrom`。显式历史 `asOf` 返回 `opportunity_as_of_not_supported`，符合阶段 4 前约定。
- 来源与分页：复用卡片现有评论资格、当前来源限制、读取快照和问题血缘；读取卡片前按 §6.7 结构严格解码，拒绝多余字段。分页游标绑定查询和结果版本，结果变化时返回 `opportunity_page_changed`；游标签名只在进程内有效，服务重启后需从第一页重新读取。作品与评论依据读取目前先计算完整合格集合再分页，大数据量延迟和资源成本尚未实测，后续测试审查应覆盖。
- 定向验证（隔离合成数据；未接本机运行库）：
  - `bash /private/tmp/opportunity-t15-smoke.sh` → HTTP 快照／分页用例 `1 passed`，卡片来源／三类依据／筛选／跳转／撤回用例 `1 passed`，`T1.5 isolated HTTP and card proof passed`；专用容器和卷已删除。脚本实际执行的用例为 `cargo test -p linggan-api --locked -- --ignored --exact local_web::opportunity_api::tests::enabled_routes_return_cards_and_guard_changed_pages --test-threads=1` 和 `cargo test -p linggan-intelligence --test opportunity_metrics_postgres --locked -- --ignored --exact card::read_endpoints_share_card_sources_and_fail_closed_after_change --test-threads=1`。HTTP 用例已接入 `scripts/test-opportunity-postgres.sh`。（见 PROOF_INDEX #20）
  - `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target cargo test -p linggan-api --locked opportunity_api::tests -- --test-threads=1` → `3 passed; 0 failed; 1 ignored`；忽略的 PostgreSQL 用例已在上一条单独运行。
  - `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target cargo test -p linggan-intelligence --lib --locked opportunity::card::read_model::tests -- --test-threads=1` → `1 passed; 0 failed`，覆盖 P1 快照往返与额外身份字段拒绝。
  - `bash scripts/ci-preflight.sh origin/main` → `52 pass; 0 fail`，`Preflight passed; required module proofs and independent review remain separate.`
  - `rustfmt --edition 2024 --config skip_children=true --check apps/api/src/local_web.rs apps/api/src/local_web/opportunity_api.rs crates/intelligence/src/comment_study_catalog/cursor.rs crates/intelligence/src/opportunity.rs crates/intelligence/src/opportunity/card.rs crates/intelligence/src/opportunity/card/snapshot.rs crates/intelligence/src/opportunity/card/voices.rs crates/intelligence/src/opportunity/card/read.rs crates/intelligence/src/opportunity/card/read_model.rs crates/intelligence/tests/opportunity_metrics_postgres/card.rs` → exit 0；`bash -n scripts/test-opportunity-postgres.sh` → exit 0。
- 状态：代码实现和必要开发自检完成；独立 review、完整测试审查、远端 CI、合并、部署及真实页面／业务验收待后续。未执行本机运行库或生产环境迁移，未发起真实采集或模型外发。

## 2026-11-15 T1.5 审查修复工作包

- 负责人授权修复 PR #592 已报告的 P1 周期漏卡和 P2 分页性能、无关锁竞争、历史筛选解释问题；新发现只报告。执行者 Codex，现有工作树 `.worktrees/opportunity-t15-read-api`，分支 `codex/opportunity-t15-read-api`，起点 `78d0fb9560e9350b2968860236d3ae51cd27676e`。
- 严格时点、撤回限制、同一评论来源资格和协议组内指标不变；先补隔离回归，再完成修复、独立 review 和最终提交的远端 CI。本地运行库、生产迁移、真实采集和模型外发不在授权内。
- 修复：新增前向迁移 `0223_opportunity_card_period_index`，新建机会卡索引表，把当前指标表的周期、协议和等级作为卡片的同事务索引，列表按该索引筛选并以 `periodMatches` 说明命中组。索引与卡片 payload 共用指纹；旧程序更新卡片但未更新索引，或旧卡尚未重建时，周期筛选明确返回 `opportunity_period_snapshot_unavailable`。旧卡迁移后保留并排队重建；若旧版执行器消费队列但未写索引，新执行器会重新发现并排队。未重建前不伪造历史等级。
- 独立复审指出首版候选 0222 对已有表执行 `ALTER`，违反 D-005；该候选只曾在已销毁的隔离测试库执行，未进入任何运行库。现从迁移清单移除该候选，以新的 0223 创建机会卡自有表，不修改既有表；旧候选仍可从提交历史审计。
- 复审另指出旧执行器可能在新版启动追平后消费重建队列。自动执行器现于请求或指标周期到期时复用卡片重建的失配检测，重新排队后按原有防抖处理；独立审查已定点核对该调度与重建调用链，未独立运行测试。
- 依据分页复用现有资格与来源分类，按批扫描候选计算跨页指纹，仅对当前页调用完整来源／上下文读取；作者依据及周期列表只锁自身读取的卡片来源，评论／作品依据排除无关的模型调用表，同时保留运行时来源覆盖审计和撤回限制。
- 隔离回归：`bash /private/tmp/opportunity-t15-fix-red.sh` 在修复前输出 `period_filter` 的 `0 passed; 2 failed` 和作者锁用例的 `0 passed; 1 failed`；`bash /private/tmp/opportunity-t15-fix-smoke.sh` 重跑共 `11 passed; 0 failed`，覆盖增量重算、历史等级、未知／已知协议、旧卡升级与旧执行器消费队列后的恢复、锁、分页、标准卡片快照、自动调度与 HTTP API，专用容器和卷已清理。（见 PROOF_INDEX #21、#22）
- `bash /private/tmp/opportunity-t15-cross-smoke.sh` → 评论研究共享读取 `11 passed; 0 failed`；`bash scripts/test-local-runtime-schema.sh` → `Fresh and repeat runtime schema migration passed; retired tables absent.` 两者均使用专用合成 PostgreSQL 容器，容器和卷已清理。（见 PROOF_INDEX #23）
- `bash /private/tmp/opportunity-t15-perf-review-2c6u45a4/run.sh` → 同样的本机调试构建、单次合成样本，读取 1 条、997 条候选从审查时 7580 ms 降到 969 ms；19／98／498 条分别为 683／719／835 ms。候选摘要仍需全量扫描以校验跨页一致性，数字不是生产 SLA。（见 PROOF_INDEX #24）
- `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target cargo check -p linggan-api --locked` → `Finished dev profile`，exit 0；`bash scripts/ci-preflight.sh origin/main` → `52 pass; 0 fail`；按用户要求仅对本次修改的 Rust 文件执行 `rustfmt --edition 2024 --config skip_children=true --check`，exit 0。
- 末轮标准卡片测试首次遇到 `SourcesBusy`，按短锁规则重跑后 `1 passed; 0 failed`；真实调度入口的失配发现及到期选域专项 `1 passed; 0 failed`。
- 远端 Delivery `43813837722` 的机会卡 PostgreSQL 用例 `shadow_versions_avoid_existing_numbers_and_follow_current_changes` 失败：该历史升级测试主动移除 0217 卡片表，但新迁移 0223 依赖该表。测试装配已同步排除 0223，业务迁移与指标规则不变；`bash /private/tmp/opportunity-t15-shadow-compat-proof.sh` 隔离重跑 `1 passed; 0 failed`，专用容器和卷已清理。最终 CI 以最终 head 为准。（见 PROOF_INDEX #25）
- `cargo clippy -p linggan-intelligence --lib --locked --no-deps` → exit 101，48 项既有 `too_many_lines` 错误，位置均不在本次修改的函数；本次新增长函数已拆分。追加 `-- -A clippy::too_many_lines` 后 exit 0、42 条警告；不将此结果称为严格 Clippy 通过，既有问题未修改。
- 新迁移只在隔离测试中执行；未迁移或部署本机运行库与生产环境，未进行真实采集或模型外发。独立 review 和远端 CI 须针对 PR #592 的最终 head 核实，不沿用旧 head 的通过记录。

## 2026-11-16 T1.6 / T1.7 页面工作包

- 负责人授权一次实现机会首页、机会卡页面及现有只读接口接线，完成后统一 review 和测试；执行者 Codex，基线 `a343ba8f57ad0bc4194b63371a691be9592c1d5e`，分支 `codex/opportunity-t16-t17-page`，工作树 `.worktrees/opportunity-t16-t17-page`。
- 负责人答复 Q-43/Q-44：周对比由服务端按同一已知协议计算并标明不可比较；三个入口连接现有用户问题、证据库与创作者并保留领域。R4、R5、R10、D-042/043/045/062 仍生效。
- 本机运行服务与生产环境迁移、部署、真实采集和模型外发不在本次授权内；使用隔离合成数据验证，真实前端和业务验收不由合成证明代替。
- 实现：特性开关启用时显示机会首页和卡片详情；领域选择、三个现有任务入口、按协议分组、需求／供给／渠道、依据分页和原声来源均接入现有接口。周对比在服务端使用既有指标和上海自然周计算；缺少协议、数据或当前周卡片时显示不可比较。领域内卡片与依据读取复用既有事务和来源限制；领域不匹配返回 404。
- `cd apps/web && npm test` → `Test Files 172 passed (172); Tests 1788 passed (1788)`。首次全量测试发现新页面的三个尺寸未使用 LIDS 令牌，修正后完成上述全量重跑。`npm run typecheck && npm run lint && npm run lids:check` → exit 0，`LIDS sync: PASS`。
- `WEB_APP_PROOF_SCOPE=opportunity WEB_APP_PROOF_DIR=/private/tmp/opportunity-t16-t17-browser-final CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target scripts/test-web-app-postgres.sh` → `1 passed; 0 failed`；P1/P2/P3 均由手册合成数据生成并截图，三类依据经过真实 Axum 和隔离 PostgreSQL 读取；输出 `all synthetic reads passed; no writes or external requests`，容器和卷清理已验证。首页、P1/P2/P3 及其依据截图和合成报告保存于 `artifacts/private/opportunity-t16-t17-proof-20261116/`，不进入 Git。
- `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target cargo test -p linggan-intelligence --lib --locked weekly_comparison_requires_same_known_protocol_and_current_week -- --test-threads=1` → `1 passed; 0 failed`。`cargo test -p linggan-api --locked opportunity_api::tests -- --test-threads=1` → `3 passed; 0 failed; 1 ignored`；忽略的隔离 PostgreSQL HTTP 测试单独运行通过。`cargo test -p linggan-api --locked opportunity_entry_is_available_only_when_enabled -- --test-threads=1` → `1 passed; 0 failed`。
- `bash scripts/ci-preflight.sh origin/main` → `52 pass; 0 fail`。`node --test scripts/ci-select.test.mjs` → `21 pass; 0 fail`；新浏览器证明纳入现有真实链路及 CI 选择。改动 Rust 文件逐一执行 `rustfmt --edition 2024 --config skip_children=true --check` → exit 0；`git diff --check`、`bash -n scripts/test-web-app-postgres.sh` → exit 0。
- 页面墓碑文案由 React 测试覆盖；当前标准合成数据未生成真实墓碑原声，截图只证明 P1/P2/P3 标准数据展示。状态：实现与隔离验证完成，独立 review、最终提交的远端 CI、合并、运行环境部署和真实业务验收仍待进行。

### T1.6 / T1.7 独立审阅后的修正

- 独立审阅基线 `a343ba8f`、候选 `39a90f4f`，发现四项本工作包问题：重读或依据读取失败后旧原声仍可能可见；`k` 去重人数被标成评论条数；开关关闭时直接访问未显示“未启用”；卡片与依据版本交错后可能无法恢复。
- 已集中处理：卡片和依据重读期间隐藏旧正文，依据读取失败时隐藏卡片原声并要求重新读取；将 `k` 和 `n` 分别标明人数与评论数；关闭开关仍提供页面并显示“机会卡未启用”；依据缓存绑定卡片时点并在版本冲突后重置。未引入实时推送，页面保持开启且没有触发重读时，不会主动获知其他窗口发生的来源变化。
- `cd apps/web && npm run typecheck && npm run lint && npm test -- --run src/pages/opportunity/OpportunityPage.test.tsx` → `9 passed; 0 failed`；包括延迟重读、依据失败、版本交错与开关关闭。`cd apps/web && npm test` → `Test Files 172 passed (172); Tests 1793 passed (1793)`。
- `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target cargo test -p linggan-api --locked opportunity_entry_remains_available_when_disabled -- --test-threads=1` → `1 passed; 0 failed`。审阅增量 Rust 文件 `rustfmt --edition 2024 --config skip_children=true --check` → exit 0。
- `WEB_APP_PROOF_SCOPE=opportunity WEB_APP_PROOF_DIR=/private/tmp/opportunity-t16-t17-browser-reviewed CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target scripts/test-web-app-postgres.sh` → `1 passed; 0 failed`；P1/P2/P3、三类依据及隔离清理再次通过；私有截图已更新为审阅后页面。
- 后续状态：需对本次修正做独立增量复核，并核实最终提交的远端 CI；尚未合并、部署或进行真实业务验收。

- 对 `39a90f4f..19d918cf` 的独立增量复核确认人数标签、关闭开关直达和版本恢复已解决；同时指出首次读取依据挂起时，父级代表原声仍可能可见。现将依据状态提升为整张卡片共用：首次读取、重读、依据与卡片时点不一致时均隐藏代表原声；依据失败仍要求重新读取卡片。
- `cd apps/web && npm run typecheck && npm run lint && npm test -- --run src/pages/opportunity/OpportunityPage.test.tsx` → `10 passed; 0 failed`。`cd apps/web && npm test` → `Test Files 172 passed (172); Tests 1794 passed (1794)`。
- `WEB_APP_PROOF_SCOPE=opportunity WEB_APP_PROOF_DIR=/private/tmp/opportunity-t16-t17-browser-final-head CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/private/tmp/codex-opportunity-card-t1-01a1d4e2-target scripts/test-web-app-postgres.sh` → `1 passed; 0 failed`，P1/P2/P3 和三类依据读取通过，隔离容器和卷已清理；私有截图已更新。
- 对代码提交 `ccc73a1f` 的独立定点复核确认前述四项问题均已处理；复核未自行运行测试。依据重读成功后父级原声恢复的条件已静态核对，尚无该细节的单独断言。远端 CI 以 PR #597 最终提交的实际结果为准；合并、部署及真实业务验收不由本次测试推断。

## 2026-11-16 PR #597 合并与本机部署预检

- Mog 确认合并 PR #597 的 `d43bdc7e964a01b0be324fb6444844bb4a578e9e`，并要求本机部署与实际页面验证；本机运行库和生产环境迁移、真实采集、模型外发仍需另行授权。
- `gh pr merge 597 --merge --match-head-commit d43bdc7e964a01b0be324fb6444844bb4a578e9e` → exit 0；`gh pr view 597 --json state,mergedAt,mergeCommit,headRefOid` → `MERGED`，head `d43bdc7e`，merge commit `69adcef7799199e1ce61340f3c47230228c39670`。远端 main 已核验为该 merge commit；此前同一 head 的 Delivery #614 已通过。转 Ready 自动触发的 Delivery #621 以 GitHub 实际结果为准。
- 本机 PostgreSQL 只读账本对照目标迁移文件：账本 223 条、候选文件 223 个、缺少 `0223_opportunity_card_period_index` 1 个、已匹配迁移 checksum 不一致 0 个。0223 新建卡片周期索引，并将既有卡片加入重建队列；当前卡片和待处理变更均为 0。未执行迁移，也未运行会先停服务再因缺迁移拒绝启动的安装脚本。
- 当前 3001 的 API 与 AI 执行器运行于 `.worktrees/l1-media-image-cutover-3001`，源码 `bafb7d27554d539bf5febe3006e0b088c4f1884e`；该版本含未合入 main 的 `a49b37fb`、`bafb7d27` 图集改动。`git rev-list --left-right --count 69adcef7799199e1ce61340f3c47230228c39670...bafb7d27554d539bf5febe3006e0b088c4f1884e` → `24 2`。只读合并预览发现 `crates/evidence/src/material_reading/read.rs` 和 `scripts/local-runtime.sh` 冲突；本机库另有该运行版本的 0222 历史图集迁移。直接部署 main 会使当前图集功能暂时失效，故未覆盖运行版本。巡检和媒体 worker 保持 disabled；AI 执行器保持 enabled，只读查询时在途 model invocation 为 0。
- 只读统计：本机评论 32400 条，评论研究问题定义、归属、机会卡提及、指标、作者密度和卡片均为 0。即使部署成功，现有真实材料也只能先验证空状态；未通过真实采集、模型外发或写入合成业务数据制造卡片。
- 为评估重启副作用，只读查询 AI 控制：`global=true`、`executor=true`，有 2 个 task 控制开启；查询时无 pending 条目、无 running invocation。这是既有运行状态，不代表新外发获准；后续若切换服务，必须避免因恢复执行器触发未授权外发。
- 本记录工作树执行 `git diff --check` → exit 0；`bash scripts/ci-preflight.sh origin/main` → `52 pass; 0 fail`。
- 状态：PR 已合并；本机部署和实际页面／业务链路验收未完成。等待 Mog 决定是否先集成现有图集改动，并单独授权本机 0223 迁移；生产环境迁移、真实采集和模型外发均未执行。

## 2026-11-16 图集修复整合及本机发布准备

- Mog 确认先在独立分支整合本机现有的两项图集修复；整合 PR 的合并仍需单独确认。另授权仅对本机 Intelligence 库执行 0223；生产迁移、真实采集和模型外发未授权。分支 `codex/opportunity-t16-t17-local-delivery`，工作树 `.worktrees/opportunity-t16-t17-local-delivery`。
- 整合期间 main 已前进到 `1fc1fa344523df3ed543f62f0dab0d3a76c6ada4`，新增 0224。已合入当前 main 及现运行版本的 `a49b37fb`、`bafb7d27`，并在 fixture 与运行迁移清单中按 0222、0223、0224 顺序保留原文件和摘要；整合提交 `5ecd684b`。图集查询增加前置 CTE 后，创作者性能测试的查询匹配一并调整，提交 `2a7a3fd8`。
- 只读账本查询输出 0222 的摘要为 `fe708de1a048635688031fbdde4918b54985c2e01485e0b2ed384c8ca550acd2`，总计 223 条；0223、0224 均未入账。0224 新增内容深度理解字段及约束，并调整该任务的 Skill 要求，尚无本机运行库迁移授权；部署包含 0224 的当前 main 时不得自动执行它。
- `bash scripts/test-local-runtime-schema.sh` → `Fresh and repeat runtime schema migration passed; retired tables absent.`；仅在专用合成 PostgreSQL 中执行完整迁移顺序，测试容器和卷已移除。
- `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR=/private/tmp/opportunity-image-integration-01a1d4e2-target bash /private/tmp/opportunity-image-integration-proof-01a1d4e2.sh --integration-proof` → 图集 `13 passed; 0 failed`，素材读取 `7 passed; 0 failed`。该临时脚本基于仓库隔离 runner，仅使用合成库；首次准备时遗漏专用媒体目录，一项测试因此中止，补齐后上述两组通过。（见 PROOF_INDEX #26）
- 同一隔离回归中的创作者分页性能测试，在整合相关的图集 SQL 匹配修正后仍失败：既有 `current_reads` 断言得到 `0` 而期望 `1`；当前 main 的 SQL 已使用 `SELECT content.*`，断言仍匹配 `SELECT *`。该测试旧断言未在本工作包内扩展修复；因此不能将完整创作者回归称为通过。一次复用其他 worktree 编译目录的基线重跑可能复用了旧产物，不用于判定代码版本。
- `bash scripts/ci-preflight.sh origin/main` → `52 pass; 0 fail`；对改动的 Rust 文件执行 `rustfmt --edition 2024 --config skip_children=true --check`、`git diff --check` 与 `bash -n scripts/local-runtime.sh` 均为 exit 0。main `1fc1fa34` 的 Delivery `43870152072` 为 success；更早 `69adcef7` 的 Delivery `43843751226` 曾在选题浏览器测试失败，两个结果分别记录。
- 本机 3001 仍运行 `bafb7d27`，health 显示数据库 READY、readiness 和 web ready。本次尚未迁移本机或生产库，未部署、未启动真实采集、未进行模型外发；隔离回归和 CI 不能替代实际页面与业务验收。独立审阅与整合 PR 的最终 CI 以最终提交的实际结果为准。

### 图集版本裁定与整合验证

- 独立审阅发现：新图集未取得完整时，旧版本仍显示，但未提示新图未齐；现有编辑来源判定也可能不同于页面。Mog 确认方案 A：旧版本继续展示，明确提示新图未齐，查看与编辑采用展示版本，所有新图验证后切换。已同步 `docs/data-contracts/research-dossier.md`。
- 共用资料清单选择展示图片，覆盖信息通过 `image_update_pending` 表达未完成的新版本；目标检查据此标记素材不完整，前端复用该信息显示提示。读本选择、编辑与发布复用同一图片来源；对旧程序已提前选择新图的历史状态，读取可回到仍在展示的旧版选中读本。机会卡短锁与来源覆盖列表加入实际读取的历史图集表。
- 使用专用构建目录与合成 PostgreSQL 的 `/private/tmp/opportunity-image-integration-proof-01a1d4e2.sh --integration-proof` → 图集切换与旧读本编辑 `1 passed`、素材读取 `7 passed`、历史图集来源锁及覆盖 `1 passed`、目标检查 `4 passed`；专用容器和卷清理已验证。图集测试包含旧程序提前选择新读本的状态、旧版可编辑、新版齐全后切换及旧命令来源失效。（见 PROOF_INDEX #27）
- `cd apps/web && npm run typecheck && npm run lint && npm test -- --run src/pages/corpus/evidence/DossierReading.test.tsx --maxWorkers=1` → typecheck／lint exit 0，`Tests 27 passed (27)`。方案 A 实施之前的机会卡隔离页面链路 `WEB_APP_PROOF_SCOPE=opportunity ... bash scripts/test-web-app-postgres.sh` → `1 passed; 0 failed`，P1/P2/P3 及三类依据均由真实 Axum 和合成 PostgreSQL 读取；不能将该结果作为后续改动或本机部署的证明。
- 审阅另指出图集回填脚本仅检查 `PGDATABASE` 非空，并未确认连接目标为本机；使用 `--apply` 时可能写入所连接的远端数据库。该项只记录，未运行或修改脚本。完整创作者性能回归的既有 `current_reads` SQL 匹配不一致也未扩展修复。
- 最新只读远端检查发现 main 前进到 `6db818bd350ce71aada29c78e3b7cd44cf7db50b`（PR #602），未改动迁移目录、运行迁移清单或本次图集源文件；最终候选须以实际合入基线、审阅与 CI 为准。本机 0223 的授权仍有效；0224、本机部署和业务验收均未执行，生产迁移、真实采集及模型外发未授权。
- 整合候选 `324762e0bdadb99fc5e4ad13b3ce3799a965c17f` 已创建草稿 [PR #603](https://github.com/Himog0921/linggan-intelligence/pull/603)。`CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR=/private/tmp/opportunity-image-integration-01a1d4e2-target bash /private/tmp/opportunity-image-dossier-full-01a1d4e2.sh --integration-proof` → `13 passed; 0 failed`；隔离数据库、容器和卷已清理。（见 PROOF_INDEX #28）
- 独立增量审阅指出一个尚未修复的切换缺口：新图未齐期间，单页 OCR 可能先完成并存入 reading；由于当时没有被选中，整套新图齐全切换后，该已完成读本可能仍不显示，处理任务也不会自动重跑。当前切换测试通过手工模拟旧程序的选中记录验证历史恢复，不能证明新程序自然流程下该读本会被选中。按不循环修复的要求，该发现只报告；PR 保持草稿，不能声称方案 A 已完整验证或可合并。
- 同一增量审阅指出内容理解链尚未消费 `image_update_pending`：旧图仍在展示且新图未齐时，该消费者可能保存 `coverageMode=complete`，与已确认的覆盖语义不一致。该发现为静态审阅，未调用模型，也未在本轮扩展修复。
- 最终代码 `324762e0` 的 `WEB_APP_PROOF_SCOPE=opportunity WEB_APP_PROOF_DIR=/private/tmp/opportunity-image-integration-browser-final-01a1d4e2 WEB_APP_PROOF_NODE=/Users/moglenny/.nvm/versions/node/v24.13.0/bin/node CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR=/private/tmp/opportunity-image-integration-01a1d4e2-target bash scripts/test-web-app-postgres.sh` → `1 passed; 0 failed`，P1/P2/P3 卡片与三类依据的合成页面读取通过，隔离容器和卷已清理。此结果不覆盖上述识读选择和内容理解缺口。

### 已授权的两项集中修复

- Mog 授权仅修复上述两项图集问题，并在一次验证后报告。图集未齐时已完成的识读仍保存；新图集取得完整后通过既有读本选择规则接续该识读。旧图在等待期间的人工编辑保留在历史中。内容理解和材料就绪状态复用 `image_update_pending`，待更新期间不再标记完整。没有新增数据库迁移。
- `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR=/private/tmp/opportunity-image-integration-01a1d4e2-target bash /private/tmp/opportunity-image-final-fixes-01a1d4e2.sh --integration-proof` → 资料底稿 `14 passed`、媒体处理并发规则 `6 passed`、内容完整性 `1 passed`、素材读本 `7 passed`、机会卡快照历史图集锁 `1 passed`、目标检查 `4 passed`；均为 `0 failed`。脚本使用一次性合成 PostgreSQL 和目标检查的本地测试端点，末行 `RESEARCH-DOSSIER-V2 PostgreSQL proof cleanup verified; isolated database, container, volume, and any owned ledger assets were removed`。初次尝试因沙箱无权连接 Docker socket，输出 `PostgreSQL proof was not started`，未创建测试资源；取得权限后完成上述隔离测试。（见 PROOF_INDEX #29）
- `bash scripts/ci-preflight.sh origin/main` → `52 pass; 0 fail`；对改动 Rust 文件执行 `rustfmt --edition 2024 --config skip_children=true --check`，以及 `git diff --check` → exit 0。
- PR #603 的旧 head `95dd473e84cccfd963f3ecb51b464e875db84bcd` 的 [Delivery 43880360088](https://github.com/Himog0921/linggan-intelligence/actions/runs/43880360088) 最终为 failure：`ai / foundation-foundation` 的旧升级测试重复创建 `linggan_historical_image_inventory`；此项不属于本次两项修复授权，未修改。图集回填脚本连接目标校验和创作者性能测试的旧 SQL 匹配问题继续只记录，不扩大修复。
- `docker inspect --format '{{.State.Status}} {{.State.FinishedAt}}' linggan-intelligence-postgres-1` → `exited 2026-11-16T13:28:20.521019752Z`；`curl --noproxy '*' --silent --show-error --max-time 3 --output /dev/null --write-out 'health_http=%{http_code}\n' http://127.0.0.1:3001/health` → exit 28、`health_http=000`。数据库停止原因未知，本次未启动它。当前 0223 授权仍仅限本机，0224 未获授权；均未执行，本机部署和业务验收未完成。
- 独立增量复核 `95dd473e..dfc10cd8` 后，第一项只能证明已覆盖的顺序场景，仍有两处静态发现：① 新图 OCR 先领取、旧图随后编辑、OCR 再完成时可能不记录待接续标记，切换后读本仍不显示（P1）；② 两个新版图集交错时，较早新版的识读可能不记录待接续标记，先齐全后仍不显示（P2）。现有测试没有覆盖这两种顺序。
- 第二项仍有静态发现：旧材料在待更新前后均为 `partial` 时，材料身份可能不变，话题研究可能继续使用旧 Core，而覆盖统计将其标为 stale（P2）；首次图集未齐且没有旧图时，提示仍可能写“当前展示旧版本”（P3）。独立复核未运行上述场景，也未连接运行库或调用模型；按 Mog 要求只报告，不继续修复。
- 新增图片入库锁与机会卡短锁未发现直接锁循环，但待选读本较多时重复读取图集可能增加事务和锁持有时间，尚未测量。上述 `6 passed` 的媒体并发测试使用视频素材，未覆盖新增图片锁与 OCR 并发或机会卡签发竞争。`dfc10cd8` 的 [Delivery 43888272111](https://github.com/Himog0921/linggan-intelligence/actions/runs/43888272111) 已启动；最终结果须以该次及最终 head 的实际结果为准。

### 2026-11-16 PR #603 已知问题集中修复

- Mog 授权修复已报告的图集时序、内容资格、CI、回填目标和相关已知问题，并验证图片入库锁竞争；新发现只报告。对未完整图集的识读接续使用同一展示清单中的所有较新版本：旧图在识读开始后被编辑、两个新版交错以及相同图片字节保留人工内容，均有独立合成用例。批量接续复用同一时点的图集读取。
- 内容理解的 Core 读取与覆盖统计共用材料身份及就绪资格；首次未完整图集的提示不再断言有旧版。回填脚本要求显式 loopback IP、端口和普通数据库名，拒绝 service、hostaddr、连接串及 PGOPTIONS；目标参数由脚本显式传给 psql。loopback 本身不能证明端口没有转发到远端，实际应用仍需要单独核验目标及获得授权；本轮未运行回填。
- 修正历史写作升级测试的隔离基线，让 0222 在正向升级中只执行一次；没有更改迁移文件。修复已报告的创作者分页查询统计断言，并把该回归、内容资格回归和回填目标负例接入 CI 相关路径。
- 以 `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR=/private/tmp/opportunity-image-integration-01a1d4e2-target` 运行 `bash /private/tmp/opportunity-pr603-repair-proof.sh --integration-proof`（第二次）→ 底稿 `20 passed`、素材读本 `7 passed`、媒体并发 `6 passed`、创作者分页 `1 passed`、完整性单元 `1 passed`；随后内容资格测试因合成任务配置不足中止。补齐该测试夹具后，`bash /private/tmp/opportunity-pr603-remaining-proof.sh --integration-proof` → 内容资格 `1 passed`、快照锁 `4 passed`、历史写作升级 `1 passed`、目标检查 `4 passed`。两次测试均使用一次性合成 PostgreSQL，无真实模型外发，容器及卷清理已验证。（见 PROOF_INDEX #30、#31）
- `bash /private/tmp/opportunity-pr603-snapshot-proof.sh --integration-proof` → `4 passed; 0 failed`；实际图片入库先持锁时快照返回 `SourcesBusy`，快照来源表先持锁时图片入库等待并在释放后完成。底稿测试另验证入库与识读共同等待作品锁；20 页、19 条待接续识读的单次合成切换为 `1 inventory reads, 58 ms`，不是生产负载基准。（见 PROOF_INDEX #32）
- 另运行 `saved_core_drives_topic_queue_and_persisted_membership` → `0 passed; 1 failed`：既有 `topic_research_automation/tests.rs` 仍断言 4 个阶段，而当前 `CURRENT_TASKS` 和实际结果为 1。该断言不在此前报告的修复范围，按要求只记录。首次底稿测试使用缺少图片摘要的合成读本导致同图用例失败，修正夹具后底稿 20 项通过。
- `bash scripts/ci-preflight.sh origin/main` → Node `52 pass; 0 fail`，回填目标检查 `3 tests OK`；改动 Rust 文件的 `rustfmt --edition 2024 --config skip_children=true --check`、`git diff --check` 和相关 shell 语法检查通过。最终提交的独立审阅与远端 CI 状态以 PR 实际回执为准。
- 本机 0223 已获单独授权但本轮未执行；0224、生产迁移、真实采集和模型外发未获授权。本轮未部署或启动本机运行库。

### 2026-11-16 PR #603 合并与 3001 本机发布

- Mog 确认将新发现的 P2 留作技术债并合并 PR #603；合并提交 `07e1b1f66a9bfb86ca8b1911f4dcff3fb0099217`。P2 为静态审阅发现：不同作品使用相同图片字节时，识读编辑尚未证明材料化版本与当前作品一致，可能影响来源归属和限制传播；尚未通过 API 复现。未在本次发布中扩展修复。
- Mog 单独授权仅对本机 Intelligence 库执行 0224、0225；0223 已获授权。先停止旧 3001 与后台执行器，确认数据库身份为本机 `linggan_intelligence_dev`，加密备份的完整解密和 PostgreSQL 归档目录检查通过。
- `./scripts/local-runtime.sh migrate` → `0223_opportunity_card_period_index applied`、`0224_content_understanding_deep_v2 applied`、`0225_content_understanding_deep_outcome applied`。迁移后账本与 226 个迁移文件逐项核对：缺失 0、额外 0、哈希不符 0。
- 在独立的 3001 发布工作树构建并执行 `LINGGAN_RUNTIME_DIR=<独立发布工作树> zsh scripts/runtime/install.sh --target-sha 07e1b1f66a9bfb86ca8b1911f4dcff3fb0099217` → `迁移台账已是最新`、`revision 07e1b1f6 就绪`、`local-runtime` 已启动；`curl http://127.0.0.1:3001/health` → HTTP 200，数据库与前端版本均为 ready。巡检、媒体和 AI 执行器保持禁用；AI 原本启用，为避免未授权模型外发而临时禁用。
- 浏览器在 ADHD 领域打开机会首页，用户问题、作品依据、创作者三个入口均可到达，领域仍为 ADHD。`GET /api/local/opportunity/domains/<ADHD领域>/opportunities?includeWeeklyComparison=true&limit=1` → HTTP 200、`items=0`、`hasMore=false`；现有库无通过核验的问题与机会卡，无法验证真实卡片详情和依据分页。
- 迁移前后 `linggan_model_invocation` 总数均为 239、运行中 0；AI 批任务 pending/running 均为 0；`capture_package` 和 `local_discovery_package` 表计数均为 0。未触发真实采集或模型调用，未迁移生产库。[Delivery 43995181848](https://github.com/Himog0921/linggan-intelligence/actions/runs/43995181848) 对合并提交运行，14 个 job 均成功，工作流结论为 `success`。

## 2026-11-16 阶段 1 收口

- W0 基线 `f730df8ab50a36217a0c0073717d3c69000d8af0`；独立分支 `opportunity/phase1-closeout`。任务书 A1–A5 均为否；不迁移运行库、不进行真实研究、重建或外发、不推送。0223–0225 已在此前授权发布时执行。
- `bash scripts/test-opportunity-postgres.sh`：退出 0，25 组共 124 passed、0 failed，隔离容器和卷清理通过。`cd apps/web && npm run verify`：退出 0，172 个文件、1795 项测试通过。`cargo clippy -p linggan-intelligence -p linggan-worker --all-targets --locked`：退出 101，依赖 `linggan-evidence` 有 59 条既有 `too_many_lines` 错误，检查未到达机会卡目标代码。
- Q-46、Q-47、Q-48 已依负责人答复记录；W1 的事件未处理缺口需要如实保留。
- W1：卡片级 `flags` 是 `card/read_model.rs:14`；需求分组级是同文件的 `DemandGroup.flags`。单卡与列表在同一快照内批量读取卡片变更，只修改响应。Q-46：来源事件尚未转为变更队列时不显示该标记。`cargo test -p linggan-intelligence --test opportunity_metrics_postgres --locked -- --ignored --exact card::pending_change_is_a_read_only_stale_flag_for_card_and_list --test-threads=1` 使用隔离 PostgreSQL，退出 0、1 passed；`cd apps/web && npm test -- --run src/pages/opportunity/OpportunityPage.test.tsx` 退出 0、11 passed。改动的两个 Rust 文件 `rustfmt --edition 2024 --config skip_children=true --check` 退出 0。
- W2：新增前向迁移 0226，函数差异仅移动 `restricted` 分支并入队已有问题；未迁移运行库。`cargo test -p linggan-intelligence --test opportunity_postgres --locked -- --ignored --exact restricted_takes_precedence_over_unknown_work_author --test-threads=1` 在隔离库退出 0、1 passed；`bash scripts/test-local-runtime-schema.sh` 退出 0，输出 `Fresh and repeat runtime schema migration passed; retired tables absent.` 修改的 Rust 文件格式检查退出 0。函数差异：

```diff
          WHEN NOT candidate.in_primary THEN 'not_in_domain_primary'
-         WHEN candidate.work_author_external_id IS NULL THEN 'work_author_unknown'
-         WHEN candidate.comment_time_unknown THEN 'comment_time_unknown'
-         WHEN candidate.period_anchor_at IS NULL THEN 'period_anchor_missing'
-         WHEN candidate.first_observed_at IS NULL THEN 'observed_at_unparseable'
          WHEN EXISTS (
           SELECT 1 FROM linggan_material_comment_restriction restriction
           WHERE restriction.content_public_ref = candidate.content_ref
             AND restriction.comment_external_id = candidate.comment_external_id
             AND restriction.restricted_at <= p_as_of
          ) THEN 'restricted'
+         WHEN candidate.work_author_external_id IS NULL THEN 'work_author_unknown'
+         WHEN candidate.comment_time_unknown THEN 'comment_time_unknown'
+         WHEN candidate.period_anchor_at IS NULL THEN 'period_anchor_missing'
+         WHEN candidate.first_observed_at IS NULL THEN 'observed_at_unparseable'
```

- W3：`CardRebuildReport.flagCounts` 按卡片汇总提示，每张卡片对同一提示最多计一次。`cargo test -p linggan-intelligence --test opportunity_metrics_postgres --locked -- --ignored --exact card::<测试名> --test-threads=1` 在一次性 PostgreSQL 中分别运行 `pending_change_is_a_read_only_stale_flag_for_card_and_list`、`invariant_violations_prevent_metric_and_card_commits`、`quality_flags_track_missing_work_metadata`、`quality_flags_track_period_sample_thresholds`，均退出 0、各 1 passed。I7、I8 分别阻止两种重建，测试对比卡片和指标结果未变化。阈值从测试库的当前定义读取。Q-48 已确认阶段 1 的 `not_calibrated` 无反向条件。

| 提示或检查 | 产生位置 | 测试（`crates/intelligence/tests/` 下） | 状态 |
|---|---|---|---|
| insufficient_sample | `opportunity/card/groups.rs:75` | `opportunity_metrics_postgres/card.rs::quality_flags_track_period_sample_thresholds` | 新增 |
| no_baseline | `opportunity/card/groups.rs:78` | `opportunity_metrics_postgres.rs::standard_answers_protocol_groups_and_incremental_match` | 已有 |
| not_calibrated | `opportunity/card/context.rs:58` | `opportunity_metrics_postgres/card.rs::pending_change_is_a_read_only_stale_flag_for_card_and_list` | 新增；反向不适用 |
| period_anchor_missing、author_unknown_share_high | `opportunity/card/context.rs:60`、`:63` | `opportunity_metrics_postgres/card.rs::quality_flags_track_missing_work_metadata` | 新增 |
| collection_below_target、collection_volume_shift | `opportunity/card/context.rs:67`、`:81` | `opportunity_metrics_postgres/card.rs::quality_flags_track_period_sample_thresholds` | 新增 |
| collection_protocol_changed | `opportunity/card/context.rs:75` | `opportunity_metrics_postgres/card.rs::card_keeps_unknown_and_known_protocols_in_separate_groups` | 已有 |
| engagement_reference_missing | `opportunity/card/context.rs:84` | `opportunity_metrics_postgres/card.rs::card_uses_canonical_metrics_debounces_and_removes_withdrawn_voices` | 已有 |
| stale_read_model | `opportunity/card/read.rs:260`（锁范围修正后为 `:261`） | `opportunity_metrics_postgres/card.rs::pending_change_is_a_read_only_stale_flag_for_card_and_list` | 新增 |
| no_eligible_comments、区间为空 | `opportunity/problem_metrics/calculate.rs:138` | `opportunity_metrics_postgres.rs::standard_answers_protocol_groups_and_incremental_match` | 已有 |
| I7、I8 不变量 | `opportunity/invariants.rs` | `opportunity_metrics_postgres/card.rs::invariant_violations_prevent_metric_and_card_commits` | 新增 |

- W4：历史记录发现 32 次临时脚本引用，已逐条索引；已有 17、新增 0、无法复现 2、待补 13。索引按原记录逐条登记，待补项未宣称已证明，见 [PROOF_INDEX](PROOF_INDEX.md)。

- W7：按任务书记录 Q-45，阶段 1 暂不改变提及率口径；同时记录负责人已答复的 Q-49，限定 Clippy 的依赖告警处理。`rg -n '^## Q-(45|49)' docs/opportunity/QUESTIONS.md` 可定位两条记录。

- W8：准备 G1 任务和记录表，真实卡片、授权、不变量与关闭态回归仍为前提；通过标准由负责人填写。`rg -n '阻塞|3–5|通过标准|check-invariants' docs/opportunity/G1.md` 可核对准备包；未对运行库执行检查。

- W9：编写第一张真实卡路径，标出 A1–A4 均待授权、真实研究可能接收的材料、单条研究的三个阶段和全局同步影响。`rg -n '待授权|3N|没有领域参数|totalViolations' docs/opportunity/FIRST_CARD_RUNBOOK.md` 可核对；未迁移、研究、同步、重建或打开开关。

- W5：新增 `scripts/check-opportunity-clippy.mjs` 并接入 AI foundation CI；按 Q-49 将既有 lint 错误限制为警告，机会卡目标路径的警告仍严格失败，编译失败也失败。`node scripts/check-opportunity-clippy.mjs` → exit 0，`Opportunity diagnostics: 0; other diagnostics: 848; cargo exit: 0`；非目标诊断只汇总。`node --test scripts/check-opportunity-clippy.test.mjs scripts/ci-select.test.mjs` → exit 0，25 passed、0 failed。只拆分目标路径的长函数、测试阶段，保留一套业务逻辑；最终完整回归见 W6。改动 Rust 文件的 `rustfmt --edition 2024 --config skip_children=true --check` → exit 0。

- W6（进行中）：D-066 使 2 条撤回评论从 `comment_time_unknown` 转为 `restricted`，修正旧断言；历史影子升级夹具同步排除依赖卡片表的 0226；HTTP 合成夹具模拟完成重建后清除待处理队列。`bash scripts/test-opportunity-postgres.sh` 在开关未设置且使用一次性 PostgreSQL 时重跑 → exit 0，25 组共 129 passed、0 failed，隔离资源清理通过。`bash scripts/test-local-runtime-schema.sh` → exit 0，`Fresh and repeat runtime schema migration passed; retired tables absent.` `cd apps/web && npm run verify` 首次 1 failed、1795 passed：工作台“换一批”用例未找到按钮；该项单独重跑 1 passed，完整重跑 exit 0、172 文件和 1796 项通过，首次失败原因未确定。`node --test scripts/ci-select.test.mjs scripts/check-opportunity-clippy.test.mjs` → exit 0、25 passed。CI 选择器因工作流改动选择全部六类，其他合成链路仍在执行。
- W6 回归过程：首轮 `comment_published_basis_uses_platform_time_and_never_falls_back` 因 D-066 旧分类断言失败（该组 12 passed、1 failed）；第二轮 `shadow_versions_avoid_existing_numbers_and_follow_current_changes` 因历史夹具缺少对 0226 的排除失败（该组 44 passed、1 failed）；第三轮 API 快照因夹具保留待处理队列失败（该组 0 passed、1 failed）。修正后目标历史升级和 API 测试各 1 passed，第四轮完整隔离回归 129 passed、0 failed。以上失败均为本次规则接入后的测试期望或夹具差异。
- W6 自查发现 W1 将待重建队列加入共享卡片锁集合后，创作者依据也会被无关队列写入阻塞。隔离测试 `card::creator_evidence_does_not_lock_the_card_change_queue` 修正前 exit 101、0 passed / 1 failed（`SourcesBusy`），收窄创作者依据锁集合后 exit 0、1 passed；卡片与列表仍读取队列。随后补充卡片与列表应等待同一队列的断言，需在最终全量回归再次验证。
- 扩展后的 `card::creator_evidence_does_not_lock_the_card_change_queue` 在隔离 PostgreSQL 再次执行 → exit 0、1 passed；同一队列写锁下创作者依据成功，而卡片与列表按既有快照规则返回 `SourcesBusy`。最终完整回归需包含该新增用例。
- 锁范围边界：卡片和列表读取为获得同一快照而锁定变更队列；队列有并发写入时可返回 `SourcesBusy`。该行为有隔离测试，真实运行负载与权限尚未验证。
- 锁修正后 `node scripts/check-opportunity-clippy.mjs` → exit 0，`Opportunity diagnostics: 0; other diagnostics: 848; cargo exit: 0`；最终完整测试仍需按修正后的代码重跑。
- 隔离资源边界：仓库内完整 runner 报告其专用容器和卷已清理。本次部分定向测试通过临时容器执行时未显式移除镜像创建的匿名卷；Docker 保留事件已轮转，无法可靠地将遗留卷与本次容器逐一关联。为保护其他工作，未删除无法确认归属的卷。

- W6 首轮附加 CI：选择器因工作流修改选择全部六类。以下脚本均在隔离合成环境退出 0；数字为日志中 Cargo 测试组汇总，不含脚本内 Python 或浏览器子步骤。AI 基础脚本首次输出通过和清理成功，但汇总 shell 使用了保留变量而退出；已单独重跑并取得 exit 0。部分首轮脚本早于队列锁范围修正，最终代码以 W10 复验为准。

| 命令 | Cargo 测试组 | 通过 | 失败 |
|---|---:|---:|---:|
| `bash scripts/test-research-dossier-postgres.sh --ai-foundation` | 6 | 58 | 0 |
| `bash scripts/test-research-dossier-postgres.sh --ai-service` | 8 | 36 | 0 |
| `bash scripts/test-research-dossier-postgres.sh --ai-install` | 2 | 15 | 0 |
| `bash scripts/test-research-dossier-postgres.sh --ai-readonly` | 3 | 16 | 0 |
| `bash scripts/test-ocr-recognition-postgres.sh --purge-only` | 1 | 4 | 0 |
| `bash scripts/test-ocr-recognition-postgres.sh --reading-only` | 1 | 7 | 0 |
| `bash scripts/test-ocr-recognition-postgres.sh --browser` | 2 | 11 | 0 |
| `bash scripts/test-comment-study-productization-postgres.sh` | 11 | 31 | 0 |
| `bash scripts/test-content-workbench-postgres.sh` | 8 | 115 | 0 |
| `bash scripts/test-content-workbench-postgres.sh --browser` | 1 | 1 | 0 |
| `bash scripts/test-collection-single-run-postgres.sh` | 7 | 24 | 0 |
| `bash scripts/test-research-dossier-postgres.sh --dossier-input` | 11 | 65 | 0 |
| `bash scripts/test-research-dossier-postgres.sh --dossier-ui` | 2 | 2 | 0 |
| `bash scripts/test-web-app-postgres.sh` | 11 | 21 | 0 |

- 其他关联检查：`cargo test -p linggan-contracts --lib --locked` → 25 passed；`cargo test -p linggan-intelligence --lib --locked` → 399 passed、19 ignored；`cargo test -p linggan-evidence --lib --locked` → 194 passed、1 ignored；`npm --prefix apps/pi-adapter test` → 73 passed；离线预览浏览器 `offline_preview_browser_main_path` → 1 passed；`npm --prefix apps/web test -- src/pages/topics` → 124 passed。上述命令均 exit 0，模拟服务仅使用本地回环。
- W6 锁修正后的 `env -u LINGGAN_OPPORTUNITY_CARD bash scripts/test-opportunity-postgres.sh` → exit 0、25 组 130 passed、0 failed、0 ignored，输出 `Opportunity PostgreSQL proof passed` 和隔离资源清理确认。与 W0 相比没有新增失败；最后一轮所有 CI 选择项以 W10 的结果为准。

- W10：复核 [PROOF_INDEX](PROOF_INDEX.md) 共 32 条：28 条已有仓库内对应测试、4 条历史时序或性能结果无法按原环境复现、0 条待补。对图集记录以 `git show 5ecd684b` 逐名对照，原底稿 13 项和素材读取 7 项均保留在当前测试集中。补齐文档状态头和总索引，更新 HANDOFF §7 并标明历史环境信息；`flagCounts` 汇总重建结果，读取时才产生的 `stale_read_model` 不写入该报告。最终整轮复验结果另记如下。
- W10 最终复验开始：`env -u LINGGAN_OPPORTUNITY_CARD bash scripts/test-opportunity-postgres.sh` → exit 0，25 组 130 passed、0 failed、0 ignored；输出 `Opportunity PostgreSQL proof passed`，专用容器和卷清理已确认。其余命令仍在串行运行，结果以下续记录为准。

- W10 最终复验：代码基准 `86f76b27`；关闭机会卡开关，隔离数据库和合成数据，`RUST_TEST_THREADS=1`、`CARGO_BUILD_JOBS=2`，无真实采集或模型调用。下列结果均为最后一次执行；相比 W0 新增失败为 0。完整 runner 自报专用容器和卷清理通过。

| 命令 | 退出码 | 输出 |
|---|---:|---|
| `env -u LINGGAN_OPPORTUNITY_CARD bash scripts/test-opportunity-postgres.sh` | 0 | 25 组 130 passed、0 failed、0 ignored；隔离资源清理通过 |
| `bash scripts/test-local-runtime-schema.sh` | 0 | Fresh and repeat runtime schema migration passed; retired tables absent. |
| `npm --prefix apps/web run verify` | 0 | 172 文件、1796 passed、0 failed |
| `node --test scripts/ci-select.test.mjs scripts/check-opportunity-clippy.test.mjs` | 0 | 25 passed、0 failed |
| `node scripts/check-opportunity-clippy.mjs` | 0 | Opportunity diagnostics: 0; other diagnostics: 848; cargo exit: 0 |
| `bash scripts/test-research-dossier-postgres.sh --ai-foundation` | 0 | 6 组，58 passed、0 failed、0 ignored |
| `bash scripts/test-research-dossier-postgres.sh --ai-service` | 0 | 8 组，36 passed、0 failed、0 ignored |
| `bash scripts/test-research-dossier-postgres.sh --ai-install` | 0 | 2 组，15 passed、0 failed、0 ignored |
| `bash scripts/test-research-dossier-postgres.sh --ai-readonly` | 0 | 3 组，16 passed、0 failed、0 ignored |
| `bash scripts/test-ocr-recognition-postgres.sh --purge-only` | 0 | 1 组，4 passed、0 failed、0 ignored |
| `bash scripts/test-ocr-recognition-postgres.sh --reading-only` | 0 | 1 组，7 passed、0 failed、0 ignored |
| `bash scripts/test-ocr-recognition-postgres.sh --browser` | 0 | 2 组，11 passed、0 failed、0 ignored |
| `bash scripts/test-comment-study-productization-postgres.sh` | 0 | 11 组，31 passed、0 failed、0 ignored |
| `bash scripts/test-content-workbench-postgres.sh` | 0 | 8 组，115 passed、0 failed、0 ignored |
| `bash scripts/test-content-workbench-postgres.sh --browser` | 0 | 1 组，1 passed、0 failed、0 ignored |
| `bash scripts/test-collection-single-run-postgres.sh` | 0 | 7 组，24 passed、0 failed、0 ignored |
| `bash scripts/test-research-dossier-postgres.sh --dossier-input` | 0 | 11 组，65 passed、0 failed、0 ignored |
| `bash scripts/test-research-dossier-postgres.sh --dossier-ui` | 0 | 2 组，2 passed、0 failed、0 ignored |
| `bash scripts/test-web-app-postgres.sh` | 0 | 11 组，21 passed、0 failed、0 ignored |
| `cargo test -p linggan-contracts --lib --locked -- --test-threads=1` | 0 | 1 组，25 passed、0 failed、0 ignored |
| `cargo test -p linggan-intelligence --lib --locked -- --test-threads=1` | 0 | 1 组，399 passed、0 failed、19 ignored |
| `cargo test -p linggan-evidence --lib --locked -- --test-threads=1` | 0 | 1 组，194 passed、0 failed、1 ignored |
| `cargo test -p linggan-evidence --test ocr_adoption --locked -- --test-threads=1` | 0 | 1 组，50 passed、0 failed、0 ignored |
| `cargo test -p linggan-worker --bin linggan-media-worker --locked -- --test-threads=1` | 0 | 1 组，4 passed、0 failed、0 ignored |
| `cargo test -p linggan-worker --bin linggan-research-dossier --locked -- --test-threads=1` | 0 | 1 组，2 passed、0 failed、0 ignored |
| `cargo test -p linggan-worker --bin linggan-opportunity --locked -- --test-threads=1` | 0 | 1 组，2 passed、0 failed、0 ignored |
| `cargo test -p linggan-intelligence --test note_analysis_contract --locked -- --test-threads=1` | 0 | 1 组，10 passed、0 failed、0 ignored |
| `cargo test -p linggan-intelligence --test note_interpretation_offline --locked -- --test-threads=1` | 0 | 1 组，22 passed、0 failed、0 ignored |
| `cargo test -p linggan-api --bins --locked -- local_web::offline_preview_tests --test-threads=1` | 0 | 1 组，1 passed、0 failed、1 ignored |
| `cargo test -p linggan-api --bins --locked offline_preview_browser_main_path -- --ignored --nocapture --test-threads=1` | 0 | 1 组，1 passed、0 failed、0 ignored |
| `cargo test -p linggan-api --bins --locked -- local_web::web_app_tests local_web::corpus_shell_api local_web::evidence_ local_web::content_workbench_sources_api::tests --test-threads=1` | 0 | 1 组，29 passed、0 failed、5 ignored |

- 其他最终复验：`npm --prefix apps/pi-adapter test` → exit 0、73 passed；`npm --prefix apps/web test -- src/pages/topics` → exit 0、15 文件 / 124 passed；`node scripts/check-web-react-boundary.mjs` → exit 0，`node --test scripts/check-web-react-boundary.test.mjs` → exit 0、1 passed；`npm --prefix apps/web run lids:verify` → exit 0、5 passed；`python3 -B scripts/runtime/tests/test_ai_guard.py MigrationRegistry` → exit 0、1 passed。
- `LINGGAN_WEB_NODE=<node> bash scripts/runtime/prepare-web.sh --build 86f76b27` 连续两次及 `LINGGAN_WEB_NODE=<node> bash scripts/runtime/prepare-web.sh --check 86f76b27` 均 exit 0，输出 `web: React build for revision 86f76b27 ready`；仅在本 worktree 构建。改动的 Rust 文件逐一执行 `rustfmt --edition 2024 --config skip_children=true --check` → exit 0。`bash scripts/ci-preflight.sh f730df8ab50a36217a0c0073717d3c69000d8af0` → exit 0。
- W6/W10 的完整最终复验全部退出 0；前述首次工作台失败及其重跑结果仍保留，原因未确定。定向 Clippy 的 848 条为非目标诊断汇总，不代表全仓无告警。运行库和生产的不变量未执行，G1 真实任务未开始。

- 最终主线核对：`git ls-remote origin refs/heads/main` → `11389187177321e8b4ed4ed8f53f09d09cbc5f2c`；`git merge-base --is-ancestor f730df8ab50a36217a0c0073717d3c69000d8af0 11389187177321e8b4ed4ed8f53f09d09cbc5f2c` → exit 0。与基线相比主线改动 13 个文件、与本分支改动重叠 0；主线迁移仍止于 0225，0226 编号未冲突。最终测试在原基线上的代码 `86f76b27` 执行，未声称在新主线整合后通过。最终文档检查前 `bash scripts/ci-preflight.sh f730df8ab50a36217a0c0073717d3c69000d8af0` → exit 0，输出 `Preflight passed; required module proofs and independent review remain separate.`

## 2026-11-17 阶段 1 审查问题修复

- 首页直接显示服务端卡片级质量标记；列表指纹纳入待重建状态，状态在翻页之间变化时沿用 `PageChanged`。补充 0225 有数据的机会卡迁移升级、重建和队列锁释放恢复测试。原 0226 编号下 `env -u LINGGAN_OPPORTUNITY_CARD bash scripts/test-opportunity-postgres.sh` → exit 0、25 组 132 passed / 0 failed，专用数据库、容器和卷清理通过；`npm --prefix apps/web run verify` → exit 0、172 文件 1797 passed；`node scripts/check-opportunity-clippy.mjs` → exit 0、机会卡诊断 0、其他诊断 952。
- 修复期间远端 main 前进到 `3d16debdd4a3223181cb9a77c50f0f84b9c3d944`，占用 0226 为 `0226_ai_connection_billing_pause`。机会卡迁移此前未应用于运行库，按前向迁移规则重排为 0227，内容哈希不变；历史 0226 测试记录保留。整合 main 后需重新验证 0226→0227 有数据升级及运行登记。未执行运行库或生产迁移。
- 整合 main 后，`bash scripts/test-local-runtime-schema.sh` → exit 0，`Fresh and repeat runtime schema migration passed; retired tables absent.`；`env -u LINGGAN_OPPORTUNITY_CARD bash scripts/test-opportunity-postgres.sh` → exit 0、25 组 132 passed、0 failed，专用数据库、容器和卷清理通过；其中 `card::exclusion_upgrade_requeues_existing_cards_and_rebuilds_counts` 覆盖 0226→0227 已有卡片升级，`card::list_cursor_restarts_when_pending_card_state_changes` 覆盖翻页队列变化。队列锁测试另覆盖释放后读取恢复。`npm --prefix apps/web run verify` → exit 0、173 文件 1807 passed；`node scripts/check-opportunity-clippy.mjs` → exit 0，目标诊断 0、其他诊断 957；`bash scripts/ci-preflight.sh origin/main` → exit 0。上述均在本地隔离环境，无运行库写入。

## 2026-11-22 机会首页核查与默认领域

- 对本机 3001（运行版本 `1e5ccf05`）进行只读核查：ADHD 机会列表共 53 张卡、106 个协议分组；本次读取全部不可比较（未知协议 53、本周提及率不可用 53）。卡片变更队列和来源事件队列均为 0。首屏将其他观察收起，真实卡片及一条评论依据可打开；供给未评估，大量作者姓名未知。
- 在独立分支 `codex/opportunity-default-adhd` 中，仅为机会页补充无领域参数时的 ADHD 默认选择；显式领域仍优先，未找到唯一 ADHD 时保留手动选择。未部署，未运行迁移、真实采集或模型外发。
- 实际验证：`npm run test -- src/pages/opportunity/OpportunityPage.test.tsx` → 1 个文件、15 项通过；`npm run typecheck` → exit 0；`npx eslint src/pages/opportunity/OpportunityPage.tsx src/pages/opportunity/OpportunityPage.test.tsx` → exit 0；`npm run build` → exit 0、653 个模块，存在字体运行时解析及大包提示；`bash scripts/ci-preflight.sh origin/main` → exit 0，`Preflight passed; required module proofs and independent review remain separate.`

## 2026-11-22 机会页面可用性修复

- 工作包：机会首页、详情和机会页专属面包屑的展示/交互修正。默认选择 ADHD 时保留显式领域；首页直接展示其他观察，按协议分组并保留不可比较说明；作者预览按服务器原顺序逐组展示，完整列表可展开，不变更业务指标、来源资格或协议规则。
- 候选前端独立运行于 loopback，读取 3001 的现有数据：无参进入解析 ADHD；首屏 100 个协议组直接可见；面包屑计算色为 `rgb(213, 210, 221)`；详情真实样例默认展示 14 位作者，展开至 370 位，收起回到 14 位。只做页面只读交互，未迁移、真实采集或模型外发。
- `bash scripts/ci-preflight.sh origin/main` → exit 0，54 项检查通过；`impeccable detect --json` → `[]`；`npm run test -- src/pages/opportunity/OpportunityPage.test.tsx` → 1 文件、17 项通过。完整前端验证与独立审阅另行记录在 PR，不以该候选页面访问冒充部署或业务验收。
- 独立规格与工程审阅基线 `1e5ccf05`、候选 `79557dec`：发现列表翻页入口过远、作者展开缺少组别与状态、暗底焦点对比不足；本次一起修正。候选页实测顶部翻至第 2 页的 3 个问题，键盘焦点实际颜色 `rgb(255, 255, 255)`，作者控件可读出所属协议、展开状态和受控列表。
- 增量回归：`npm run test -- src/pages/opportunity/OpportunityPage.test.tsx` → exit 0、1 文件 18 项通过；`bash scripts/ci-preflight.sh origin/main` → exit 0、54 项通过。未执行迁移或触发真实采集及模型外发。
- 完整前端验证：`npm run test -- --maxWorkers=2` → exit 0、173 文件 1812 项通过；`npm run build` → exit 0。默认并行首轮多个其他页面用例出现超时后被中止，原因未确定。
- 远端 Delivery `45128452889` 的机会卡浏览器证明因仍查找已删除的“查看本页其他观察与不可比较项”按钮而失败；同步更新证明脚本，改为直接等待其他观察表格可见。复验结果以 PR 对应最新提交的 CI 为准。

## 2026-11-24 机会首页滚动与展示优化

- 桌面机会页工作区原先未约束自身高度和滚动，长列表被外层固定壳裁切；为首页和详情共同的工作区启用滚动。任务入口保持首屏紧凑排列，列表表头、行反馈、分页间距与北京时间显示按现有设计令牌调整；数据和指标口径不变。
- 独立前端预览只读访问本机 3001 的已有数据：工作区内容高度 13954、可见高度 704；滚轮滚至底部时 `scrollTop=13250`，底部翻页可见。底部下一页显示 3 个问题，工作区回到顶部。未改变运行服务、运行库或触发采集及模型外发。
- 独立审阅发现窄桌面表格横向滚动条位于长表底部；已在表格宽度不足时提供顶部左右查看入口，并补 1024px 方向切换验证。
- `npm run test -- src/pages/opportunity/OpportunityPage.test.tsx` → 18 passed；`npm run typecheck` 和 `npm run lint` → exit 0；`bash scripts/ci-preflight.sh origin/main` → 54 passed。`WEB_APP_PROOF_SCOPE=opportunity ... bash scripts/test-web-app-postgres.sh` → 1 passed，合成样本涵盖滚轮和依据读取，隔离资源清理通过；最终代码以 PR 对应提交和后续检查为准。

## 2026-11-24 机会页与主题图谱整合发布

- PR #649 合并为 `a4e1c8b3`；为保留并行任务已部署的主题图谱修复 `29bc224b`，按用户确认先完成图谱并通过 PR #651 整合，当次合并主线 `1110844b`。整合候选 `62ceb333` 的 Delivery `45560660611` 全部所选任务通过，合并树与该候选一致；PR #649 的 Delivery `45547887166` 通过。
- 本机 3001 使用独立发布源的受控切换脚本：部署前零活动采集租约、非终态工单和运行中的 AI 项；部署回执输出 `revision=1110844b`、`readiness=ready`、媒体进程 PID 16367 不变、AI 执行器未加载。前后模型调用总数均为 3927；迁移账本与 241 个文件及 SHA-256 一致，没有执行迁移。
- 真实 3001 浏览器：无参进入 ADHD，首页 50 个问题/100 个协议行；滚轮到列表底部（`scrollTop=13250`、`max=13250`），底部分页显示下一页 3 个问题；卡片详情及评论依据可读取。`curl` 健康检查返回 web、数据库和 readiness 均 ready；主题图谱摘要 HTTP 200，耗时 25.447476 秒，单次计时不代表性能分位数。
- 具体部署输出同时保存在 PR #649。生产迁移、真实采集和模型外发未执行；主题图谱冷读取性能及历史来源受限问题仍需后续处理。

## 2026-12-07 v2 交接包落库（V0.3 不依赖裁定的部分）

- 新增 [playbook-v2.md](playbook-v2.md)（草案，待 V0.1 裁定）与 [v2-demo/](v2-demo/README.md)（前端定稿演示 1796623632-b50b，只作参考，不进构建、不进测试）；旧 playbook.md 顶部注明“v1，阶段 D 完成后归档”，正文未改；HANDOFF.md 新增 §0 v2 阅读顺序；docs/README.md 登记两项入口。
- 交接包的演示构建脚本依赖 esbuild，但 `apps/web` 当前依赖（Vite 8.3.4）里没有 esbuild；改为调用 `apps/web/node_modules` 的 Vite 与 React 插件，页面外壳 `index.html` 从 `dist/` 移到演示目录，字体直接引用 `apps/web/public/fonts/lids/`。`docs/opportunity/v2-demo/dist/` 加入 `.gitignore` 并登记到生成物登记册。
- 实际验证：`node docs/opportunity/v2-demo/build.mjs` → exit 0；Chromium 1440×900 打开首页与 `#o1` 详情页，控制台错误 0；临时 tsconfig 对演示源码做 `tsc` → exit 2，全部为 `noUncheckedIndexedAccess` 的“可能为 undefined”，无组件接口不匹配（已写入 v2-demo/README.md，复刻时处理）；`bash scripts/ci-preflight.sh origin/main` → exit 0。
- 仍未完成：V0.3 的字段级接口定义依赖 V0.1 裁定；V0.1（负责人）和 V0.2（本机只读核实，需要本机库）未开始。未运行迁移、真实采集或模型外发。

## 2026-12-07 F1 共享样式修正（部分完成）

- 分类：按 [component-sync.md](../design/lids/component-sync.md) 声明为 implementation_fix。`CreatorDialogs.module.css` 的 `.body :is(input:not(...), select)` 同时排除 radio，单选框不再被拉成整行 40px；文本输入与下拉不变。该样式不在 LIDS 组件指纹输入内（C09/C16 等），未改正式 JSON、Token 或组件合同，所以没有运行 `lids:record`，`lids:check` 随构建通过。
- 受影响：仓库内只有“加入观察目标”对话框（`CreatorJoinDialog`）在该样式下使用单选框；机会卡 v2 演示里的 `.dialog input[type='radio']` 页面补丁在复刻时可以去掉。
- 实际验证：用真实 `CreatorJoinDialog` 组件的隔离页面（合成作者，无接口调用）在 Chromium 1024×768 测量两个单选框，修正前 13×40px，修正后 13×13px，控制台错误 0；前后截图保存在本次会话的临时目录，不入 Git。`npx vitest run src/pages/corpus/creators` → 15 个文件、238 项通过；`npm run lint` → exit 0；`npm run build`（含 `lids:check`）→ exit 0。
- 未做：读数条与分段条的共享组件申请。[component-promotion.md](../design/components/component-promotion.md) 第 1 条硬门要求“已在第二个独立页面被验证”，而 v2 页面目前只是演示、尚未在 `apps/web` 实现；申请改在 A6/A7 落地后提交，届时两者先按 playbook-v2 放在页面内实现。

## 2026-12-07 V0.1 负责人裁定落库

- 负责人在对话中同意执行 Agent 对 8 件事的全部建议，写入 DECISIONS.md D-071 至 D-078：独立入口并定位为选题池来源；供给复用主题图谱 §8.3（以 V0.2 第 3 项核实为前提）；删除提及率与协议分组、时点回放推迟，并列出受影响的旧决定编号；阈值引用 DEC-0009；最低探索比例与初始份额每周 8 个、冷却 4 周、份额上限 20%；熔断线；系统出完整草稿、运营手动发布；首版只服务 ADHD。
- 同步：DEC-0009 加注机会卡来源的拍板口径；QUESTIONS.md 的 Q-45 标为不再适用；playbook-v2 勾选 8 件事并注明编号，参数个数统一为 8 个，补充命中率分母与命中问题的去向，GA 门槛加入纠正率条件。
- V0.1 验收核对：8 件事各有一条 D 记录；参数都有数值和单位；QUESTIONS.md 没有与这 8 件相关的未答问题。
- 仍未完成：V0.2（需要本机库只读核实）；V0.3 的字段级接口定义。本次只改文档，未改代码、未运行迁移、未外发。

## 2026-12-07 V0.2 本机只读核实

- 以未合并的 PR #708 为规格基线，在独立分支 `codex/opportunity-v02-recon` 核实六项本机事实。查询、输出和口径见 [RECON §8](RECON.md#8-v2-补充勘察)。只在只读 PostgreSQL 会话执行 SELECT，无代码修改、真实库写入、迁移、采集、模型外发或告警发送。
- 实际验证：`docker exec -i … psql -X -v ON_ERROR_STOP=1 …` → exit 0，六项核实及补查返回聚合。ADHD 已核验 37 个、37 个有未撤回原声；快照需求侧计算三次均排出 37 张，耗时 328.133–348.522 ms。
- A1 可使用评论研究的原生合并解析路径。本机合并边和创作备选均无真实样例。B1 暂停，依 D-072 先补「新建带引文校验的匹配任务」卡。发布回流核实到下游链路，完整备选链路待真实记录。
- `bash scripts/ci-preflight.sh origin/main` → exit 0，Node 54 项、Python 3 项通过，状态机核对 17 列和 1 个枚举。

## 2026-12-07 V0.3 接口定义与 playbook-v2 定稿

- playbook-v2 新增“接口定义”：本周入选与结果、机会详情、评论和作品分页、领取、纠正、撤销、判错四个命令及回执、读写错误码，并附覆盖核对表，逐项对应“卡片读模型需要的字段”和页面级字段。v2 使用独立开关 `LINGGAN_OPPORTUNITY_V2` 和 `/api/local/opportunity/v2/` 路径，v1 接口不改。playbook-v2 状态改为活跃计划，作为 v2 唯一规格。
- 按 V0.2 结论更新任务卡：新增 B0「外部回答匹配任务」排在 B1 前（主题图谱匹配全为空）；A2 的评论时间回退到首次入档时间，提及映射收在一个视图里；GA 记录合格问题数和候补数；D2 先把提及投影改挂到评论研究问题 ID，再删 v1 问题登记。
- 实际验证：`bash scripts/ci-preflight.sh origin/main` → exit 0。本次只改文档，未改代码、未运行迁移、未外发。

## 2026-12-07 A1 快照表与决策表

- `0257_opportunity_v2_snapshot_and_decision.sql` 新增 `linggan_opportunity_v2_snapshot` 和 `linggan_opportunity_v2_decision`，登记到运行迁移链和 API 全量 fixture。快照每个评论研究问题一行，保留批次、时间、需求和供给计数、角度事实与有序原声引用。决策保存事件、入选状态、上海周一、操作人、请求身份、创作及历史事实。
- 实际验证：`bash scripts/test-local-runtime-schema.sh` → exit 0，完整迁移链首跑及重复执行、评论研究 cutover 回归、A1 专项 18 项通过。专项覆盖拒绝 UPDATE、DELETE、TRUNCATE、重复请求、无限周次、错误历史事实、跨领域关联，以及合成合并后快照替换和历史保留。隔离容器及数据卷已清理。
- `bash scripts/ci-preflight.sh origin/main` → exit 0，Node 54 项、Python 3 项通过，核对状态机 17 列和 1 个枚举。迁移 SHA-256 与 API fixture 登记一致。
- 独立只读审阅 `a2ae9fab` 发现历史 WhyFacts 缺少结构检查、无限日期绕过周次约束、外键允许跨领域关联。修复提交 `7b403a5b`，原审阅者复核增量，三项关闭，无新增发现。
- A2 按同一批次的 `snapshot_ref` 和 `computed_at` 在一个事务内替换快照。已合并问题用评论研究解析后的当前 ID，历史决策保留原 ID。需求侧先写计数和原声引用，未知计数保留 NULL。平台时间缺失时按 V0.3 回退至首次入档时间。运行库与生产库未执行本迁移。

## 2026-12-07 A2 快照刷新作业

- `0258_opportunity_v2_refresh_sources.sql` 新增当前提及映射与原声状态视图，登记到运行迁移链和 API fixture。双开关启用时，现有机会卡作业在 ADHD 提及投影成功后刷新 v2。首次启动、每小时及评论理解或合并成功后触发。投影与当前问题支持不一致时等下次重试，保留上一代。
- SQL 复用现有提及哈希、评论资格、平台时间和点赞投影。每个问题按评论者去重，按首次提及统计近 30 天，再按近期新增、累计人数和问题 ID 排序。日精度用上海日期判断窗口；缺少平台时间时回退首次入档，原声状态返回 `time_basis`。供给读数保留 NULL。
- 一次事务替换当前快照。候选内容相同时保留代际和时间戳。代表原声、分页证据或近期归属变化时换代，哪怕总量相同。撤回定义来源的卡片退出排名，上一代快照选中的受限原声只剩墓碑。A3/A5 消费快照时仍要核对当前限制，原声正文和点赞只在可读来源下解析。
- 实际验证：`bash scripts/test-opportunity-postgres.sh --v2-snapshot` → exit 0，1 个隔离 PostgreSQL 测试通过。合成规模为 37 张卡、115 条支持，首次计算与替换 197.587 ms，同数据复跑 206.838 ms。逐字节一致包含代际和生成时间。覆盖少于 3 人、未知读数、精确和日精度边界、首次入档回退、部分撤回、分页换代、合并、待投影与失败回滚。
- `cargo test -p linggan-intelligence --lib --locked -- --exact ai_foundation::executor::service::opportunity_sync::tests::v2_scheduler_runs_on_startup_hourly_or_after_publication` → exit 0，1 项通过；`bash scripts/test-local-runtime-schema.sh` → exit 0，完整迁移链首跑、复跑、A1 18 项断言和评论研究切换回归通过；`node scripts/check-opportunity-clippy.mjs` → exit 0，机会卡诊断 0；`bash scripts/ci-preflight.sh origin/main` → exit 0，Node 54 项、Python 3 项通过。
- 独立审阅 `5565b6be` 发现撤回定义来源、日精度窗口和分页代际三项问题。修复提交 `b64474d8`，原审阅者复核增量，三项关闭。未迁移运行库、部署、采集或外发模型。

### PR #713 负责人审阅后的修复

- v2 单独维护触发标记、小时周期、失败计数和 60 秒重试。v2 超时或投影未齐只重试 ADHD 数据，v1 的投影、指标和卡片仍走原有调度。
- 当前快照仅纳入定义来源仍有效的已核验问题。降回候选或撤回定义的行退出快照。仍合格问题的墓碑从提及来源重建，清空快照后仍能得到相同结果。
- 已知无合格提及写 0。资格证据未知保留 NULL。合格匿名提及仍能计入已知作品数，人数与新增保持未知。已知作者自评即使时间缺失，也属于明确排除。日精度窗口沿用 D-034 的上海日期边界。
- 实际验证：`bash scripts/test-opportunity-postgres.sh --v2-snapshot` → exit 0，2 项调度单测、1 项隔离 PostgreSQL 集成测试通过。合成规模 37 张卡、115 条支持，首次计算与原子替换 300.021 ms，重复刷新 296.290 ms。完整迁移链首跑和复跑、A1 18 项断言、评论研究切换回归通过（`bash scripts/test-local-runtime-schema.sh` → exit 0）。
- `bash scripts/ci-preflight.sh origin/main` → exit 0，Node 54 项、Python 3 项通过。机会卡定向 Clippy → exit 0，目标诊断 0。独立只读复核 `a36219cf` 与自评时间边界增量，无新增合并阻断。

## 2026-12-07 A3 每周选择策略

- 工作包 OPPORTUNITY-V2-A3，对应 PR #716。Q-52～Q-54 的裁定写入 QUESTIONS.md，并同步 playbook-v2 和 D-076。上海周一开始后，只从最近 90 分钟内经 A2 验证且投影就绪的快照选择，周一未完成时在同周补跑。
- 0260 追加快照验证记录、当前问题视图和不可变周回执，登记运行迁移链和 API fixture。周级事务按快照排名写入入选、候补、冷却和不合格结果。8 个固定名额，冷却 4 周。入选和空白创作备选同事务，决策记录快照代际、策略版本、规则及角度、护栏和命中移交未接入。备选名称只含周次和排名。撤回定义时保留已完成的周回执和配额。
- 进程重启和同周重跑使用同一周锁与已提交的周回执。提交前复核快照与来源；已开始写入来源时推迟。A3 的开关和重试路径与 v1、A2 各自分开。熔断按 D-076 判断，C1 接入真实发布数据后可通过既有 macOS 通知渠道告警。
- 独立只读审阅初版 `51b3dcc0`。修复 `3673cacc` 收紧来源可见性、提交前候选复核和时钟边界，修正两周熔断门槛、回执规则编码及决策审计顺位。原审阅者复核后关闭发现。最后的验证增量覆盖四周到期、无原声和已有数据但上周刚好未达到门槛。
- 实际验证：`bash scripts/test-opportunity-postgres.sh --v2-selection` → exit 0，3 项熔断单测与 1 项隔离 PostgreSQL 集成测试通过。同周并发选出 1 批，覆盖零配额、冷却与到期、候补顺序、无原声、未知读数、空或过期快照、来源写入冲突、失败回滚、换代后重放和撤回保留。37 张合成卡、115 条支持中，37 张合格，8 张入选，29 张候补，1 张读数包含 NULL。计时从两个并发选择开始到均返回，407.450 ms。
- 回归及预检：`bash scripts/test-opportunity-postgres.sh --v2-snapshot` → exit 0，2 项 A2 调度单测与 1 项 PostgreSQL 集成测试通过。`bash scripts/test-local-runtime-schema.sh` → exit 0，迁移链首跑和复跑、18 项 A1 专项断言以及评论研究切换回归通过。`bash scripts/ci-preflight.sh origin/main` → exit 0，Node 54 项、Python 3 项通过，状态机核对 17 列和 1 个枚举。机会卡 Clippy 检查 → exit 0，目标诊断 0。
- 迁移只用于隔离库。没有迁移运行库、部署、真实采集、模型外发或自动发布。PR 最新提交的 Delivery 结果见 GitHub。
- 合并前核对发现 main 的 #714 已占用 0259。在同一 PR 整合 `199c3a4a` 并把 A3 迁移顺延至 0260。迁移 SQL 内容和 SHA-256 保持一致，运行登记和隔离 fixture 都按 0258、0259、0260 顺序执行。

### A3 合并后的调度可靠性复核

- 推迟尝试记录缺快照、投影未完成、过期、来源变化、输入忙或资格变化等原因。重复日志限频为 15 分钟。上海周一 12:00 起仍无名单时经既有就绪渠道告警，事务失败和超时同样记录，跨周开启新告警，选出后恢复。告警时间只影响可见性，周内仍按原规则补跑。
- 最后复核对验证行、明确撤回和研究、归并变更保留提交保护。评论采集及其事实投影通过最终一致性复核读取。调度显式受单次采集模式限制。熔断内部结果区分缺发布数据和等待第二周。
- 实际验证：`bash scripts/test-opportunity-postgres.sh --v2-selection` → exit 0，3 项熔断单测、1 项隔离 PostgreSQL 集成测试通过。覆盖上海正午就绪信号变化、重复记录去重和恢复，以及评论采集写锁和事实表 vacuum 型锁同时存在时仍能选出名单。原声撤回写锁仍使选择推迟，事务没有留下创作备选。37 张合成卡并发验证耗时 420.963 ms。覆盖持续失败、超时、跨周重新告警，以及就绪信号等待在途周回执提交后正确恢复。没有执行实际通知投递或运行库迁移。
- `bash scripts/ci-preflight.sh origin/main` → exit 0，Node 54 项和 Python 3 项通过。
- `bash scripts/test-automation-readiness-postgres.sh` → exit 0，9 项现有就绪、账本和通知回归通过。独立复核确认失败与超时、跨周和已提交回执被误报的三个告警边界已处理。


## 2026-12-07 A5 机会卡 v2 读接口

- Q-55～Q-58 已裁定并同步到接口定义。A5 提供版本开关、周页、详情和两种来源分页。A4 尚未合并，入选状态、负责运营、动作、领取数、纠正与撤销和递补推导留待接入。已发布与命中读数等 C1 接入后再填。
- 0261 新增当前代分页输入，由 A2 同事务发布。读接口使用一致数据库快照和签名游标，换代从第一页重开。原声和评论读取检查最新可见的限制；撤回定义的入选只留占位卡和周占用。往期名单仍使用决策事实。
- 实际验证：`bash scripts/test-opportunity-postgres.sh --v2-read` → exit 0，2 项 A2 调度单测、1 项 A2 隔离集成测试、1 项 HTTP 开关测试和 1 项 HTTP 隔离集成测试。

- `bash scripts/test-opportunity-postgres.sh --v2-selection` → exit 0，3 项熔断单测和 1 项 A3 隔离集成测试通过。`bash scripts/test-local-runtime-schema.sh` → exit 0，完整迁移链首跑与复跑、18 项 A1 断言和评论研究切换回归通过。`bash scripts/ci-preflight.sh origin/main` → exit 0，54 项 Node 检查和 3 项 Python 测试通过。机会卡定向 Clippy 检查通过，目标诊断 0。
- 独立只读审阅初版 `29c39df7`，发现已撤回的合并源仍可能产生可访问引用、单独补作品资料无法换代。审阅后保留受限原引用并隔离目标读模型、限制往期 WhyFacts 字段、补齐作品展示代际输入。独立复核关闭两项发现，隔离回归通过。

### 合成响应示例

WeekPage 的往期撤回占位：

```json
{
  "autoProtection": {"reason": "waiting_for_second_week", "state": "not_evaluable"},
  "availableWeeks": [{"week": "2026-12-07", "weekLabel": "第 50 周"}, {"week": "2026-11-09", "weekLabel": "第 46 周"}],
  "data": {"asOf": null, "snapshotRef": "1a54b9cc-e629-44a3-a4df-dbc7b8de8599", "state": "ready"},
  "domain": {"domainRef": "00000000-0000-4000-8000-000000000001", "name": "ADHD"},
  "handled": [],
  "ineligible": [],
  "ineligibleTotal": 0,
  "performance": {"opportunity": {"hitRate": null, "hits": null, "pendingMaturity": null, "published": null}, "otherSources": {"hitRate": null, "hits": null, "label": "外部爆款改写与我方复用", "published": null}, "weeks": [{"hit": null, "picked": null, "publishedMiss": null, "week": "2026-10-19", "weekLabel": "第 43 周", "withdrawnUnpublished": null}, {"hit": null, "picked": null, "publishedMiss": null, "week": "2026-10-26", "weekLabel": "第 44 周", "withdrawnUnpublished": null}, {"hit": null, "picked": null, "publishedMiss": null, "week": "2026-11-02", "weekLabel": "第 45 周", "withdrawnUnpublished": null}, {"hit": null, "picked": 1, "publishedMiss": null, "week": "2026-11-09", "weekLabel": "第 46 周", "withdrawnUnpublished": null}], "window": {"end": "2026-11-15", "start": "2026-10-19"}},
  "picks": [{"draft": null, "kind": null, "lastPickedWeek": null, "pickRef": "345454c3-63e1-45ac-98c4-9e6ba2d3cf9e", "problem": "来源已撤回", "problemRef": "2b4cd814-62db-8a22-9fba-f3b86294427b", "rank": null, "reads": null, "recentNew": null, "sampleSmall": null, "total": null, "why": {"backfill": null, "demand": {"recentNew": null, "total": null}, "feasible": {"anglesPending": true, "draft": "not_generated", "validAngles": null}, "gap": {"externalCount": null, "externalTopLikes": null, "kind": null, "ownCount": null, "ownTopReads": null}, "rank": {"inQueue": false, "position": null, "quota": 8}}, "works": null}],
  "queue": [],
  "rules": {"cooldownWeeks": 4, "externalHitLikes": 200, "maturityDays": 7, "minExploration": 8, "ownHitReads": 5000, "policyVersion": "synthetic-policy", "quota": 8, "rankRule": "recent_new_desc_then_total_desc", "recentWindowDays": 30, "sampleSmallThreshold": 3, "voicesPerCard": 3},
  "week": {"isCurrent": false, "nextPickAt": "2026-12-13T16:00:00Z", "pickedAt": "2026-11-10T00:00:00Z", "range": {"end": "2026-11-15", "start": "2026-11-09"}, "week": "2026-11-09", "weekLabel": "第 46 周"},
  "weekStats": {"published": null, "quota": 8, "validPicks": 1}
}
```

OpportunityDetail 的空排名与未知读数：

```json
{
  "angles": [],
  "data": {"asOf": "2026-11-10T00:00:00Z", "snapshotRef": "1a54b9cc-e629-44a3-a4df-dbc7b8de8599"},
  "existing": {"external": null, "own": null},
  "history": [{"pickRef": "345454c3-63e1-45ac-98c4-9e6ba2d3cf9e", "reads": null, "week": "2026-11-09", "weekLabel": "第 46 周"}],
  "kind": null,
  "pick": null,
  "problem": "Synthetic problem 1",
  "problemRef": "2b4cd814-62db-8a22-9fba-f3b86294427b",
  "readouts": {"externalAnswers": null, "recentNew": null, "total": null, "works": 2},
  "redirectedFrom": null,
  "rules": {"cooldownWeeks": 4, "externalHitLikes": 200, "maturityDays": 7, "minExploration": 8, "ownHitReads": 5000, "policyVersion": "opportunity-v2-a3.v1", "quota": 8, "rankRule": "recent_new_desc_then_total_desc", "recentWindowDays": 30, "sampleSmallThreshold": 3, "voicesPerCard": 3},
  "sampleSmall": null,
  "voices": [{"commentRef": {"commentExternalId": "c-work-0-201", "contentRef": "00000000-0000-4000-8000-000000000100"}, "commentedOn": "2026-11-10", "likes": 15, "text": "Synthetic parent voice", "timeBasis": "first_observed", "tombstone": false, "work": {"title": "seed title", "workRef": "00000000-0000-4000-8000-000000000100"}}, {"commentRef": {"commentExternalId": "c-work-0-202", "contentRef": "00000000-0000-4000-8000-000000000100"}, "commentedOn": "2026-11-10", "likes": 50, "text": "Synthetic parent voice", "timeBasis": "first_observed", "tombstone": false, "work": {"title": "seed title", "workRef": "00000000-0000-4000-8000-000000000100"}}],
  "why": {"backfill": null, "demand": {"recentNew": null, "total": null}, "feasible": {"anglesPending": true, "draft": "not_generated", "validAngles": null}, "gap": {"externalCount": null, "externalTopLikes": null, "kind": null, "ownCount": null, "ownTopReads": null}, "rank": {"inQueue": false, "position": null, "quota": 8}}
}
```

## 2026-12-07 A4 机会卡 v2 命令与周页账本接入

- A4 基于已包含 A5 的 main。main 的 #723 占用 0263 后，A4 顺延到 0264，登记本机迁移链和 API 隔离 fixture。迁移新增不可变命令回执和账本投影视图。周页、详情的 pick 与命令回执共用 PickCard 查询。保留决策冻结的名次，纠正与撤销进入 handled。
- 领取记录登录会话内的成员。纠正按发布关联决定是否撤回，当前周按冻结顺序递补。撤销恢复原入选，未承诺的递补回到候补。同一请求身份重放不会追加决定。Q-59 隐藏撤回来源占位卡的所有动作，直接命令继续按账本处理，回执重放继续遮盖已撤回的来源内容。
- 外部回答判断由 B1 提供，判错生效由 B6 接入。当前无法验证作品与问题之间的外部回答关联，判错入口返回 `dispute_target_invalid`。撤回草稿在机会卡账本生效，创作工作台保留原记录。纠正原因已记录，重新研究、角度生成及资格策略的后续处理等相应模块接入。
- 实际验证：`bash scripts/test-opportunity-postgres.sh --v2-read` → exit 0，2 项 A2 调度单测、1 项 A2 快照集成测试、1 项 HTTP 开关测试、1 项 A5 读接口集成测试和 1 项 A4 命令集成测试通过。命令验证覆盖并发领取、纠正与撤销、同一身份重放和冲突、递补恢复、周页及详情与命令回执一致、撤回来源占位与回执重放遮盖。
- `bash scripts/test-local-runtime-schema.sh` → exit 0，完整迁移链首跑与复跑、18 项 A1 断言、评论研究切换回归通过。`bash scripts/ci-preflight.sh origin/main` → exit 0，54 项 Node 检查与 3 项 Python 测试通过。机会卡定向 Clippy 检查 → exit 0，目标诊断 0。
- 迁移和命令只在隔离库验证。未迁移运行库，未部署，未调用模型或真实采集。
- 独立只读审阅候选 `20c949e5`，发现两项阻断。修复保留回执当时输出的定义引用，用于检查后来撤回的来源。递补账本只保留来源引用，按读取时的权限解析标题。发布以已关联的不可变版本为准，纠正与撤销避开同时写入的运营发布证据。
- 整合 main 后重跑 `bash scripts/test-opportunity-postgres.sh --v2-read` → exit 0，6 项通过。新增样例覆盖撤销合并后限制原目标，以及运营恢复发布时拒绝并发纠正、恢复后只记为选错。
- 对 `83907629` 的增量复核确认发布竞态已解决，并发现重放要在同一条查询中核对旧来源撤回状态和替代展示字段。重放保留原回执的账本状态，只遮盖来源字段和动作。追加用例在后续纠正已改变入选状态时复放旧领取回执，并检查状态仍与原回执一致。
- GitHub 创作工作台回归定位到标题种子测试在构造隔离库时移除了两条发布关联迁移，导致 A4 的发布视图无表可读。测试改为只跳过自身的 0185，保留发布时间线依赖及原有断言。
- 实际验证：夹具修复后 `bash scripts/test-content-workbench-postgres.sh` → exit 0，131 项通过，其中创作资产 41 项。GitHub Delivery 在 `54edd1d6` 通过。随后 main 合并 #725 并推进到 0271，A4 整合 `ceb46a4f`，顺延至 0272。迁移内容保持原 SHA-256，登记依次为 0263、0270、0271、0272。

## 2026-12-08 A4 合并前审阅修复

- 从 `667e9dd4` 整合 main `55f4d6df`，链头为 0271。直接更新尚未合并的 0272 及 API fixture 的 SHA-256。不可变回执只保存 11 个账本事实字段，首次响应与重放共用实时 PickCard 查询。重放保留原命令结果，卡片按当前账本和 Q-54、Q-55、Q-59 可见性生成。
- 发布关联锁冲突返回 409 `opportunity_command_busy`，事务失败不持久化决定或回执。同一个 `requestRef` 在锁释放后可重试。当前周递补按取候补时的资格跳过已降回候选的问题。独立复核指出取候补后评论研究仍可改变资格，读接口继续按读取时的可见性处理。
- Q-60 登记工作台草稿撤回及 C1 的发布计数口径。Q-61 登记纠正原因后果待接入，等待负责人裁定。
- 实际验证按顺序执行。 `bash scripts/test-opportunity-postgres.sh --v2-read` → exit 0，6 项通过。覆盖回执事实列直查、重放结果稳定、撤回遮盖、忙时无写入及同请求重试、次位递补。
- `bash scripts/test-local-runtime-schema.sh` → exit 0，完整迁移链首跑与复跑、18 项 A1 断言和评论研究切换回归通过。TRUNCATE 证明包含外键引用表。子事务中暂时停用回执表的 TRUNCATE 触发器，以单独证明决策表触发器拒绝清空。
- `bash scripts/ci-preflight.sh origin/main` → exit 0，54 项 Node 检查、3 项 Python 测试通过。 `node scripts/check-opportunity-clippy.mjs` → exit 0，机会卡目标诊断 0。
- 验证使用隔离库。未迁移运行库，未部署。
- `44ae09d4` 的 GitHub Delivery 14 个作业通过。收尾复核时 main 已合并 #727，整合基线更新为 `174c27dd`。#727 使用 0273，与 A4 的 0272 无撞号。运行链与 API fixture 按 0271、0272、0273 登记，两条 SQL 及其 SHA-256 均保持合并前的值。

## 2026-12-08 Q-60、Q-61 负责人裁定

- 状态：done（仅文档）
- Q-60：A 阶段只在机会卡账本记录草稿撤回。工作台显示「已撤回」，A8 隐藏撤回卡片的草稿入口。撤回后又发布的计数规则留给 C1。
- Q-61：`recently_done` 冷却共 8 周，A3 冷却查询的增量随 A8 交付；`wrong_merge` 的人工入口归 A8；`not_target_audience` 归 A3 后续增量；`angle_unfit` 归 B4。
- 同步：playbook-v2 的纠正原因说明和 A8 任务卡。没有改代码，没有迁移或部署。

## 2026-12-08 A6 机会卡 v2 首页

- A6 和 A7 的共享类型、五个读接口、错误文案、统一的「为什么选它」句式、入口和路由先提交在 `ebef7c9b`。根据 v2 状态选择版本，沿用 `?problem=`。A7 负责完整详情，A8 负责命令接线。
- 首页按演示 1796623632-b50b 接入近四周表现、已自动处理、吸顶工具带、入选卡片、候补和不合格折叠、往期列表与边界状态。Q-62 采用已有读接口字段。每周明细省略尚未提供的分母和图例合计，不合格行显示原因和期限。Q-55、Q-59 的占位卡保留名额并隐藏详情入口和动作。真实草稿链接指向创作工作台。
- `cd apps/web && npm run verify` → exit 0，193 个测试文件、2,117 项测试通过，类型检查、Lint 和生产构建通过。机会卡定向测试覆盖 38 项，包括开关回退、中文 404、生成中及上海周一中午提示、数据更新中、自动保护、来源撤回、未知值和零。
- `bash scripts/ci-preflight.sh origin/main` → exit 0，54 项 Node 检查和 3 项 Python 测试通过。预检初次指出新增截图脚本缺少 CI 分类，已登记为 Web 合成视觉验证并重跑。
- 合成 Chromium 对照检查了页头与四周表现展开、事件、工具带、紧凑卡片、候补折叠与往期表格。1440、1280、1024、720、390px 五档的文档和工作区都无横向溢出，分别为 4、3、2、2、1 列。截图包含演示和候选，随 PR 的 `opportunity-v2-visual` CI 产物提供。截图差异来自真实 ContextTexture、未知读数、Q-62 显示口径和 A8 命令暂未接入。
- 验证使用合成接口桩和独立回环地址，未连接或迁移运行库，未部署，线上开关未变更。
- 独立只读审阅基线 `a0e0ceb5`、候选 `3842e475`，共 5 项发现。修复根据服务端周界刷新本周页，保留条形图中未知结果的未填区，明示其他来源的口径，区分未知阅读与已知零，并补充提及人数的解释边界。定向测试覆盖新增的跨周刷新、条形图和阅读读数。
- 审阅修复后按同一顺序重跑。 `cd apps/web && npm run verify` → exit 0，193 个测试文件、2,120 项测试通过，机会卡定向 41 项。 `bash scripts/ci-preflight.sh origin/main` → exit 0，54 项 Node 检查及 3 项 Python 测试通过。

## 2026-12-08 A7 机会卡 v2 前端详情

- 在 `b0b452d4` 接入 v2 的 `?problem=` 详情。复用 A6 的类型、解码、五个读接口、错误文案和「为什么选它」完整版。页面包括四个读数、四个页签、决策栏及「数字怎么算」。评论和作品分别用现有评论研究、证据库入口。游标原样回传，重开时静默切到第一页。详情或证据读取返回 `problem_not_found` 时隐藏已显示的详情，提供返回原周首页的入口。
- 组件同步声明为 `implementation_fix`。按共享标准修正第 2 条使用详情专属阅读样式。第 3 条只登记读数条和分段条的页面级候选使用，沿用现有 Token 和控件。A8 负责写操作与「判错了」入口。
- `cd apps/web && npm run verify` → exit 0，194 个测试文件、2,131 项通过，包含机会卡定向 50 项。类型检查、Lint 和生产构建通过。首次全量测试有一项创作者筛选后退用例失败，该用例单独重跑和随后全量重跑均通过。
- `bash scripts/ci-preflight.sh origin/main` → exit 0，54 项 Node 检查与 3 项 Python 测试通过。
- `node docs/opportunity/v2-demo/build.mjs && node apps/web/test/e2e/opportunity-v2-visual.mjs` → exit 0，演示对照覆盖读数、评论、涉及作品、已有内容、历史、决策栏与统计说明。1440、1280、1024、720、390px 五档的页面和工作区无横向溢出。在 1101px 决策栏居右，1099px 已移到读数上方，所有宽度保持静态定位。
- 已有内容与角度按接口显示未接入，历史只呈现服务端已有的入选记录、阅读和纠正。浏览器使用合成接口桩。未连接或迁移运行库，未部署，未变更线上开关。
- 独立只读审阅初版 `5fa37478`，发现 4 项。修复窄屏作品直达抽屉、本周有关撤回的真实账本状态、按合并前请求引用复查评论与作品可见性，以及快照换代后同步刷新详情读数。撤回展示使用既有周页日期和历史状态，暂无可核对结果时显示「状态待确认」。
- 审阅修复后 `cd apps/web && npm run verify` → exit 0，194 个测试文件、2,132 项测试通过，其中机会卡定向 51 项。 `bash scripts/ci-preflight.sh origin/main` → exit 0，54 项 Node 检查及 3 项 Python 测试通过。合成浏览器增加 390px 点击「打开作品」并读回证据库抽屉中选中作品的验证。

## 2026-12-08 A8 前端动作接线

- [PR #736](https://github.com/Himog0921/linggan-intelligence/pull/736) 对应交付包 OPPORTUNITY-V2-A8，起点 `49fa04f2`。初版 `f33203e6` 接通领取、标记选错、记为选错、撤销和判错。成功按回执更新同一张卡片并重读周页和详情。传输失败、503 或 busy 时，显式重试沿用同一请求身份。判错使用接口桩验证，B 阶段接入外部回答后显示入口。
- Q-63 和 Q-64 的负责人答复已记入 QUESTIONS。归并入口使用回执解析后的当前问题引用。没有配对编号时由运营在档案内跟进。未发布纠正按回执显示递补或短缺。已发布纠正保留原卡和发布结果，按账本提供撤销。
- Q-60 从 `linggan_opportunity_v2_pick_state` 读取撤回状态，管理员与运营成员的工作台都显示「已撤回」。Q-61 由 `opportunity-v2-a3.v2` 执行，未撤销的 `recently_done` 从入选周起冷却 8 周，撤销后恢复 4 周。详情返回服务端解析后的周次、撤回入选及历史纠正的撤销状态，移除了额外的周页推断请求。
- 独立只读审阅初版 `f33203e6`，发现成员工作台漏标、重读失败显示旧卡、连续递补撤销时顺序错误和等待回执时焦点丢失。修复 `91264285` 并复核原四项。增量复核发现读失败会丢失成功回执，以及恢复后可能打开旧表单。分别由 `4b51a73d`、`1f218377` 修复。最终代码增量复核通过，无新增阻断。读取失败时保留已提交结果，同时关闭旧表单和隐藏来源入口。恢复后以最新可见的周页事件或历史记录确认归并入口。
- `cd apps/web && npm run verify` → exit 0，195 个测试文件、2,158 项通过，类型检查、Lint、LIDS 同源检查和生产构建通过。命令测试覆盖成功与拒绝、各动作防重复、busy 同请求重试、网络及 503 重试、撤销连续递补、来源遮蔽和成员工作台。
- `bash scripts/test-opportunity-postgres.sh --v2-selection` → exit 0，4 项通过。合成数据验证第 8 周仍冷却、第 9 周解除、撤销纠正后恢复 4 周。37 张卡与 115 个支持记录的一次选择耗时 449.203 ms，合格 37 个、候补 29 个、读数未知 1 个。
- `bash scripts/test-opportunity-postgres.sh --v2-read` → exit 0，6 项通过，含 A2 回归及 A4、A5 真实 PostgreSQL 证明。验证详情返回撤回入选、历史纠正撤销标记、管理员选题框读出撤回状态，以及运营成员列表和稿件 HTTP 读回。首次专项的合成入选缺创作备选，补成通过现有创作入口创建实际关联后重跑通过。两次专项均确认已清理各自的隔离数据库、容器和卷。
- `bash scripts/ci-preflight.sh origin/main` → exit 0，54 项 Node 检查和 3 项 Python 测试通过。 `node scripts/check-opportunity-clippy.mjs` → exit 0，机会卡范围诊断 0 条。无迁移文件变更，未运行迁移链专项。
- `node docs/opportunity/v2-demo/build.mjs && node apps/web/test/e2e/opportunity-v2-visual.mjs` → exit 0。合成 Chromium 验证对话框首项聚焦、Esc 及焦点返回。一次合成领取从点击到卡片 DOM 更新 14 ms，从点击到绘制后的一帧 38 ms。截图和 `a8-interaction.json` 随 `opportunity-v2-visual` CI 证据保留。浏览器只请求临时回环接口桩。
- 运行库未连接或迁移，未部署，线上开关未变更，未真实采集或调用模型。

## 2026-12-08 GA 计划

- 状态：done（仅文档）
- 新增 [GA_PLAN_V2.md](GA_PLAN_V2.md)：负责人授权本机迁移、部署并打开 v2 开关；周中上线的当周记为第 0 周，不计入前 4 个完整选择周；含上线前后核对、纠正率口径、每周只读查询和退路。
- 第 5.3 节的两段只读查询已逐列对照 0249、0257、0260、0272 的表和视图定义，以及周回执的序列化字段；尚未在真实库执行。
- 没有改代码，没有迁移或部署。

## 2026-12-09 v2 界面走查与修改

- 状态：done（前端与设计规则源，待合并）
- 按 Mog 授权，本次不查 LIDS 写死值，只从审美、简洁、排版审查；在合成数据下逐状态截图走查，问题与修改结果记入 [界面走查报告](../audits/opportunity-v2-ui-walkthrough-2026-12-09.md)。Mog 裁定全部按建议修改，D1 甲（窄屏决策栏折叠）、D2 甲（每周明细改小表）、D3 乙（人工纠正写运营名字）。
- 共享按钮 C09 新增 `size="compact"`（C09-COMPACT-001），参数登记在 control-material.json，生成 `--lgi-action-compact-*`，组件合同、目录、材质说明与变更声明同步，分类 shared_standard；机会卡卡片、决策栏、回执重试与撤销改用紧凑尺寸，默认尺寸不变。
- 首页：不再显示“机会首页”大标题，标题只留给读屏（Mog 追加）；页头一行写周次、数据截至与下次选题；提示合并为一个提示区；事件行改为“本周变动”，人工事件写运营名字；回执移到吸顶工具栏下方；卡片理由只写缺口，已记为选错的卡片显示原因并就近撤销，底部三行贴底对齐；空状态与超时状态给出原因和下一步；每周明细改小表。详情：评论表不再挤碎，窄容器逐条排列；读数条去掉“查看”；状态只在决策栏；未入选问题称“排名依据”；1100 以下决策栏折叠。对话框单选改墨色，说明改多行并显示字数。
- `cd apps/web && npm run verify` → exit 0，195 个测试文件、2,164 项通过，类型检查、Lint、LIDS 同源检查与生产构建通过。`npm run lids:verify`、`python3 scripts/verify-lids-alignment.py --check --self-test`、`./scripts/verify-ui-design-handbook.sh` 通过。
- CI 的 `apps/web/test/e2e/opportunity-v2-visual.mjs` 在本会话以预装 Chromium 运行通过：1440～390px 无横向溢出，卡片列数 4/3/2/2/1，决策栏 1101px 居右、1099px 移到上方；合成领取从点击到卡片 DOM 更新 18 ms。
- 只用合成接口桩；未连接运行库，未部署，未变更开关，未真实采集或调用模型。
