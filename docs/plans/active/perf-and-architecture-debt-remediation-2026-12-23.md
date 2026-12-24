# 性能债、代码质量与架构债治理实施计划手册

> 状态: 活跃计划
> 最后核对: 2026-12-23
> 适用范围: `linggan-intelligence` 性能底座加固、迁移台账收敛、Clippy 门禁收口与核心巨型模块解耦
> 事实来源: [性能债、代码质量与架构债全面审查报告](../../audits/perf-and-architecture-debt-audit-2026-12-23.md) 及 `origin/main`（`44ffb3cb`）源码
> 冲突时以谁为准: 实施中若遇业务需求或主干代码变化，以最新 `origin/main` 代码事实、CI 门禁与用户授权为准

本手册是将[审查报告](../../audits/perf-and-architecture-debt-audit-2026-12-23.md)中的 **PERF-01 ~ PERF-05** 与 **ARCH-01 ~ ARCH-06** 转化为可分批落地、每步独立可验收、零“大爆炸重写”风险的执行路线图。

---

## 1. 总体治理原则

1. **先止血并锁住增量，再分批偿还存量**：任何架构/代码债治理都必须**先上自动化门禁阻止新增退化**，再拆小 PR 消化历史存量。
2. **绝不做破坏性大重写**：所有重构严格保持现有 HTTP 路由契约、数据库表结构、状态机不变量与 LIDS UI 规范 100% 兼容。
3. **小步单责 PR**：每个工作包（WP）拆成独立可审查、独立可回滚的 PR，单 PR 尽量控制在 1~2 个职责边界内，且必须附带可重复执行的验证命令输出。
4. **严格遵守领域真相与授权边界**：任何真实外部采集、模型调用、生产库写入或部署机操作均需用户明确授权；不伪造默认值或弱化测试。

---

## 2. 阶段路线与依赖关系

```mermaid
flowchart LR
    P1A["Phase 1-A\n连接池统一 JIT=off + 兜底超时\n(PERF-01, PERF-02)"]
    P1B["Phase 1-B\nAPI 全局 gzip + 慢请求/超时中间件\n(PERF-02, PERF-03)"]
    P1C["Phase 1-C\nlaunch.sh 解耦重编 + 部署机重启秒级化\n(PERF-04)"]

    P2A["Phase 2-A\n统一迁移清单单源化\n(ARCH-03)"]
    P2B["Phase 2-B\n架构门禁补齐: 禁止 apps/api 新增 SQL\n(ARCH-01)"]
    P2C["Phase 2-C\n按 Crate 推进 Clippy 零诊断门禁\n(ARCH-05)"]

    P3A["Phase 3-A\n拆分 local_web.rs (4,050行)\n(ARCH-04)"]
    P3B["Phase 3-B\n下沉 ops_auth / ops_native SQL 到领域层\n(ARCH-01)"]
    P3C["Phase 3-C\n拆分 topics/ 巨型前端 + 补 ErrorBoundary\n(ARCH-04, PERF-05, ARCH-06)"]

    P4A["Phase 4-A\nMega-Crate 拆解 & 清理空壳 Crate\n(ARCH-02)"]
    P4B["Phase 4-B\n拆分 evidence 核心巨型文件\n(ARCH-04)"]
    P4C["Phase 4-C\n测试迁移基线快照提速\n(PERF-05)"]

    P1A --> P1B
    P1B --> P3A
    P2A --> P4C
    P2B --> P3B
    P2C --> P3A
    P2C --> P4B
    P3A --> P3B
    P3B --> P4A
```

---

## 3. 分阶段实施明细与验收标准

### Phase 1：低成本高收益性能与稳定性底座（建议优先立即执行）

> 目标：用 3 个轻量、低风险 PR，彻底消除 10s JIT 隐患、公网未压缩大 JSON 与 2.5 分钟重启黑洞。

