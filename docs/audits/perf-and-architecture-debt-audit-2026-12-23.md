# 性能债、代码质量与架构债全面审查报告

> 状态: 一次性报告
> 最后核对: 2026-12-23
> 适用范围: `linggan-intelligence` 全仓库性能债、代码质量债与架构债（基线 `origin/main` `44ffb3cb`）
> 事实来源: `origin/main`（`44ffb3cb`）静态代码扫描、`cargo clippy --workspace --lib --bins`、`vite build` 产物统计，以及 2026-12-15 / 12-18 部署机 `gongyongdeMac-mini.local` 线上实测记录
> 冲突时以谁为准: 涉及代码结构与运行时行为以当前 `main` 分支源码及 CI 门禁为准；线上实测数值以最新一次实盘观测为准

本报告围绕**性能债（PERF-01 ~ PERF-05）**与**代码质量及架构债（ARCH-01 ~ ARCH-06）**给出全仓库量化诊断，为配套的[性能与架构债治理实施计划手册](../plans/active/perf-and-architecture-debt-remediation-2026-12-23.md)提供事实基线。

---

## 1. 执行摘要与量化基线

截至 `origin/main` `44ffb3cb`（已包含 #778 洞察一期上线与旧周选退役），仓库整体规模与健康度基线如下：

### 1.1 生产代码规模分布（排除测试、夹具与构建产物）

| 模块 | 生产代码行数 | 核心职责 | 架构健康判断 |
| --- | ---: | --- | --- |
| `crates/intelligence` | 86,579 | AI 分析、主题图谱、评论研究、洞察、运营台账、内容工作台（38 个子模块） | **严重过载（Mega-Crate）** |
| `apps/web/src` | 62,219 | React 19 SPA（8 大页面域，其中 `corpus` 25,859 行、`topics` 18,998 行） | 局部巨型文件集中 |
| `crates/evidence` | 55,617 | 采集控制、工单租约、入库投影、媒体/OCR 采纳（75 个子模块） | **严重过载（Mega-Crate）** |
| `apps/api` | 31,252 | Axum HTTP 层（384 条路由、54 个子 `Router`、118 个子文件） | **职责越界（含 203 处直连 SQL）** |
| `crates/contracts` | 4,109 | 跨端契约与 Wire 类型 | 健康（0 Clippy 诊断） |
| `apps/worker` | 3,413 | 调度与多类常驻/运维二进制（15 个 bin） | 较健康（无 `sqlx` 生产依赖） |
| `apps/cli` | 3,215 | `lgi` 团队命令行工具 | 健康（0 Clippy 诊断） |
| `crates/storage-postgres` | 183 | 数据库连接池与隔离库测试支撑 | 健康，但未承接统一 JIT / 超时基线 |
| `crates/domain` | 20 | 仅保留 `KnowledgeState` 枚举 | **长期空壳** |
| `crates/observation` | 4 | 仅保留 `OBSERVATION_IMPLEMENTED = false` | **长期空壳** |

### 1.2 全工作区 Clippy 生产目标基线（`--lib --bins`）

在 `Cargo.toml` 中工作区已声明 `too_many_lines = "deny"`，但直接运行 `cargo clippy --workspace` 会在第一个业务 crate（`linggan-evidence`）立即报错中断。以 `-W clippy::too_many_lines` 跑通全工作区生产目标，实测共 **317 条诊断**：

| Crate | 诊断总数 | 其中 `clippy::too_many_lines` | 状态 |
| --- | ---: | ---: | --- |
| `linggan-intelligence` | 127 | 74 | 阻断全局 Clippy 门禁 |
| `linggan-evidence` | 127 | 58 | 阻断全局 Clippy 门禁 |
| `linggan-api` | 55 | 24 | 阻断全局 Clippy 门禁 |
| `linggan-worker` | 8 | 2 | 接近清零（仅 8 条） |
| `linggan-contracts` / `linggan-domain` / `linggan-observation` / `linggan-storage-postgres` / `lgi` | 0 | 0 | **全绿** |

