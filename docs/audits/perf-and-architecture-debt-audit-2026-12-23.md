# 性能债、代码质量与架构债审查报告

> 状态: 一次性报告
> 最后核对: 2026-12-24
> 适用范围: linggan-intelligence 工程治理与 #779 上线后的证据库验收衔接
> 事实来源: 原基线 [44ffb3cb](https://github.com/Himog0921/linggan-intelligence/commit/44ffb3cb)、[主干 c18b3f4f](https://github.com/Himog0921/linggan-intelligence/commit/c18b3f4f) 代码及两次本地构建、2026-12-24 的 #779 上线实测记录
> 冲突时以谁为准: 代码与 CI 以对应提交为准，线上行为以标明部署版本、样本和环境的实测为准。计划目标不能当作实绩。

**优先复用同版本的构建产物，限制 API 新增直连 SQL 和 Clippy 诊断，再分批重构。** #779 的证据库列表已压缩，返回页面仍有明显等待，需按首条作品可操作时间验收。统一关 JIT 是预防措施，不能据此预测页面提速。具体工作包见[实施计划手册](../plans/active/perf-and-architecture-debt-remediation-2026-12-23.md)。

## 1. 复核范围与优先级

原报告基于 #778 后的 `44ffb3cb`。本次复核主干 `c18b3f4f` 包含 [#779](https://github.com/Himog0921/linggan-intelligence/pull/779) 和 [#781](https://github.com/Himog0921/linggan-intelligence/pull/781)。下文“主干”特指该快照。12 月 24 日实测的本机服务版本为 `e9bf278c`。没有证据表明测量时已上线 #781。

数据库存储余量、图谱冷热读取、评论查询优化和慢请求分段观测由独立专项负责。这四项不纳入 #780 的排期或验收。证据库只衔接专项的样本、正确性和放行结论。

| 编号 | 优先级 | 复核结论 | 对应工作包 |
|---|---|---|---|
| PERF-01 | P1 | 共享连接池未设 JIT 默认值，已有局部保护需要保留 | WP-P1A |
| PERF-02 | P2 | 缺少统一语句上限，适用范围须按请求类型确定 | WP-P1B 超时 |
| PERF-03 | P1 | #779 已扩大压缩覆盖，其他响应收益待测 | WP-P1B 压缩 |
| PERF-04 | P1 | 同版重启仍调用 Cargo，安装升级有独立停机窗口 | WP-P1C |
| PERF-05 | P2 / P3 | 页面加载成本和测试夹具初始化成本需分别衡量 | WP-P3C、WP-P4C |
| ARCH-01 | P1 / P2 | 先限制 API 新增直连 SQL，再按事务边界迁移 | WP-P2B、WP-P3B |
| ARCH-02 | P3 | 业务包职责集中，拆包收益尚无编译对照 | WP-P4A |
| ARCH-03 | P1 | 生产与测试清单部分重叠，执行顺序和子集有业务含义 | WP-P2A |
| ARCH-04 | P2 | 路由、采集和主题页职责集中 | WP-P3A、WP-P3B、WP-P3C、WP-P4B |
| ARCH-05 | P1 / P2 | 分包约束增量，再清历史诊断 | WP-P2C |
| ARCH-06 | P2 | 工作台已有局部异常边界，其他关键区域覆盖不足 | WP-P3C |
| #779 证据库 | P1 | 以首条作品可选、分页一致和回退能力验收 | 专项结果衔接 |

## 2. #779 上线后，证据库还要验证什么

12 月 24 日同一 Chrome、ADHD 默认领域的样本中，证据库本机和公网均成功 6/6 次。分别剔除一次地址栏直达，另五次复访覆盖两次刷新、两次切回和一次后退。**本机复访中位 3.17 秒，公网 6.59 秒。** 样本反映当时的等待，不能估计长期成功率或断定 #779 导致回归。

| 证据 | 观测值 | 可以支持的判断 |
|---|---|---|
| 本机 `GET /api/local/work-resources?projection=compact`，实际请求另含领域参数 | 5 次成功，中位 3.13 秒，gzip 约 26.85 kB，解压 155,389 B | 列表已压缩，继续缩小响应体不能替代读取优化 |
| 同组请求的 Server-Timing | 已计时区间占总时间 94.8%–99.4% | 样本中的等待主要发生在服务端，不能把全部时间都算给一条 SQL |
| [选页查询](https://github.com/Himog0921/linggan-intelligence/blob/e9bf278c/crates/evidence/src/material_query_sql.rs#L265-L302)及排序对照 | 5,333 篇候选，取 51 条展示 50 条。简化为最大时间会改变其中 1,161 篇的排序分钟 | 需要保留详情、发现和通道三类时间的取值规则，逐页核对身份、顺序和游标 |

候选服务 3099 端口曾测到接口中位 348 ms，数据库快照、后台负载与缓存条件没有完整对齐。不能拿它和 3001 端口上线样本直接计算回归比例。后续沿用专项的同条件新旧对照，纳入 #781 的回复关系与时间原文核查。

## 3. 性能债证据

### 3.1 连接池和请求预算 · PERF-01、PERF-02

[连接池](../../crates/storage-postgres/src/pool.rs)通过 `after_connect` 固定时区，普通连接和专用连接共用初始化逻辑。应用没有在这里统一设置 `jit` 和 `statement_timeout`。实际会话仍可能受数据库配置影响。[启动脚本](../../scripts/runtime/launch.sh)在无覆盖时分别为 API、AI worker、其他服务设置 16、8、4 个连接。

| 应用 Rust 源码中的字面设置 | 原基线 | 主干 |
|---|---:|---:|
| `SET LOCAL jit` 关闭 JIT | 14 | 17 |
| `SET LOCAL statement_timeout` | 16 | 16 |

仅统计 `apps/*/src` 和 `crates/*/src` 下的 Rust 源码。迁移、维护 SQL 和 Python 脚本单列。计数表示代码位置，无法反映调用频率。12 月 18 日个别查询曾有约 10 秒的 JIT 编译开销，旧样本不能预测每条高估价 SQL 的耗时。

[评论读取证明](../../crates/intelligence/tests/comment_study_read_performance_postgres.rs)主动打开四条连接的 JIT 并压低阈值，验证四次目录投影、零 JIT 函数和归还后的设置。原图谱证明（`crates/intelligence/tests/topic_map_postgres.rs`，已随 Phase 4 退场）还校验调用方计划模式。若仅改成检查新连接默认值，原业务行为将失去覆盖。

已有 5、12、15、20 秒等事务内设置。语句预算逐条生效，请求还可能包含获取连接、多条 SQL 和序列化。连续三条各 12 秒的语句均可满足 15 秒上限，合计却已超过 35 秒。不能保证数据库总在 HTTP 截止前返回可解释的错误。

### 3.2 压缩范围与实际传输 · PERF-03

原基线在 3 个文件构造 4 个压缩层，覆盖证据库列表、创作者列表和卡片、图谱的 4 个 GET。主干在 7 个文件构造 8 个压缩层，新增[评论概览](https://github.com/Himog0921/linggan-intelligence/blob/c18b3f4f/apps/api/src/local_web/comment_understanding_api.rs#L23-L26)、采集领域、采集目标及静态资源。一个压缩层可覆盖多条路由。构造点数量无法说明公网协商后的编码、字节数或页面收益。

两个版本的 API 在排除测试并展开宏后均有 384 处 `.route(...)` 和 54 处 `Router::new()`。[前端路由](../../apps/api/src/local_web/web_app.rs)还会循环注册页面。应以实际请求方法和路径检查契约，不能以调用点推算未压缩的大 JSON 数量。

### 3.3 同版重启与升级 · PERF-04

用仓库的[安装流程测试](../../scripts/runtime/tests/test_install_flow.py)和命令替身复现了固定版本重启再次调用 `cargo build --release`。[sync.sh](../../scripts/runtime/sync.sh)在锁内构建 7 个目标，分别是 `lgi`、`linggan-api`、`linggan-worker`、`linggan-media-worker`、`linggan-ai-worker`、`linggan-readiness-probe` 和 `linggan-topic-g4-shadow`。调用 Cargo 不一定触发重链接。12 月 18 日约 2.5 分钟的不可用窗口只代表一次事故。

运行身份记录完整 SHA，[前端准备脚本](../../scripts/runtime/prepare-web.sh)已按传入的短 SHA 复用产物。身份文件没有逐个证明二进制版本。[安装脚本](../../scripts/runtime/install.sh)在同步新版前停服，同版本复用不能消除新版本首次构建窗口。数据库不可达时 [health](../../apps/api/src/local_web.rs) 仍可返回 HTTP 200。

### 3.4 前端体积和隔离测试 · PERF-05

按锁文件安装，Node 24.13.0 执行 `npm --prefix apps/web run build`。表内为 Vite 输出的十进制 kB。两次都有四个页面块和一个公共入口超过 200 kB。原报告部分数值与原基线复跑不同，以下采用复跑结果。

| JS | 原基线 | 主干 | 主干 gzip |
|---|---:|---:|---:|
| 公共入口 | 364.41 | 366.41 | 115.37 |
| WorkbenchPage | 267.47 | 268.64 | 77.73 |
| TopicsPage | 251.27 | 251.45 | 74.71 |
| EvidencePage | 236.86 | 238.13 | 80.33 |
| CliPage | 212.91 | 212.91 | 40.08 |

[应用入口](../../apps/web/src/app/App.tsx)已有路由懒加载。单块体积不代表首次操作所需的全部下载。安装出现部分依赖的 Node 引擎版本提示，构建也有字体 URL 留到运行时解析的提示。构建成功不能证明字体或交互已验收。

历史约 3 分钟的记录涵盖新库逐文件迁移和幂等复跑。[隔离测试辅助函数](../../crates/storage-postgres/src/testing.rs)按调用方给出的 SQL 一次执行。两种计时边界不同，尚无单次夹具初始化加速倍数的证据。

## 4. 代码质量与架构债证据

### 4.1 API 的数据库边界 · ARCH-01

[架构检查](../../scripts/check-crate-architecture.mjs)已禁止 worker 的生产依赖引入 sqlx。API 未受此限。两个版本的 API 在排除测试并展开宏后均为 **217 处、29 个文件**，其中 `query` 84、`query_as` 46、`query_scalar` 87。仅计显式 sqlx 调用，含事务控制语句，不能据此估算数据库负载。

以下路径相对 `apps/api/src/local_web/`，同一前缀下的子模块省略目录及 `.rs`。两版逐文件数量相同。

| 领域 | 文件和调用数 | 合计 |
|---|---|---:|
| 鉴权和成员管理 | ops_auth 25、administration 14、offboarding 13、access 8、cli 8 | 68 |
| 运营 | ops_native_api 35、ops_sync_api 14、ops_publication_operator_edit 7、ops_imported_account_device 3、ops_imported_account_status 3、ops_api 3 | 65 |
| 采集与工位 | collection_management_api 8、collection_run_api 6、keyword_runs 2、collection_control_rule_view 5、collection_control_surface_view 4、browser_station 1、browser_station/media 4、collection_shell_api 1 | 31 |
| 单篇任务 | note_jobs 10、scope 4、targets 5、worker 4 | 23 |
| 其他 | ../local_web.rs 4、creators 10、creation_members 7、research_dossier 5、material_projection 2、topic_map 2 | 30 |

原计数漏掉 [creators](../../apps/api/src/local_web/creators.rs) 等生产代码，同时把 [private_review](../../apps/api/src/local_web/content_workbench_browser_tests.rs) 等测试模块算进生产。[ops_auth](../../apps/api/src/local_web/ops_auth.rs) 的测试模块之后仍有会话写入，遇到首个 `#[cfg(test)]` 就截断会漏计。迁移鉴权和原生台账两组全部调用后，按当前快照推算还剩 217 − 68 − 35 = 114 处。

### 4.2 包结构与大文件 · ARCH-02、ARCH-04

`intelligence` 同时承载 AI、评论、图谱、洞察、工作台和运营等逻辑。`evidence` 集中管理采集、租约、媒体和读取投影。原报告的包规模采用文件筛选，仍混有内联测试，不能当作精确生产行数。下表保留可核对的文件总行数。

| 文件或目录 | 原基线 | 主干 | 首先要厘清的职责 |
|---|---:|---:|---|
| apps/api/src/local_web.rs | 4,050 | 4,062 | 路由、健康状态、静态资源、错误映射 |
| crates/evidence/src/collection_control.rs | 3,885 | 3,885 | 规则、状态转换、读写与内联测试 |
| crates/evidence/src/acquisition_chain.rs | 3,735 | 3,735 | 采集链路和状态转换 |
| apps/api/src/local_web/ops_native_api.rs | 3,234 | 3,234 | HTTP 适配与台账事务 |
| crates/evidence/src/dispatch.rs | 2,900 | 2,900 | 派发、租约条件与诊断 |
| crates/evidence/src/work_order_lease.rs | 1,946 | 1,946 | 租约状态机和内联测试 |
| topics 下 topicOverview、engine、topicDialogs 三文件 | 8,513 | 8,519 | 页面状态、公共业务函数和对话框渲染 |

[domain](../../crates/domain/src/lib.rs) 的 20 行含 `KnowledgeState` 和测试，已有纯领域依赖限制。[observation](../../crates/observation/src/lib.rs) 的 4 行含占位常量。复核未找到二者的外部生产调用。拆包前还需区分增量编译和最终链接成本。

### 4.3 迁移清单 · ARCH-03

| 口径 | 原基线 | 主干 |
|---|---:|---:|
| [生产脚本](../../scripts/local-runtime.sh)注册的 SQL | 294 | 295 |
| [API 夹具](../../apps/api/src/local_web/full_schema_fixture.rs)嵌入的 SQL / 字面摘要 | 275 / 244 | 276 / 245 |
| [material 历史夹具](../../crates/evidence/tests/support/material_fixture.rs)嵌入的 SQL / 字面摘要 | 138 / 70 | 138 / 70 |

生产脚本执行时计算 SHA-256。[仓库测试](../../scripts/check-repo-invariants.test.mjs)明确允许两份夹具注册不同子集。#781 新增 0300 时未修改 material 夹具。[配对测试](../../apps/api/src/local_web/browser_station/tests.rs)还会单独追加 0254，若全量填充 API 夹具会重复建列。历史 0064、0065 各有两个同前缀文件，需保留现有顺序。

旧库升级还涉及 0107 前置准备和 0298 对账停点。[主干启动检查](https://github.com/Himog0921/linggan-intelligence/blob/c18b3f4f/scripts/runtime/sync.sh#L87-L103)只为唯一缺项 0299 放行。停在 0298 的旧库直接配含 0300 的版本会同时缺两项，不能据此绕过 0299 的独立清理授权。

### 4.4 Clippy · ARCH-05

Rust 1.95.0，工作区生产目标，按编译器 JSON 的 warning 和 error 诊断计数。为取得完整清单只在统计命令中降低超长函数诊断级别，仓库仍保留 `deny`。

```sh
cargo clippy --workspace --lib --bins --offline --locked --message-format=json -- -W clippy::too_many_lines
```

| 包 | 原诊断 | 原超长函数 | 主干诊断 | 主干超长函数 |
|---|---:|---:|---:|---:|
| intelligence | 127 | 74 | 128 | 75 |
| evidence | 127 | 58 | 128 | 59 |
| api | 55 | 24 | 55 | 25 |
| worker | 8 | 2 | 8 | 2 |
| 其余生产目标 | 0 | 0 | 0 | 0 |
| **合计** | **317** | **158** | **319** | **161** |

主干新增超长函数诊断落在 `material_admission.rs`、`source_usage.rs` 和 `public_access.rs`，`collection_management_api.rs` 少一条类型复杂度诊断。6 条 `result_large_err` 来自 API 的 Axum Response，其中 research_dossier 5 条、topic_map 1 条。未测得热路径拷贝成本。

worker、API 仅有二进制目标。原验收命令指定 `--lib` 会报错，worker 仅删除该选项又会被依赖包的历史诊断阻断。应按包使用 `--bins --no-deps`，保留[洞察的全目标检查](../../scripts/check-insights-clippy.mjs)。

### 4.5 前端容错与退役配置 · ARCH-06

路由已有 `PageLoadFailure`。[MaterialDeskLoadBoundary](../../apps/web/src/app/PageLoadFailure.tsx)已用于当时的工作台（`WorkbenchPage.tsx` 已下线，现见[写作入口](../../apps/web/src/pages/writing/WritingPage.tsx)），可在材料区失败时保留编辑器。其他区域应按实际影响补齐。`env.example`、部署说明及运行脚本未找到仍有效的 `LINGGAN_OPPORTUNITY_CARD`、`LINGGAN_OPPORTUNITY_V2` 配置，部署机实际环境未核实。

## 5. 证据边界

本次复核包含代码、前端构建、Clippy、预检和模拟重启。线上数字引用既有记录，未重新压测生产、重放数据库或测量真实停机时长。执行前在目标提交重新核对基线，保留旧记录和差异原因。所有优化门槛见[实施计划](../plans/active/perf-and-architecture-debt-remediation-2026-12-23.md)，文档合入不表示性能或部署验收通过。