#### WP-P1A：PostgreSQL 连接池统一 `jit = off` 与兜底 `statement_timeout`
- **解决债点**：`PERF-01`、`PERF-02`
- **关键改动**：
  1. 在 [crates/storage-postgres/src/pool.rs](../../../crates/storage-postgres/src/pool.rs) 的 `after_connect` 中，与 `SET TIME ZONE 'Asia/Shanghai'` 并列设置：
     - `SET jit = off`（一劳永逸消除 PG16 LLVM JIT 对复杂 OLTP 查询的 10s 级编译开销）。
     - `SET statement_timeout = '30s'`（全局安全兜底，防止未显式设超时的慢查询长期占死连接池；后台重任务如 `linggan-worker` / 离线回填可通过环境变量 `LINGGAN_DB_STATEMENT_TIMEOUT` 或单事务 `SET LOCAL statement_timeout` 显式覆写）。
  2. 清理全仓 14 处冗余的 `SET LOCAL jit = off`（待单测验证连接池默认已是 `off` 后分步清理或在本 PR 一次性清理）。
  3. 同步更新 [comment_study_read_performance_postgres.rs](../../../crates/intelligence/tests/comment_study_read_performance_postgres.rs) 与 [topic_map_postgres.rs](../../../crates/intelligence/tests/topic_map_postgres.rs) 中原断言 `SHOW jit == "on"` 的用例，改为直接断言连接池新建连接默认 `jit == "off"` 且显式事务级 `SET LOCAL` 不向池泄漏。
- **验收标准（DoD）**：
  - `cargo test -p linggan-storage-postgres --offline --locked` 通过（含新连接默认 `jit = off`、`statement_timeout = 30s` 断言）。
  - `bash scripts/ci-preflight.sh origin/main` 通过。
  - `bash scripts/test-insights-postgres.sh` 及 `comment_study_read_performance_postgres` / `topic_map_postgres` 隔离库测试通过。
- **回滚策略**：单文件回退 `pool.rs` 即可，无数据库结构变更。

#### WP-P1B：API 层统一 gzip 压缩 + 请求超时与慢请求观测
- **解决债点**：`PERF-02`、`PERF-03`
- **关键改动**：
  1. 在 [apps/api/src/local_web.rs](../../../apps/api/src/local_web.rs) 顶层 API `Router` 统一挂载 `CompressionLayer::new().quality(CompressionLevel::Fastest)`（跳过流式下载/已压缩二进制媒体路由，移除分散在 `creators.rs`、`topic_map.rs` 等处的重复挂载）。
  2. 新增轻量 Axum 日志中间件：对耗时超过 `1,000ms` 或返回 `5xx` 的请求输出单行结构化 JSON 事件（含 `method`、`matched_path`、`status`、`elapsed_ms`、`request_id`，严禁打印 Cookie/Token/敏感查询参数）。
  3. 对标准 JSON API 路由增加合理请求超时保护（如 `35s`，略高于 DB 30s 兜底超时，确保数据库超时优先返回明确语义错误；排除长连接/大文件导出路由）。
- **验收标准（DoD）**：
  - 新增单测证明 `insights` / `ops` / `workbench` 响应带 `Accept-Encoding: gzip` 时返回 `Content-Encoding: gzip`，且媒体二进制流不被二次压缩。
  - `cargo test -p linggan-api --offline --locked` + `ci-preflight.sh` 全绿。
  - 部署机实测公网大 JSON 接口响应体积下降 ≥ 70%。

#### WP-P1C：解耦 `launch.sh` 的重复 `cargo build`，实现秒级服务重启
- **解决债点**：`PERF-04`
- **关键改动**：
  1. 修改 [scripts/runtime/sync.sh](../../../scripts/runtime/sync.sh)：在持锁后检查以下条件是否全部满足——当前 `HEAD == target`、`runtime-identity.json` 的 `revision == target`、6 个 release 二进制及 `apps/web/dist/build-info.json` 均存在且 revision 匹配、无待应用迁移。若全部命中，**直接跳过 `cargo build --release` 与前端重构建**，1 秒内放行 `launch.sh` 执行 `exec`。
  2. 保留 `LINGGAN_FORCE_REBUILD=1` 强制重编开关，供 `install.sh` 升级到新 SHA 时使用。
  3. 同步更新 [scripts/runtime/tests/test_install_flow.py](../../../scripts/runtime/tests/test_install_flow.py)，覆盖“同 revision 重启跳过构建”与“新 revision 触发构建”两条路径。
- **验收标准（DoD）**：
  - `python3 -m unittest discover -s scripts/runtime/tests` 全绿。
  - `ci-preflight.sh` 全绿。
  - 部署机重启 `local-runtime` 后 `/health` 恢复 200 耗时从 ~150s 降至 **< 3s**。