高频诊断分布：`clippy::too_many_lines`（158）、`clippy::collapsible_if`（50）、`clippy::too_many_arguments`（21，另有 11 处显式 `#[allow]` 豁免）、`clippy::type_complexity`（18）、`dead_code`（13）、`clippy::nonminimal_bool`（8）、`clippy::explicit_auto_deref`（8）、`clippy::result_large_err`（6）、`unused_imports`（5）。

### 1.3 已验证的工程优势（改造时必须保持，切勿倒退）

- **内存与崩溃安全纪律强**：全仓 `unsafe_code = "forbid"`；抽查 Top 8 最大 Rust 生产文件（排除 `#[cfg(test)]`）中，`local_web.rs`、`topic_map.rs`、`acquisition_chain.rs`、`comment_study_catalog/read.rs`、`content_understanding/deep_v2.rs` 均为 **0 处**生产 `.unwrap()`/`.expect()`。
- **前端基础工程卫生良好**：`apps/web` 的 `npm run lint`（ESLint）为 **0 报错 0 警告**；[App.tsx](../../apps/web/src/app/App.tsx) 已对全部主要页面实施路由级 `React.lazy` / React Router `lazy` 懒加载。
- **架构与状态机自动化护栏有效**：[ci-preflight.sh](../../scripts/ci-preflight.sh) 已固化依赖方向检查（[check-crate-architecture.mjs](../../scripts/check-crate-architecture.mjs)）、状态机文档与 SQL `CHECK` 一致性检查、LIDS 设计系统合规检查、禁止 `common/utils/helpers` 垃圾桶目录等规则。
- **新模块质量标杆清晰**：#778 新建的 `insights` 模块（后端 + API + 前端合计 4,027 行，单文件均 ≤ 532 行，配独立 `check-insights-clippy.mjs` 零诊断门禁）证明团队已具备良好的模块化拆分范式。

---

## 2. 性能债审查（PERF-01 ~ PERF-05）

| 编号 | 级别 | 问题摘要 | 直接影响 |
| --- | --- | --- | --- |
| `PERF-01` | **P0** | PostgreSQL 16 JIT 未在连接池统一关闭，14 处分散打补丁 | 新复杂 SQL 一旦跨过 `jit_above_cost=100000` 即突发 10s 级退化 |
| `PERF-02` | **P0** | 连接池缺少默认兜底 `statement_timeout`，API 层缺少请求超时与慢请求观测 | 单条慢查询可长时间占满连接池（默认 4 / API 16 连接），拖垮全站 |
| `PERF-03` | **P1** | HTTP gzip 压缩仅覆盖 3 个入口，其余 350+ 路由裸传大 JSON | 公网经 Cloudflare Tunnel 传输数百 KB JSON 延迟与带宽浪费严重 |
| `PERF-04` | **P1** | `launch.sh` 每次重启强行串行重跑 `cargo build --release` | 服务重启或故障自愈产生 2~3 分钟不可用窗口（12/18 线上实测） |
| `PERF-05` | **P2** | 前端 5 个单页 chunk 超 200 kB + 294 份迁移全量重放拖慢测试闭环 | 首屏弱网解析慢；每次隔离库证明重放近 300 份 SQL 耗时 ~3 分钟 |

### 2.1 `PERF-01`（P0）：PostgreSQL 16 JIT 仍在“打地鼠”

- **代码事实**：目前 `origin/main` 已有 **14 处**分散的 `SET LOCAL jit = off`：
  - `crates/evidence/src/`：`collection_run.rs:633`、`creator_discovery.rs:413`、`material_projection.rs:1201`
  - `crates/intelligence/src/`：`ai_foundation/comment_research_overview.rs:25`、`ai_foundation/comment_understanding/automation.rs:254`、`comment_study_catalog/{detail,read,word_cloud,works}.rs`（4 处）、`comment_study_source/topic_research.rs:19`、`insights/discovery.rs:74,118`（2 处）、`topic_map/{read,read_model}.rs`（2 处）