---

### Phase 2：止血护栏与单源化基础建设（防止债继续滚雪球）

> 目标：先把“迁移冲突”“Web 层新增 SQL”“Clippy 继续膨胀”三条口子彻底封死，再安全推进大文件拆解。

#### WP-P2A：三处迁移台账收敛为单一数据源（Manifest）
- **解决债点**：`ARCH-03`
- **关键改动**：
  1. 新增单一事实清单文件 `database/migrations/manifest.json`（或 `manifest.txt`），按严格执行顺序记录全部 294 份迁移的 `id` 与 `sha256`（显式保留 `0064`/`0065` 历史顺序）。
  2. 改造 [scripts/local-runtime.sh](../../../scripts/local-runtime.sh) 从清单循环读取执行 `apply_migration_once`，消除 300 行手工罗列。
  3. 新增生成器脚本（如 `scripts/sync-migration-manifest.mjs --check/--write`）并接入 `ci-preflight.sh`，自动校验并生成/校验 [full_schema_fixture.rs](../../../apps/api/src/local_web/full_schema_fixture.rs) 与 [material_fixture.rs](../../../crates/evidence/tests/support/material_fixture.rs) 的嵌入清单，消除三处手工同步与 SHA-256 漏改。
- **验收标准（DoD）**：
  - `bash scripts/test-local-runtime-schema.sh` 新库 + 幂等复跑通过。
  - `ci-preflight.sh` 通过，且故意改动任一 `.sql` 不刷新 manifest 会被 preflight 拦截。

#### WP-P2B：架构门禁补齐——锁死 `apps/api` 新增直连 SQL
- **解决债点**：`ARCH-01`
- **关键改动**：
  1. 在 [scripts/check-crate-architecture.mjs](../../../scripts/check-crate-architecture.mjs) 中增加 **`apps/api` SQL 棘轮（Ratchet）门禁**：
     - 冻结当前 29 个历史文件各自的 `sqlx::query` 上限基线（总计 203 处）；
     - **任何新文件严禁直接写 `sqlx::query`**；
     - 历史文件只减不增，每下沉一个模块即同步调低基线，直至清零后与 `apps/worker` 一样彻底禁止 `apps/api` 生产依赖 `sqlx`。
- **验收标准（DoD）**：
  - `node --test scripts/check-crate-architecture.test.mjs` 新增“在 `apps/api` 新建文件引入 `sqlx::query` 被拒”及“历史文件超基线被拒”用例。
  - `ci-preflight.sh` 全绿。

#### WP-P2C：全工作区 Clippy 门禁分批清零与防回流
- **解决债点**：`ARCH-05`
- **执行策略（按诊断数量从小到大逐个清零并锁定）**：
  1. **Batch 1（最快见效）**：清零 `linggan-worker`（仅 **8 条**，含 2 处 `too_many_lines`）+ 清零全仓 **6 处 `clippy::result_large_err`**（通过 `Box<Error>` 消除热路径栈拷贝）+ 清零全仓 13 处 `dead_code` 与 5 处 `unused_imports`。
  2. **Batch 2**：清零 `linggan-api`（55 条，含 24 处 `too_many_lines`），将 `linggan-worker` 与 `linggan-api` 纳入 CI 零诊断门禁。
  3. **Batch 3 & 4**：结合 Phase 3/4 文件拆分，分模块清零 `linggan-evidence`（127 条）与 `linggan-intelligence`（127 条），最终在 CI 启用全工作区 `cargo clippy --workspace --lib --bins -- -D warnings` 替代零散单模块脚本。
- **验收标准（DoD）**：
  - 每完成一个 Batch，该 crate 跑 `cargo clippy -p <crate> --lib --bins --offline --locked -- -D warnings` 为 0 诊断，并在 CI 脚本中永久锁定防回流。

---

### Phase 3：高频痛点模块解耦与前端容错升级

> 目标：拆开冲突最密集的前后端巨型文件，下沉 `apps/api` 中最重的两块直连 SQL，并补齐前端区块级容错。