- **线上血泪实证（2026-12-18）**：此前 `decisions.sql` 在视图扩展后估价越过 PG16 默认 `jit_above_cost = 100000`，实际执行仅 ~200ms，却因 LLVM JIT 编译上百个未执行分支耗掉 **10.3 秒**；关闭 `jit` 后 ADHD 接口从 10.3s 降至 **247ms**（41.7 倍提速），考研自习从 10.0s 降至 **211ms**（47.4 倍提速）。
- **根因**：[pool.rs](../../crates/storage-postgres/src/pool.rs) 的 `after_connect` 已经用完全相同的理由（防止“漏写一处就出线上 bug”）统一设置了 `SET TIME ZONE 'Asia/Shanghai'`，却没有把 OLTP 业务库根本不需要的 `SET jit = off` 一起放进连接池会话初始化（注意：现有测试 `comment_study_read_performance_postgres.rs` 与 `topic_map_postgres.rs` 会显式 `SET jit=on` 校验不泄漏，需要同步调整其断言口径或保留连接池级可验证契约）。

### 2.2 `PERF-02`（P0）：超时保护碎片化 + 缺少慢请求可观测性

- **代码事实**：
  - [pool.rs](../../crates/storage-postgres/src/pool.rs) 未设置连接池级默认 `statement_timeout`。
  - 业务层散落 **21+ 处** `SET LOCAL statement_timeout`（5s / 12s / 15s / 20s 不等），而 `insights`、`ops_native_api`、`content_workbench` 等大量读写路径没有设置语句超时。
  - `apps/api/src/` 中未配置 Axum 顶层请求超时中间件（`TimeoutLayer`）或慢请求统计日志（超过 1s 的接口无法自动聚合报警）。
- **线上佐证（2026-12-15）**：部署机 `api.err.log` 中曾连续记录多条 `topic map default domain warm-up deferred: canceling statement due to statement timeout`。

### 2.3 `PERF-03`（P1）：HTTP 响应 gzip 压缩覆盖不全

- **代码事实**：`apps/api/src/` 共定义 **384 条路由**、**54 个子 `Router`**，但 `CompressionLayer` 仅挂载在 3 处：
  - [local_web.rs](../../apps/api/src/local_web.rs)（静态/部分路由）
  - [creators.rs](../../apps/api/src/local_web/creators.rs)（`list` / `cards` 两条路由）
  - [topic_map.rs](../../apps/api/src/local_web/topic_map.rs)
- **影响**：[insights_api.rs](../../apps/api/src/local_web/insights_api.rs)、[ops_native_api.rs](../../apps/api/src/local_web/ops_native_api.rs)、`content_workbench_api`、`collection_*`、`note_jobs` 等大 JSON 响应经 Cloudflare Tunnel 走公网时均未压缩。按典型 JSON 压缩率（75%~85%）估算，对 100 KB~1 MB 级别列表响应可直接削减数百毫秒网络传输时间。

### 2.4 `PERF-04`（P1）：`launch.sh` 重启路径耦合 `cargo build --release`

- **代码事实**：[launch.sh](../../scripts/runtime/launch.sh) 每次启动服务（包括 launchd 异常拉起或 `install.sh` 刚编完后的首次启动）都会复制并执行 [sync.sh](../../scripts/runtime/sync.sh)，后者在全局 `.sync.lock` 下对 6 个 release 二进制再次执行 `cargo build --release`。
- **线上实证（2026-12-18）**：`install.sh` 已完成编译并启动服务后，launchd 拉起 `local-runtime` / `patrol-worker` / `media-worker` 时因环境变量差异再次触发 `linggan_api` release 重链接，造成 **~2.5 分钟** `/health` 返回连接拒绝。

### 2.5 `PERF-05`（P2）：前端重页主块与近 300 份迁移重放开销

- **前端打包实测（`vite build` on `44ffb3cb`）**：

| Chunk | 原始体积 | Gzip 体积 | 观察 |
| --- | ---: | ---: | --- |
| `dist/index-*.js` | 366.41 kB | 115.38 kB | React / Router / Query 等公共入口，体积合理 |
| `dist/WorkbenchPage-*.js` | 268.64 kB | 77.73 kB | 偏重（含 `WorkbenchPage.tsx` 1,602 行及多面板） |
| `dist/TopicsPage-*.js` | 251.45 kB | 74.71 kB | 偏重（`topicOverview` + `engine` + `topicDialogs` 共 8,513 行） |
| `dist/EvidencePage-*.js` | 237.27 kB | 79.99 kB | 偏重（证据库主视图与多种阅读器打包在一起） |
| `dist/CliPage-*.js` | 212.91 kB | 40.08 kB | 内联了 `virtual:cli-handbook` 全量 HTML/SVG |
| `dist/OpsPage-*.js` | 160.36 kB | 48.02 kB | 中等 |
| `dist/TargetsPage-*.js` | 160.17 kB | 47.48 kB | 中等 |
| `dist/PatternWaves-*.js` | 71.88 kB | 21.52 kB | 仅用于背景 WebGL 动效（`ogl`），已懒加载 |

- **迁移重放开销**：`database/migrations/` 已累积 **294 份 SQL**，每次 `test-local-runtime-schema.sh` 新库 + 幂等复跑耗时约 **3 分钟**；每次隔离库集成测试均需将 294 份 SQL 拼装进单个字符串重放。

---

## 3. 代码质量与架构债审查（ARCH-01 ~ ARCH-06）

| 编号 | 级别 | 问题摘要 | 核心指标 |
| --- | --- | --- | --- |
| `ARCH-01` | **P0** | `apps/api` 与 `apps/worker` 分层规则不对称，Web 层存在大量直连 SQL | **203 处**生产 `sqlx::query` 散落于 29 个 API 文件 |
| `ARCH-02` | **P0** | 双 Mega-Crate（14.2 万行）与双空壳 Crate（24 行）严重失衡 | `intelligence` 86.6k + `evidence` 55.6k vs `domain` 20 + `observation` 4 |
| `ARCH-03` | **P1** | 迁移台账在 3 个文件手工重复维护（2,049 行），且存在重号 `0064`/`0065` | 每次改 schema 必碰 3 文件，多 PR 极易冲突 |
| `ARCH-04` | **P1** | 后端与前端均存在一批 2,000~4,050 行的“上帝文件” | 后端 Top 6 合计 18,750 行；前端 `topics/` 3 文件合计 8,513 行 |
| `ARCH-05` | **P1** | Workspace 级 `cargo clippy` 无法运行（317 条生产诊断，158 处 `too_many_lines` 报错） | 只能靠单模块脚本局部兜底，其余模块持续腐化 |
| `ARCH-06` | **P2** | 前端缺少组件/区块级 `ErrorBoundary`，以及 #778 后遗留配置待收尾 | 单卡片数据异常可导致整页崩溃；旧环境变量待核对 |

### 3.1 `ARCH-01`（P0）：`apps/api` 直连 SQL 破坏“领域 crate 拥有不变量”边界

- **规则不对称**：[check-crate-architecture.mjs](../../scripts/check-crate-architecture.mjs) 已禁止 `apps/worker` 在生产依赖中引入 `sqlx`，理由明确写着 *“SQL invariants live in domain crates”*；但对 `apps/api` 没有任何限制。
- **代码实测分布**（排除测试与夹具，共 **203 处** `sqlx::query` 分布在 29 个文件）：
  - **认证与团队管理（67 处）**：`ops_auth.rs`（24）、`ops_auth/administration.rs`（14）、`ops_auth/offboarding.rs`（13）、`ops_auth/access.rs`（8）、`ops_auth/cli.rs`（8）
  - **运营台账写入与同步（65 处）**：`ops_native_api.rs`（35）、`ops_sync_api.rs`（14）、`ops_publication_operator_edit.rs`（7）、`ops_imported_account_{device,status}.rs`（6）、`ops_api.rs`（3）
  - **采集与工单接口（30 处）**：`collection_management_api.rs`（8）、`collection_run_api*.rs`（8）、`collection_control_{rule,surface}_view.rs`（9）、`browser_station/media.rs`（4）、`collection_shell_api.rs`（1）
  - **单篇任务与 CLI 范围（23 处）**：`note_jobs.rs`（10）、`note_jobs/{scope,targets,worker}.rs`（13）
  - **其余（18 处）**：`research_dossier*.rs`（8）、`creation_members.rs`（7）、`content_workbench_private_review.rs`（5）、`material_projection.rs`（2）、`topic_map.rs`（1）