#### WP-P3A：拆分 `apps/api/src/local_web.rs`（4,050 行 → 目标每文件 ≤ 500 行）
- **解决债点**：`ARCH-04`
- **拆分方案**：
  - `local_web.rs` 只保留模块树声明、顶层 `Router` 组装入口与启动配置（目标 ≤ 300 行）；
  - 拆出独立子模块：`health.rs`（`/health` 与就绪摘要）、`spa_assets.rs`（前端静态资源与版本校验）、`error_response.rs`（统一 HTTP 错误映射）、`middleware.rs`（压缩/超时/日志/鉴权）、`state.rs`（`AppState` 构造）。
- **验收标准（DoD）**：
  - 384 条路由路径、HTTP 状态码与响应结构 0 变更；`cargo test -p linggan-api --offline --locked` 与 `ci-preflight.sh` 全绿。

#### WP-P3B：下沉 `apps/api` 高频直连 SQL（优先 `ops_auth` 67 处 + `ops_native_api` 35 处）
- **解决债点**：`ARCH-01`、`ARCH-04`
- **拆分方案**：
  - **PR 1（认证与权限）**：将 `ops_auth`（67 处 SQL）下沉至独立领域模块（如 `crates/intelligence::ops_auth` 或新 crate），`apps/api` 仅负责 Cookie/Header 提取、会话校验与状态码映射。
  - **PR 2（运营台账原生写）**：将 `ops_native_api.rs`（3,234 行 / 35 处 SQL）拆为 HTTP 适配层 + `crates/intelligence::ops_ledger` 写入用例层，同时把 `ARCH-01` 棘轮基线从 203 降至 ≤ 101。
  - **PR 3（后续按需）**：陆续下沉 `collection_*`（30 处）与 `note_jobs`（23 处）。
- **验收标准（DoD）**：
  - 对应的隔离 Postgres 集成测试与 API 测试全绿；`check-crate-architecture.mjs` 棘轮基线同步下调。

#### WP-P3C：拆分 `apps/web` 巨型 `topics/` 模块 + 补齐 `ErrorBoundary` + 核对 #778 退役配置
- **解决债点**：`ARCH-04`、`PERF-05`、`ARCH-06`
- **关键改动**：
  1. 新增共享组件 `apps/web/src/shared/SectionErrorBoundary.tsx`（严格遵循 LIDS `--lgi-*` Token 与中文自解释提示，支持局部重试而不整页白屏），包裹 `TopicsPage`、`WorkbenchPage`、`DiscoveryPage`、`OpsPage`、`EvidencePage` 的关键面板与抽屉。
  2. 拆分 `apps/web/src/pages/topics/` 三大巨型文件（共 8,513 行）：
     - `topicDialogs.tsx`（2,680 行）按弹窗拆分为独立组件并做 `React.lazy` 按需加载（降低 `TopicsPage` 251 kB 首屏包体）；
     - `topicOverview.tsx`（3,040 行）与 `engine.tsx`（2,793 行）拆分为纯数据 hook、列表区块、对比视图与操作栏，每文件控制在 ≤ 500 行。
  3. 核对 #778 退役后的 `env.example` 与部署文档，清理已失效的旧周选环境变量说明。
- **验收标准（DoD）**：
  - `npm --prefix apps/web run typecheck && npm --prefix apps/web run lint && npm --prefix apps/web run test` 全绿；
  - `npm --prefix apps/web run lids:check` + `ci-preflight.sh` 全绿；
  - `TopicsPage` 主 chunk 体积下降 ≥ 25%，新增 `SectionErrorBoundary` 异常降级 Vitest 断言。

---

### Phase 4：中长期架构演进（按业务节奏穿插推进）

> 目标：从根本上改善增量编译速度与隔离库测试耗时，避免 Mega-Crate 继续无上限膨胀。

#### WP-P4A：Mega-Crate 渐进式拆分 & 处置双空壳 Crate
- **解决债点**：`ARCH-02`
- **方案建议（待审查拍板）**：
  1. **明确处置 `crates/domain`（20 行）与 `crates/observation`（4 行）**：
     - 选项 A（推荐）：正式激活 `crates/domain` 承接纯领域值对象/状态枚举/时间口径（如 `KnowledgeState`、业务域标识、共享状态枚举），删除长期闲置的 `crates/observation` 空壳避免误导；
     - 选项 B：若暂无纯领域下沉需求，先移除空壳并在架构文档中诚实记录当前分层。
  2. **从 `crates/intelligence`（86,579 行）按高内聚低耦合边界优先剥离 2~3 个独立业务 Crate**：
     - 候选 1：`crates/ai-foundation`（模型调用、配额、Pi 适配器、`ai_foundation`），解耦 AI 基础设施与上层业务；
     - 候选 2：`crates/ops-ledger`（运营账号、发稿台账、内容透镜、团队鉴权），独立于 AI 研究链路；
     - 候选 3：`crates/topic-map`（主题图谱、离线预演、工作区），减少改洞察/工作台时重编整个主题图谱。
  3. 同步更新 [scripts/check-crate-architecture.mjs](../../../scripts/check-crate-architecture.mjs) 固化新 Crate 的单向依赖 DAG。