- **危害**：HTTP 路由校验、JSON 序列化、鉴权与数据库事务/SQL 逻辑强耦合，既无法被 `apps/worker` 或 `apps/cli` 复用，又使 `apps/api` 难以做轻量单测。

### 3.2 `ARCH-02`（P0）：双 Mega-Crate 膨胀与双空壳 Crate 失衡

- **代码事实**：
  - `crates/intelligence`（**86,579 行**，38 个顶层模块）同时承载了：AI 基础设施（`ai_foundation`、`pi_*`、`model_*`）、评论研究（`comment_*`）、主题图谱（`topic_map*`、`topic_catalog`）、内容工作台与资产（`content_workbench*`、`creation_assets`）、运营台账（`ops_ledger`、`ops_content_lens`）、洞察（`insights`）、运维就绪告警（`automation_readiness`）——**至少 7 个独立限界上下文挤在同一个 crate 中**。
  - `crates/evidence`（**55,617 行**，75 个顶层模块）同时承载了采集调度/工单租约、入库与媒体处理、创作者发现、证据读取投影与诊断。
  - 与之形成鲜明对比的是：`crates/domain` 仅 **20 行**（[crates/domain/src/lib.rs](../../crates/domain/src/lib.rs)），`crates/observation` 仅 **4 行**（[crates/observation/src/lib.rs](../../crates/observation/src/lib.rs)）。
- **危害**：改任意一行洞察 SQL 或工作台逻辑，都必须重新编译整座 8.6 万行的 `linggan-intelligence` 及其下游 `linggan-api` / `linggan-worker`（实测部署机单次 release 重编 `linggan-api` 耗时 3~4 分钟），极大拖慢研发与发版速度。

### 3.3 `ARCH-03`（P1）：三处重复维护的迁移台账与历史重号

- **代码事实**：每新增 1 份 SQL 迁移，开发者必须手工同步修改以下 3 处（总计 **2,049 行**），且需精确复制 64 位 SHA-256：
  1. [scripts/local-runtime.sh](../../scripts/local-runtime.sh)（815 行）
  2. [apps/api/src/local_web/full_schema_fixture.rs](../../apps/api/src/local_web/full_schema_fixture.rs)（690 行）
  3. [crates/evidence/tests/support/material_fixture.rs](../../crates/evidence/tests/support/material_fixture.rs)（544 行）
- **历史瑕疵**：`database/migrations/` 中存在 `0064` 与 `0065` 两对重复编号前缀（均已上线，不可改名，只能靠唯一清单显式固定顺序）。
- **危害**：任何两个并行开发且涉及建表/建视图的 PR 都会在 3 个注册文件上 100% 发生合并冲突，并极易因改完 SQL 忘记更新 SHA-256 导致 CI 失败。

### 3.4 `ARCH-04`（P1）：巨型“上帝文件”热点清单

**后端生产文件 Top 6（单文件 ≥ 1,900 行）**：

| 文件 | 生产行数 | 核心问题 |
| --- | ---: | --- |
| [apps/api/src/local_web.rs](../../apps/api/src/local_web.rs) | 4,050 | 含 118 个子模块声明、96 个顶层函数、38 条直接路由；混杂路由装配、健康检查、中间件、静态前端托管、错误转换与通用状态 |
| [crates/evidence/src/collection_control.rs](../../crates/evidence/src/collection_control.rs) | 3,885 | 采集控制规则、状态切换、查询与写回全部集中于单文件 |
| [crates/evidence/src/acquisition_chain.rs](../../crates/evidence/src/acquisition_chain.rs) | 3,735 | 采集链路状态机与多处 `#[allow(clippy::too_many_arguments, clippy::too_many_lines)]` |
| [apps/api/src/local_web/ops_native_api.rs](../../apps/api/src/local_web/ops_native_api.rs) | 3,234 | 运营台账全部原生写接口 + 35 处直连 SQL 混杂 |
| [crates/evidence/src/dispatch.rs](../../crates/evidence/src/dispatch.rs) | 2,900 | 派发策略、租约校验与诊断查询混杂 |
| [crates/evidence/src/work_order_lease.rs](../../crates/evidence/src/work_order_lease.rs) | 1,946 | 工单租约核心状态机过大 |