#### WP-P4B：拆解 `crates/evidence` 核心巨型文件
- **解决债点**：`ARCH-04`、`ARCH-05`
- **拆分目标**：按「状态转移 / 持久化 SQL / 读投影」三层拆解 `collection_control.rs`（3,885 行）、`acquisition_chain.rs`（3,735 行）、`dispatch.rs`（2,900 行）、`work_order_lease.rs`（1,946 行），同步清零 11 处 `#[allow(clippy::...)]` 与剩余 `too_many_lines`。

#### WP-P4C：测试夹具基线快照（Squash Baseline）提速
- **解决债点**：`PERF-05`
- **关键改动**：在保留 `database/migrations/0001..0299` 完整增量历史用于生产库升级的前提下，由脚本从干净 PG 实例自动导出带校验和的测试基线快照（`0001..0290`），隔离库测试改为「加载基线快照 + 仅重放近期增量迁移」，将隔离库准备耗时从 ~3 分钟压缩至 **< 20 秒**，同时在 `test-local-runtime-schema.sh` 中保留每周/全量从 `0001` 逐步升级等价性校验以防漂移。

---

## 4. 建议执行排期与优先级矩阵

| 批次 | 包含工作包 | 预计体量 | 风险等级 | 核心收益 |
| --- | --- | --- | --- | --- |
| **第 1 批（立即可做）** | `WP-P1A`、`WP-P1B`、`WP-P1C` | 3 个小 PR | 低 | 根治 PG16 JIT 10s 炸弹、统一超时兜底、公网大 JSON 瘦身 70%+、重启停机从 2.5 分钟压到 < 3 秒 |
| **第 2 批（护栏固化）** | `WP-P2A`、`WP-P2B`、`WP-P2C (Batch 1-2)` | 3~4 个中 PR | 低 | 消灭 3 处迁移台账手工冲突、锁死 API 新增 SQL、`worker`+`api` 进入 Clippy 零诊断门禁 |
| **第 3 批（重点重构）** | `WP-P3A`、`WP-P3B`、`WP-P3C` | 4~5 个中 PR | 中 | 拆开 4,050 行 `local_web.rs` 与 8,513 行 `topics/`、下沉 100+ 处 API SQL、补齐前端容错 |
| **第 4 批（架构演进）** | `WP-P4A`、`WP-P4B`、`WP-P4C` | 按季度穿插 | 中 | 拆分 8.6 万行 Mega-Crate 提速编译、拆解 `evidence` 巨型文件、隔离库测试提速 5~10x |

---

## 5. 需要你在本次 PR 审查中拍板的 4 个决策点

1. **执行起点**：是否认可按 **Phase 1（`WP-P1A` → `WP-P1B` → `WP-P1C`）** 立即开工，先拿完最低风险、最高性价比的性能与重启收益？
2. **连接池兜底超时阈值**：`WP-P1A` 中连接池默认 `statement_timeout` 设为 `30s`（后台重任务按需 `SET LOCAL` 覆写），是否符合你的预期？
3. **空壳 Crate 处置（`WP-P4A`）**：对 `crates/domain`（20 行）和 `crates/observation`（4 行），你倾向 **选项 A（激活 `domain` + 移除 `observation`）** 还是 **选项 B（先移除两个空壳，待真正拆业务 Crate 时再按限界上下文新建）**？
4. **运维止血是否并行**：审查报告之外，部署机 `gongyongdeMac-mini.local` 12/18 实测磁盘已用 **96%（剩 8.5 GiB）**——是否要将「备份轮转 + 磁盘飞书预警」插队放在 `WP-P1C` 同批顺手解决？