**前端生产文件 Top 5（单文件 ≥ 1,200 行）**：

| 文件 | 生产行数 | 核心问题 |
| --- | ---: | --- |
| [apps/web/src/pages/topics/topicOverview.tsx](../../apps/web/src/pages/topics/topicOverview.tsx) | 3,040 | 主题总览、指标卡、列表、筛选与交互逻辑高度耦合 |
| [apps/web/src/pages/topics/engine.tsx](../../apps/web/src/pages/topics/engine.tsx) | 2,793 | 主题引擎状态编排、异步轮询与动作回调集中在单文件 |
| [apps/web/src/pages/topics/topicDialogs.tsx](../../apps/web/src/pages/topics/topicDialogs.tsx) | 2,680 | 多个复杂弹窗混放同一文件，难以按需懒加载 |
| [apps/web/src/pages/workbench/WorkbenchPage.tsx](../../apps/web/src/pages/workbench/WorkbenchPage.tsx) | 1,602 | 创作工作台主壳与业务区耦合 |
| [apps/web/src/pages/ops/LedgerPage.tsx](../../apps/web/src/pages/ops/LedgerPage.tsx) | 1,202 | 运营台账表格、筛选、批量同步操作混在单组件 |

### 3.5 `ARCH-05`（P1）：Clippy 工作区门禁断层与 `result_large_err`

- `Cargo.toml` 虽设 `too_many_lines = "deny"`，但历史积累的 **158 个超长函数**（`intelligence` 74、`evidence` 58、`api` 24、`worker` 2）导致工作区级 `cargo clippy` 直接报错退出，团队只能被迫写模块白名单脚本（[check-insights-clippy.mjs](../../scripts/check-insights-clippy.mjs)）局部守门。
- 另有 **6 处 `clippy::result_large_err`**（错误枚举过大导致每次 `Result` 返回都在栈上拷贝大结构体）及 **11 处**生产代码中的 `#[allow(clippy::too_many_arguments)]` / `too_many_lines` 豁免。

### 3.6 `ARCH-06`（P2）：前端局部容错缺失与退役配置核对

- **无组件级 `ErrorBoundary`**：`apps/web/src/` 中仅在路由顶层配置了 `errorElement: <PageLoadFailure />`，未对高复杂度的主内容区/抽屉/弹窗设置区块级 `ErrorBoundary`；单个卡片渲染异常会导致整个路由视图跳走。
- **#778 后运维环境核对**：#778 已通过 `0299_retire_weekly_selection.sql` 退役旧周选体系并上线洞察一期；需在下一次发版时清理部署机 `.env` 中不再使用的旧开关（如 `LINGGAN_OPPORTUNITY_CARD`、`LINGGAN_OPPORTUNITY_V2`），避免运维排查时误判。

---

## 4. 证据边界说明

- **本报告 100% 静态/本地实测核验项**：全仓代码行数、Crate 依赖规则、`apps/api` 直连 SQL 统计、14 处 `SET LOCAL jit = off` 分布、3 处 `CompressionLayer` 分布、294 份迁移与 3 处台账统计、`cargo clippy --workspace --lib --bins` 317 条诊断分布、`apps/web` `eslint` 0 告警与 `vite build` 真实 chunk 体积。
- **引用历史线上实测项**：部署机 `gongyongdeMac-mini.local` 磁盘 96%（剩余 8.5 GiB）、`decisions.sql` 关 JIT 提速 41.7x~47.4x、`launch.sh` 重启重编耗时 ~2.5 分钟、`api.err.log` 间歇 `statement timeout`，均取自 2026-12-15 与 2026-12-18 的实盘记录（2026-12-23 因 SSH 需重新认证，未对部署机执行新探针）。
