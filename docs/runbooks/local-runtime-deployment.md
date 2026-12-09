# 本机常驻服务部署手册

> 状态: 权威当前
> 最后核对: 2026-12-02（OPS-TEAM-ADMIN-002 源码增量；3001 并行部署与既有运行回执保留各节原核对日）
> 适用范围: AI-GEN1第四进程候选合同，以及本机既有三个 launchd 常驻服务（API / 巡检 worker / 媒体 worker）的运行来源、更新方式、故障处置与运行诊断
> 事实来源: Mog 于 2026-09-03 的明确要求「本地以 `/Users/moglenny/proma/linggan-intelligence` 为准，跟远端同步，不要到处复制」、当前 launchd 配置与实际运行验证、2026-09-17 更新入口用旧副本失败的实测（见 §3）、2026-09-21 按 COLLECTION-UPGRADE-001 S4 的实现与隔离库用例写成 §7（**样例为手工构造**，不是运行抓取；其余各节未重新实测，最后核对的口径见各节标注的日期）
> 冲突时以谁为准: 实际运行输出与 launchd 当前加载的配置；本手册不授予平台访问或迁移执行权限

## 2026-10-26 · 与内容工作台并行的 3001 部署候选

本机内容工作台继续使用 `127.0.0.1:3000`。Intelligence 的 `.env` 设置 `LINGGAN_LOCAL_PORT=3001`，PostgreSQL Compose 继续使用独立卷和 `127.0.0.1:55432`。`install.sh` 从 `.env` 生成 API plist；`migrate` 与首次 Comment Study 初始化只检查配置的 Intelligence 端口，不将另一服务的 3000 监听误认为本项目未停机。插件 `0.8.64` 的唯一目标也同步为 `http://localhost:3001`；构建 ZIP 不等于 Chrome 已重载。

本机首次准备先核对 Rust `1.95.0`、Node `24.13.0`、Docker Compose、PostgreSQL 16，然后运行 `setup-local-env.sh`、`dev-db.sh up` 和 `verify-development-environment.sh`。固定工具链不在登录 shell PATH 时，可在私有 `.env` 中设置 `LINGGAN_RUSTUP_BIN_DIR`、`RUSTUP_HOME`、`CARGO_HOME`、`LINGGAN_PI_NODE` 和 `LINGGAN_WEB_NODE`；具体路径不入 Git。构建、迁移与常驻服务应使用同一组路径。首次迁移与 Comment Study 基础表的顺序沿用本手册 §2；运行目录必须从干净、已核对的 `origin/main` 建立，不能把本机开发分支直接作为正式 runtime。

公网入口必须是另一个独立域名，Tunnel 指向 `http://127.0.0.1:3001`，保留浏览器原始 Host，并向本机 API 传递 `X-Forwarded-Proto: https`。域名和团队访问策略确定后，在私有 `.env` 同时设置精确的 `LINGGAN_PUBLIC_ORIGIN=https://<hostname>` 与 `LINGGAN_OPS_COOKIE_SECURE=1`，再逐项验收公网登录。API 仍只监听 loopback；公网 Host 仅在该配置下开放，跨站来源、未知 Host、插件写入、工位接口、旧采集授权/归档/租约/深化接口和公网 `/health` 拒绝访问。（本句原写“公网首阶段仅允许 active admin 会话”，已由下方 2026-10-26 团队开放增量替代，现行成员可访问范围以 `apps/api/src/local_web/public_access.rs` 的 `member_path` 为准。）Cloudflare Tunnel 的路由与访问策略是独立配置，应用环境变量不会自动创建它们。

**2026-10-26 团队开放增量（覆盖上一段的管理员专属阶段）：**部署此增量后，已获授权的 9 位在用运营成员应可经 `intelligence.lingganboom.fun` 用内容工作台现有邮箱和密码登录。公网普通成员只开放发布记录、账号管理、每日数据的读取及原生录入，以及账户安全；此阶段的发布同步限管理员，当前规则见[运营日常小红书发布同步](#运营日常小红书发布同步)。服务端读取按本人当前责任或魏东有效组范围限制，原生命令继续逐条核对写权限。另 12 位预置成员保持不可登录。部署后分别核对旧密码登录、本人录入、组长组内视图、跨组拒绝及公网其他模块拒绝；凭据导入是一次性快照，两系统后续改密不会自动同步。

**2026-12-02 团队自助管理增量（OPS-TEAM-ADMIN-002，源码合同，部署前须迁移 `0253_ops_team_administration`）：**管理员可在「团队与权限」邀请时选择角色与分组、调整他人角色与分组、新建分组，并为他人生成 1 小时一次性重设密码链接；成员在 `/password-reset` 设新密码。邀请与重设链接优先使用 `LINGGAN_PUBLIC_ORIGIN`；未配置该变量时页面在本机地址下会明确提示“同事打不开”，所以生成链接前先确认公网入口已配置。登录对同一邮箱 15 分钟内 10 次失败、同一隧道来源 50 次失败返回 429，计数只在 API 进程内存。部署后补核：重设链接签收、角色调整后的即时生效、组长按新分组的可见范围、429 提示。

**公网浏览器工位候选（0.8.67，部署前应用 `0254_public_browser_pairing`）**。启用 `LINGGAN_PUBLIC_BROWSER=enabled` 后，精确公网 Host 的 `/api/browser/v1/` 才接受设备请求。本机生产者接口与 `/health` 保持原公网边界。管理员从「执行工位」生成一次性连接码；安装替换遵循原工位规则。部署验收先用隔离数据库核对双工位、响应丢失重放和媒体回传，再安排公网真机。关闭该开关并按正常流程重启 API 可暂停公网设备入口。

上线验收分别核对 `127.0.0.1:3001/health` 的数据库与源码身份、登录/邀请/退出、管理员对各业务页面和媒体的授权、未登录与跨站负例、插件在本机 3001 的签到/回执，以及备份恢复和整版回退。巡检、媒体、AI 的禁用状态和真实平台/模型额度按原有合同保留；安装完成不自动宣称这些链路已运行。

2026-10-26 的首次本机库已按 `migrate → init-comment-study → migrate` 到 0166（账本 167 条）。使用容器内 PostgreSQL 16 `pg_dump -Fc` 经 `age` 加密的首装快照已用 `pg_restore --list` 检查，并恢复到一次性异库核对 167 条账本和团队表，随后删除验证库；身份密钥和快照都在仅当前用户可读的本机支持目录，不入 Git。该回执只证明本机快照可恢复；上线前仍需安排持续备份、密钥异地保管和整版回退窗口。

## 2026-11-30 · 无人值守停滞告警与就绪视图（源码合同，未部署）

依据 2026-11-30 无人值守就绪审计（`docs/audits/unattended-readiness-audit-2026-11-30.md`，本 PR 提交时尚未入库）的建议。本节描述源码行为；是否已部署须另核对运行身份。

- **评估宿主**：AI 执行器（`linggan-ai-worker`）进程内，每 60 秒一次，启动后延迟 30 秒；`selected_collection_run` 定向运行时不评估。评估使用独立的单连接池，获取连接最多等 2 秒，不占执行器自身的 4 连接池；取不到连接时各信号记为 `unknown`（`pool_timeout`）。评估只读现有表，每个来源单独只读事务、5 秒语句超时；读不到的来源记为 `unknown`，不记为 0 或 `ok`。同一信号连续 2 次 `unknown` 才写入台账，避免单次超时造成往返记录。
- **机会卡开关**：只有 `LINGGAN_OPPORTUNITY_CARD=enabled` 时变更队列才会被消费。未开启时 `opportunity_card_queue` 固定为 `warn`，证据 `projection=not_enabled`，不会升为 `alert`。评估进程与 API 读取同一份运行 `.env`。
- **信号**：`capture_supply`、`execution_stations`、`media_processing`、`ai_executor`、`ai_input_limit_skips`、`ai_dispatch_unknown`、`ai_automatic_brake`、`opportunity_card_queue`。阈值是 `crates/intelligence/src/automation_readiness/thresholds.rs` 中的具名常量。
- **台账**：迁移 `0249_automation_readiness_ledger` 新建两张只追加表。
  - `linggan_automation_readiness_transition` 只记录状态变化（含 `unknown`）。多个评估者靠事务级咨询锁与 `(signal_key, signal_revision)` 唯一键串行，同一变化只写一次。
  - `linggan_automation_readiness_notification` 记录每次通知尝试（`sent`/`failed`），只允许指向进入 `alert` 的变化，每个变化最多一条 `sent`。
  - 同一迁移为扫描大表补两个索引：`linggan_ai_batch_item_control(failure_code, finished_at) WHERE failure_code IS NOT NULL` 和 `linggan_runtime_capture_package(accepted_at)`。
- **告警**：
  - 每次状态变化打一行 JSON 日志（`event=automation_readiness_transition`）。
  - 通知按状态投递：某信号最新一次变化是进入 `alert`，且这次告警还没有 `sent` 记录，就算待投递。每轮评估都会重试待投递项，所以被限流挡住或发送失败的告警之后会补发；进程重启后已发出的不会重复。投递语义是**至少一次**：每条通知发出后，立即用单独的自动提交语句记录结果，后面的失败不会回滚前面已记的 `sent`。如果通知已经弹出、但记录还没写成（崩溃、终止或写入失败），这次告警仍算待投递，之后会再弹一次，不会被静默丢掉。多个评估者靠会话级咨询锁 `pg_try_advisory_lock` 互斥，锁加在一个用完即关闭的连接上，任何退出路径都会释放；拿不到锁的一方本轮跳过。
  - 在 macOS 上用 `/usr/bin/osascript` 发送用户通知，文本只经 argv 传递。评估任务最多等 10 秒，超时即终止进程并记为 `failed`；这段等待在独立的评估任务里，不阻塞执行器。每次投递打一行 `event=automation_readiness_notification`。连续失败 3 次起，另打 `event=automation_readiness_notification_channel_failing`（15 分钟节流），让通道本身坏掉这件事能被看见。
  - 限流：同一信号 30 分钟内最多尝试一次，全部信号每小时最多 6 次。
  - `LINGGAN_READINESS_NOTIFY=off`（或 `0`/`false`/`disabled`）只关通知，不写投递记录，JSON 日志照常输出。
  - 台账不可写时不通知，按 15 分钟节流打 `automation_readiness_ledger_unavailable`。
- **读取**：`GET /api/local/automation/readiness`，与其他本机只读接口同一来源校验和 `no-store`。请求时现场评估，所以执行器停止时仍能看到 `ai_executor` 告警；另返回最近 50 条变化及台账可用性。该接口不写台账、不发通知。
- **局限**：执行器本身停止时，没有进程替它发通知，只能从接口或日志看到。机会卡投影失败的日志改为每条失败都计数：每段连续失败的第一次立即打印，之后每 10 分钟带累计次数打印一次，恢复时打印恢复行。
- **隔离证明**：`bash scripts/test-automation-readiness-postgres.sh`（一次性容器、卷和随机 127.0.0.1 端口，结束后删除）。

## 2026-11-30 · 评论需求定义向量（G4，源码合同，未部署）

Mog 2026-11-30 选择根治方案（G4）。行为见[评论理解合同](../data-contracts/comment-understanding.md) §5、§8、§12。本节只写部署顺序；部署和每一步启用都需要 Mog 明确决定。

1. `scripts/local-runtime.sh migrate` 应用 `0252_comment_problem_definition_vector`。执行器启动时要求该迁移已记录。迁移不打开任何开关，不配置预算。
2. `scripts/runtime/prepare-wemm-embedding.sh --check` 确认本机 WeMM 运行时与模型快照就绪（不下载）。
3. 回填预演：`LINGGAN_LOCAL_DATABASE_URL=<回环 DSN> linggan-comment-definition-vectors --dry-run` 只统计缺向量的定义，不启动模型、不写入。
4. Mog 决定后：在 AI 设置 → 高级配置 → 工作配置与额度，为"需求定义向量（本机）"保存配置（不选模型；预算为"当前不设每日上限"或"每日字符上限"），并打开该任务开关。之后 `--apply` 回填；未回填时执行器维护步骤每 5 秒最多补 64 条。
5. 开关打开后，候选整理改为向量配对（领域缺向量时整理条目以 `comment_vectors_pending` 等待）。`comment_problem_consolidation` 仍需单独配置模型、预算、`comment_material` 外发许可并打开开关。**召回模式不会因此打开**：它还需要一份真实评论评估的门槛记录（合同 §12），生效版本没有合格回执时，超过 200 条的领域研究单元仍跳过并在自动化中等待。
   - 单批试跑：在 API 和 AI 执行器使用的同一份运行环境中设置 `LINGGAN_COMMENT_CONSOLIDATION_PILOT_BATCH=<源研究批次 UUID>`。保持整理任务关闭，先核对 API 和执行器版本一致。再核对当前执行器实例的启动日志 `event=comment_consolidation_mode` 为 `pilot`，且批次 UUID 与「研究记录」一致，之后才批准整理模型、预算、许可与任务开关。在「评论研究 → 研究记录 → 候选整理」点「判定此批」。执行器只保存配对判定，不写重定向。核对逐对回执和派发清单，分别记录明确无法判断、模型未回答与校验过滤。整理执行器暂停历史自动入队，其他整理条目不派发。恢复普通模式前先关闭候选整理任务，再移除此环境变量并按部署流程更新两进程。变量存在但值无效时，候选整理保持暂停。
   - 升级到人工复核版或回滚该版本前，先关闭候选整理任务并停止接收新批，按本手册排空并退出旧执行器，核对 API 与执行器均已切换到目标版本，再按授权恢复任务。旧版本可从普通整理直接写入重定向。回滚旧版本时保持任务关闭。新版仍待执行的条目须在新版完成判定或终止，不能转给旧执行器。
   - 固定对照与向量试跑各占一个单批试跑位。先冻结人工预期，在同一试跑来源的 `POST /api/local/comment-research/v2/consolidation` 提交 `judgmentOnly: true` 和 `evaluationPairs`，只发送最多 16 对需求引用，预期标签留在本机评估。分别核对结构化依据、降级原因和四类判定。再从「判定此批」提交普通向量试跑，按冻结派发键独立核对检索命中。两种试跑均不写重定向。
   - 如需回退到旧版执行器，先在当前版本确认只判定条目已终止，再关闭候选整理任务并替换执行器。旧版执行器无法领取只判定条目。
   - 资源：本机 WeMM 冷启动约 13 秒（2026-12-01 本机合成文本实测：MPS bf16，进程常驻 RSS 约 0.84 GB，MPS 已分配约 5.4 GB、驱动占用约 6.0 GB）。运行时进程由 AI 执行器独占，所有编码请求经同一互斥锁串行，维护步骤与研究单元的评论编码互相等待；研究单元等待期间持续续租。
   - 连续失败时运行时退避 15 分钟起、逐次加倍、最长 4 小时；退避期间不编码、不计费，自动化不提交需要召回的评论。
   - 运行时明确拒绝的定义会被跳过并记录（日志 `event=comment_definition_vector_rejected`，整理和召回回执中的 `rejectedDefinitions`）。确认原因后，执行 `linggan-comment-definition-vectors --retry-rejected <原因>` 预览，加 `--apply` 追加重试记录并重新编码；旧的拒绝记录不删除。
6. 回退：关闭 `comment_embedding` 开关即回到 G4 之前的行为（超过上限的单元跳过并在自动化中等待）。已写入的向量与调用登记保留。

## AI-GEN1 / PR-1B 独立执行进程候选（未部署）

`linggan-ai-worker`现为第四个二进制候选。它不迁移、不采集、不处理媒体；启动只读核对0131–0141的迁移账指纹和必要结构，取得数据库/schema内的单例会话锁后才领取任务。物理进程运行不等于任务获准运行：全局/执行器/逐任务仍默认off，逐次核对配置、当前密钥、来源、外发与额度。`LINGGAN_AI_CONCURRENCY`只接受共享合同的4–8，缺省4；实际每个item有独立租约，实例独立每5秒心跳。

SIGTERM关闭新领取，保留已派发调用并只重试同次数据库结算。失效item的晚到响应只记最小用量，不能重新发布；持续结算失败保留未知占用和实际晚到用量，不报排空成功。原调用的固定deadline与回执总宽限合计采用共享合同最大超时+1+15；不能沿用旧installer的90秒作为AI排空上限。

文件收条由`LINGGAN_AI_DRAIN_ACK_PATH`指定，或写入`LINGGAN_SUPPORT_DIR/runtime-drain/ai-drain-ack`；先同目录临时文件/fsync/rename，再核对落盘。成功形状为`{state:"drained",processId,receipt:{instanceRef,generation,processId,sourceRevision}}`，generation是字符串；必须在DB实例已drained且无在途项后才产生。失败形状为`{state:"failed",processId,reason}`，没有成功receipt。合成进程的sourceRevision可以为unknown，不能冒充部署身份。部署端最终须将收条的实例/代次/PID/源码身份与同一数据库的当前实例及目标升级起点核对，文件或PID单项不足以放行代码替换。

**安装候选已接，尚未部署**：`com.linggan-intelligence.ai-executor`配置、DB/文件/PID/full源码身份核验、sync更新许可和prepare-migration四服务停机已接。等待与plist ExitTimeOut取新/现有资源合同可覆盖的宽限；source入口须为干净目标main。先捕获print-disabled，再排空巡检/AI，确认四服务退出才写原子起止revision许可；sync锁内重核当前数据库/实例/无在途、无会话锁再换代码，四binary及前端共同构建，身份写full SHA。数据库身份含cluster system identifier、database oid/name和schema；凭据只经环境传递，不进docker argv或许可。

安装保存原disabled：既有两个worker保持禁用，新AI label无先前意图时默认disabled且不bootstrap；不会执行enable或改数据库三层开关。旧flat permit不再被新sync接受。巡检已移除模型/embedding循环，仅保留10秒一次的确定性目录维护；其15秒有界事务完成后写自身原子收条，失败/收条不可写均非成功退出。旧业务API直调冻结、集中设置及0141旧字段删除已在PR-1B候选实现并隔离证明；完整交付/CI状态见[PR-1B实施包](../plans/active/ai-gen1-pr1b-foundation.md)，不能只凭本节发布。

开发`local-runtime.sh serve`源码已接第四进程。停止时核对两个自有子进程退出和数据库；开发态unknown身份的收条只产生local_drained，不能成为发布许可。失败保留其他自有进程与收条并以失败退出。证明覆盖精确cleanup函数的四个dummy子进程控制，未运行含migrate的完整serve，更未操作共享服务。旧patrol模型/强杀测试随旧owner退役；新AI信号/晚到/持续结算失败已证明，实际强杀→重启接管专项已在owned PG/loopback证明；Mac常驻安装与共享迁移仍未执行。

本轮通过替身命令安装演练与owned PostgreSQL/真实binary核验，不代表Mac launchd、共享数据库备份/迁移或部署已完成。此节不授予这些动作；下文三服务回执保留原适用版本。

## 2026-10-19 · WEB-REACT-001 全站收尾运行验证

本节是当前收尾包的执行合同，结果以[收尾矩阵](../design/acceptance/web-react-001-closeout.md)和实际发布回执为准。正式运行源码只在干净的 `runtime-main`，共享开发目录和其他工作树保持原样。本包不新增schema，不运行migration；巡检/媒体LaunchAgent当前禁用且未加载，部署不改变该边界。

1. 从已审查PR的精确head取得实际CI结果，合并后记录完整main SHA。先记录3000 listener PID/cwd/executable、runtime/frontend revision、迁移账本、研究/预算策略哈希、running invocation与业务计数。
2. 在canonical runtime使用受控 `zsh scripts/runtime/install.sh` 同步和同revision构建。保持现有`.env`。若launchd登记失败，先核对已写plist合法、服务是否加载及listener；只恢复确实缺失的现有API plist，不盲目重跑installer或启用禁用的worker。构建完成不等于运行完成。
3. 新listener必须来自canonical runtime；`/health.webApp`的revision/runtimeRevision与main一致、数据库READY；17个登记路由与子视图实际打开。未知路由和旧资源404，API不能被SPA入口吞掉。
4. 正式离线演练前确认无在途调用，备份API plist到登记private目录。临时只为API启动进程应用macOS网络沙箱：禁止站外出网，仅允许当前PostgreSQL loopback与Docker Unix socket，设置Cargo/npm离线复用。先以本地连接成功、站外连接被拒的正反例验证限制，再停止/重新加载唯一API服务；核对新PID、同revision、health与页面。此证据称“API进程对站外断网重启”，不宣称整机断网。
5. 整版回退必须在没有新稿件/模型写入的窗口进行，确认前后schema兼容；停止API，将干净runtime切到已核实的上一完整revision，在同一出网限制下重新构建并启动，核对后台、前端和页面一起回退。不得用新后台配旧页面，不运行down migration，不恢复旧页面兼容路由。362dad3f不支持新版非空材料准备字段和V3图页模板：回退演练仅在升级前作品上进行，且必须在新版首次写入前完成；新能力写入后不得直接降到该旧版本，应使用能读取当前文档合同的整版修复revision。空集合/None不额外写新字段只保护未使用新能力的旧V1作品，不宣称任意新版稿件可由旧版读取。
6. 演练后恢复原API plist，通过官方installer回到最新main，重新确认版本、服务边界、迁移账本及策略/计数，再执行正式业务验收。私有原日志、截图、回执保留，不把预检或隔离库结果写成正式重启/回退成功。


## 1. 唯一的两个目录

```
/Users/moglenny/proma/linggan-intelligence          ← 开发。就是本地 main，与 origin/main 同步
~/Library/Application Support/Linggan Intelligence/
    runtime-main/                                   ← 运行。detached，固定到安装目标 SHA
```

**不再有第三个副本。** 2026-09-03 之前的做法是每次部署新建一个按 commit 命名的冻结快照
（`runtime-source/linggan-intelligence-origin-main-<sha>`），并把启动脚本里的路径改过去。
它累积到 28 份共 21GB，而且三个服务各自指向自己那次部署的快照——当天实测 API 在 `ccf7cca`、
两个 worker 还停在 `7a792c9`，同一台机器上跑着两个版本的代码。该模式已整体废弃。

开发目录之所以与运行目录分开，只有一个理由：**开发时的未提交改动不应该影响常驻服务**。
运行目录永远不接受手工编辑，每次启动都会被 `git reset --hard` 覆盖。

## 2. 安装（重装机器或换机器）

部署脚本住在仓库 `scripts/runtime/`，不是散在 `~/Library` 里的手写副本。全新机器上：

```bash
git clone <repo> && cd linggan-intelligence
cp env.example .env && $EDITOR .env      # 填数据库口令
./scripts/dev-db.sh up                   # 起 PostgreSQL
./scripts/local-runtime.sh migrate       # 应用迁移
./scripts/runtime/install.sh             # 建运行目录、写 launchd、启动三个服务
```

候选迁移链已将首次建库所需的历史研究脚手架纳入有序迁移，并在 0179 删除旧表；不再单独初始化评论旧库。升级及重复运行不会重建已退役表。此行为须在本包发布后生效。

`install.sh` 幂等：已装好时重跑只刷新 plist 并重启。它**不**跑迁移、不装依赖、不碰远端环境。

## 3. 更新方式

2026-10-31 源码合同：安装在停止服务前冻结目标 SHA；普通重启沿用安装目标，不再自动跟随 main。本文描述源码行为，是否已部署须另核对运行身份。

```bash
# 从干净且 HEAD 等于目标 SHA 的 checkout 执行；目标须已进入 origin/main。
./scripts/runtime/install.sh --target-sha <完整40位提交SHA>
```

`--target-sha` 可与 `--prepare-migration` 或 `--bootstrap-no-drain` 中的一项组合使用。不传目标时，仅在安装开始解析一次 `origin/main`；源 checkout 的 HEAD 仍须等于解析结果。短 SHA、分支名、不在 main 历史中的提交、源 HEAD 不匹配或已跟踪文件有改动，均在停止服务前拒绝。

安装从目标 Git 对象冻结同步器、排空与 plist 辅助脚本和资源合同。即使其他任务在排空期间推进远端 main 或源 checkout，本次仍只安装原目标。构建成功后原子写入 `~/Library/Application Support/Linggan Intelligence/runtime-target-revision`，普通重启从该文件取版本；旧安装没有此文件时保留当前 HEAD。目标不可用或 pin 损坏时拒绝启动，不回退到 main。构建失败不更新 pin，但运行目录可能已切换且服务已停止，须核对日志和实际状态后恢复。

`install.sh` 先请求巡检 worker 停止领取新模型任务，等待它将当前调用和用量落账，并核对与 PID 对应的退出回执。成功后才生成绑定起止 revision 的更新许可，再同步、构建并重新加载三个服务。未确认退出时停止更新，不把未知调用费用当作零。

**入口脚本必须来自目标 SHA 的干净副本，且目标已经进入 `origin/main`。** 2026-09-17 实测踩过：开发目录停在 `c94a3ec`，那份 `install.sh` 里还留着一段「兼容仍会构建已退休二进制」的补丁（`install.sh:168-177`），`cargo build --bin linggan-comment-worker` 当场报 `no bin target named ...` 并以 101 退出。**失败点在 drain 之后、重启服务之前**——巡检 worker 已被 `bootout` 且没有装回去（`launchctl list | grep linggan` 只剩两个 label），另外两个服务仍是旧进程。它不是「什么都没发生」的失败，而是「停了一个、旧了两个」。

更新前先记录完整目标 SHA，使用该提交的独立 checkout 运行入口，避免共享 main 在启动安装前已被切走。保留原 `.env`，不要把开发分支作为正式发布源。安装后分别核对 runtime HEAD、`runtime-target-revision`、运行身份文件及 API `/health` 的完整 SHA，并确认各服务 PID、监听端口与原禁用状态。只有已启用的服务应重新加载；不能用 label 总数替代核验。

启动时 `scripts/runtime/sync.sh` 依次做：

1. 取同步锁，串行处理共同运行目录；
2. 使用安装传入的固定 SHA，或重启时读取持久化 pin；需要切换 revision 时核对匹配的排空许可；不执行 fetch；
3. 检查迁移台账，有未应用的迁移就**拒绝启动**（见下）；
4. 在锁内构建四个二进制并准备网页前端；
5. 写入完整源码运行身份，释放锁，各服务 `exec` 自己的二进制。

固定版本的重启不需要 Git 网络访问；首次构建缺失依赖时仍可能需要下载。迁移继续由显式维护步骤执行，安装不自动迁移。

### 3.1 网页前端（WEB-REACT-001 / DEC-0010 起）

迁到 React 的页面（当前只有 `/settings/models`）由 API 读取**同一个运行目录**里的 `apps/web/dist` 提供。`prepare-web.sh`：

- 用与 Pi Adapter 相同的固定 Node（按 `.nvmrc` 解析绝对路径，不依赖 launchd 的 PATH；可用 `LINGGAN_WEB_NODE` 覆盖）；
- 该 revision 已构建过（`dist/build-info.json` 的 revision 相同）就直接复用——**离线重启不需要网络**；
- 只有 `package-lock.json` 变化时才 `npm ci --prefer-offline`；本机 npm 缓存里有对应的包时断网也能装上，否则需要网络（与 cargo 首次拉取新依赖同理）；
- 构建失败与 cargo 失败一样**拒绝启动**，完整输出在 `runtime-build/sync-build.log`。

运行中的 API 还有第二道闸：`dist/build-info.json` 的 revision 与身份文件里的 revision 都已知却对不上时，React 页面返回 503（`web_revision_mismatch`），JSON 接口照常工作；产物不存在时返回 `web_dist_missing`。核对方式：

```bash
curl -s http://127.0.0.1:3000/health | python3 -c 'import json,sys; print(json.load(sys.stdin)["webApp"])'
```

`state` 应为 `ready`，`revision` 与 `runtimeRevision` 相同。回退仍以整个 revision 为单位：切回旧 revision 后 `sync.sh` 会为它重新准备前端（或复用已有构建）；不保留旧页面作为单页回退手段。

## 4. 迁移仍然不由服务执行

这条约束从旧模式沿用，理由没变：**一个开机自启的服务不该顺手改数据库结构**。

同步脚本会核对固定发布版本的迁移列表和数据库台账。发现待应用迁移时，服务拒绝启动并在日志中列出对应迁移。Compose 数据库按以下顺序维护，`target_sha` 为本次发布的完整提交 SHA。

```bash
./scripts/runtime/install.sh --prepare-migration --target-sha "$target_sha"
./scripts/local-runtime.sh migrate
./scripts/runtime/install.sh --target-sha "$target_sha"
```

`--prepare-migration` 核对巡检和 AI 排空后退出四个运行服务，并记录独立的迁移凭证。运行目录和启动版本保持在原版本。持久数据库的两个迁移入口都检查四个 launchd 服务、对应进程和已配置的 API 监听端口。迁移完成后用普通 `install.sh` 同步并启动已启用的服务。

### 使用独立容器的外置运行库

在目标已进入 `origin/main` 的干净发布 checkout 操作。发布目录和已安装运行目录的 `.env` 应使用同一套数据库、容器和 API 端口设置。数据库密码须沿用运行时数据库 URI 支持的小写十六进制格式。用 `LINGGAN_POSTGRES_CONTAINER` 指定外置容器，并确认容器以 bind mount 挂载 PostgreSQL 数据目录，只把数据库端口发布到 `127.0.0.1` 的 `POSTGRES_PORT`。操作终端须能调用 `psql`。开始维护前核对加密备份及校验回执。

将 `target_sha` 设置为本次发布的完整提交 SHA，然后依次执行：

```bash
./scripts/runtime/install.sh --prepare-migration --target-sha "$target_sha"
./scripts/local-runtime.sh migrate-external
./scripts/runtime/install.sh --target-sha "$target_sha"
```

外置入口通过运行态的回环连接认证，核对实际数据目录挂载、排空凭证中的源码版本和数据库身份，以及当前在途派发。它复用 Compose 入口的迁移顺序、单文件事务和 SHA-256 台账，可以在同一次排空窗口重复执行并核对已登记迁移。Compose 数据库继续使用 `migrate`。

端口、挂载、排空凭证、数据库身份或已登记校验和不匹配时，在写入相关迁移前中止并保留错误回执。若发现未结算派发，或发现 `ai_dispatch_unknown` 已保存回执但仍待对账，在写迁移台账前暂停发布并交由 Mog 确认。安装后复核运行目录、健康接口和四个服务的启动身份，核对迁移台账头与发布版本。

**已知边界**：开机时 API 可能比 Docker PostgreSQL 先起来。此时读不到台账，脚本会记录
「读不到迁移台账」并**跳过检查继续启动**——硬拦会让服务在数据库没起来时永远起不来。
因此开机后第一次启动不保证迁移检查生效；手工重启一次即可获得完整检查。

### 运营日常小红书发布同步

管理员在安装主机上为运行库启用一次日常授权。运营仍从「发布记录 → 同步数据」提交自己有权操作的站内登记小红书笔记。每张工单最多读一篇笔记的详情和同页图片，并沿用工位的每日额度。启用操作只登记授权，历史拒绝仍保留，运营可以按需重新选择未同步的记录。

```bash
runtime_dir="$HOME/Library/Application Support/Linggan Intelligence/runtime-main"
bash scripts/runtime/ops-publication-sync-authorization.sh "$runtime_dir" status
bash scripts/runtime/ops-publication-sync-authorization.sh "$runtime_dir" enable 2027-12-09
bash scripts/runtime/ops-publication-sync-authorization.sh "$runtime_dir" disable
```

启用日期按北京时间计算，截止日当天仍有效。再次指定相同或更早的截止日会沿用现有授权，指定更晚的日期会新增一条批准记录，已入队的工单仍引用原批准。停用会撤销当前有效的日常授权。工单仍按既有规则核验授权、领取和收尾。这项配置无需迁移或重启服务。 [发布同步数据合同](../data-contracts/ops-publication-sync-001.md)

### 回复 TaskSpec v2 的一次切换（COLLECTION-REPLIES-CONTRACT-001）

历史回复重判涉及同一处置表上的 0105 和 0106 两次迁移：0106 允许旧任务超出 `maximumQuota` 的合同失配原始原因参与同一逐条重判，不建立第二套准入账本。迁移必须在新版服务启动前完成。

本次升级把唯一 Browser Producer TaskSpec 切为 v2，服务端最低插件版本为 0.8.57。先停止新工单领取，核对未到期租约与浏览器 durable outbox 中的 v1 交付；让已入队材料按原合同完成交付，再同时切换 API、巡检 worker 与插件。不得让旧插件领取 v2 任务，也不得让新版插件把旧 outbox 的 v1 TaskSpec 当成新任务重发。恢复领取前核对插件安装版本、三进程 revision、迁移台账与一条真实 Task→Attempt→Package→Receipt→disposition 链；再单独执行 `linggan-material-reproject --requalify-replies` 预览，核对候选数并安排低负载窗口后才由获授权的运维人员执行 `--apply`。该命令一次读取候选包并在单事务内重判，是历史重判的唯一受控写入入口；数据库 trigger 约束一次写入的形状，身份与逐条关系校验由命令完成。

2026-09-28 的只读盘点显示共享库没有未到期且未释放的租约；历史 v1 租约任务仍有 `pending=852`、`in_progress=26`，均须按租约当前有效性判断，不能按状态字符串直接当作正在运行。最近 24 小时报到的两个安装仍为 0.8.56；浏览器 outbox 是否仍有待发送的 v1 envelope 尚未核对，因此候选代码、迁移和 0.8.57 ZIP 不构成已完成切换的证明。

## 5. 三个服务

| 服务 | launchd label | 二进制 |
|---|---|---|
| API（3000 端口） | `com.linggan-intelligence.local-runtime` | `linggan-api` |
| 巡检调度 | `com.linggan-intelligence.patrol-worker` | `linggan-worker` |
| 媒体处理 | `com.linggan-intelligence.media-worker` | `linggan-media-worker` |

三者由同一个 `scripts/runtime/launch.sh <binary>` 启动、共用同一份 `sync.sh`。更新后仍须分别核对三个 PID 和构建 revision；共用脚本不证明当前存活进程已经同步。

巡检进程可通过 `LINGGAN_PATROL_DOMAIN_REF` 指定一个领域 UUID。常规巡查、建档跟进、关键词详情、历史封面与巡检侧的采集批次推进均使用此范围。过期租约回收、孤儿工单恢复和已停止或已结束批次的排队工单撤销是队列安全清理，始终覆盖全部领域，不随此变量收窄。启动日志会打印所选领域。评论目录维护仍更新全库索引。现有工位按共享队列领取已获准的工单。变量缺省时按原有全域配置运行，值无效时进程退出。

**单次采集由 API 自己推进**（EVIDENCE-INSPECTOR-RECORDS-001，Mog 2026-10-23；候选，合并部署前不生效）：`linggan-api` 启动后每 15 秒调用一次 `collection_run_progress::advance_runs`，只推进采集页「单次采集」与证据库「评论深采」建立的 `collection_run`——按已接纳交付冻结范围、准入下一段，不访问平台、不调模型，也不运行巡检、建档补采等其它调度。所以巡检 worker 停用时，用户发起的单次采集仍会排出下一段并等工位认领；巡检 worker 若恢复，两边同时推进也安全（每次采集一把咨询锁，抢不到就跳过）。它和 worker 一样受 `LINGGAN_COLLECTION_UPGRADE_PHASE=governance` 门控，日志落在 `api.err.log`（`collection run advancement failed`）。

日志在 `runtime-logs/{api,worker,media-worker}.{out,err}.log`。

## 6. 处置

### 服务起不来，且日志里一行都没有

先看 launchd 自己的报错，不要看服务日志——服务还没跑到写日志就死了：

```bash
launchctl print gui/$(id -u)/com.linggan-intelligence.local-runtime | grep -iE 'working directory|last exit'
```

`last exit code = 78: EX_CONFIG` 且 `working directory` 指向一个不存在的目录，就是这个原因。
2026-09-03 清理快照时真实发生过：launchd 内存里加载的 job 仍带着指向已删快照的
`WorkingDirectory`，于是它在执行脚本前就失败。**服务日志里那时显示的报错是几天前的旧内容**，
按它排查会跑偏。

处置是重新加载 plist：

```bash
launchctl bootout gui/$(id -u)/com.linggan-intelligence.local-runtime
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/com.linggan-intelligence.local-runtime.plist
```

### 不要用 `pkill` 停服务

`pkill -f linggan-api` 会同时打到开发用的临时实例和常驻服务。版本更新使用上述受控 install 入口，不以 `kickstart -k` 绕过模型落账。开发用 `local-runtime.sh serve` 同样先等待自己启动的 worker，成功才结束其他子进程；失败保留回执并说明未完成停止。

### 同步锁卡住

`runtime-main/.sync.lock` 是目录锁。超过 5 分钟的锁会被下次启动自动清理；要手工清就
`rmdir` 它。

## 7. 运行诊断：一个 tick 号串一条链

巡检 worker 每轮 tick（60 秒扫一次）有一个号，落在 `collection_scheduler_run.scheduler_run_ref`。
同一个号写在它的步骤行、这一步排出的目标级决定、以及那些工单上；日志里的事件行用 `tickRef`
带着它。**一条链断在哪里，从这一个号出发就能查出来，不需要累计任何日志。**

三个查询（`psql`，把 `<run>` 换成 run 号；工单号由上一条给出）：

```sql
-- ① 这一轮四步各自的结果。失败与「没轮到」在这里分开，失败带的是受限类别，不是报文。
SELECT step_key, outcome, error_class, skipped_reason,
       considered_count, produced_count, skipped_count
  FROM collection_scheduler_run_step
 WHERE scheduler_run_ref = '<run>'
 ORDER BY started_at;

-- ② 巡查这一步把哪些目标排成了活、各自给了什么理由。
SELECT target_ref, outcome, reason_code, work_order_ref
  FROM collection_scheduler_target_decision
 WHERE scheduler_run_ref = '<run>';

-- ③ 排出的工单此刻在哪条队列、什么时候该跑。
SELECT work_order_ref, target_ref, queue_state, dispatch_lane, scheduled_for
  FROM collection_work_order
 WHERE work_order_ref = '<工单号>';
```

同一轮在 `runtime-logs/worker.out.log` 里的三行（一行一个 JSON 对象）：

```json
{"ts":"2026-09-21T09:00:00Z","service":"worker","revision":"9a1c2f4","event":"tick","tickRef":"<run>","outcome":"failed"}
{"ts":"2026-09-21T09:00:04Z","service":"worker","revision":"9a1c2f4","event":"tick_step","tickRef":"<run>","stepKey":"media_acquisition","outcome":"failed","errorClass":"sqlstate_42703","durationMs":12}
{"ts":"2026-09-21T09:00:05Z","service":"worker","revision":"9a1c2f4","event":"tick_step","tickRef":"<run>","stepKey":"patrol","outcome":"ok","durationMs":41,"considered":1,"produced":1,"skipped":0}
```

**这三行是手工构造的脱敏样例，不是从运行日志里抓的**：形状按实现写（`<run>` 是省略的号），
用来对照字段，不构成任何一次真实故障的证据。同一条链在隔离 PostgreSQL 上有可复现的用例
（`crates/evidence/tests/scheduler_tick_postgres.rs` 的
`one_tick_ref_strings_the_failure_and_what_it_queued_without_reading_the_logs`）。

读法：`outcome` 是「这一步跑完没有」，`failed` 与 `skipped` 是两件事——`failed` 是跑了但坏了
（带 `errorClass`），`skipped` 是这一步自己的表不在、**没轮到**（带 `reason`，如
`schema_unavailable`）。一步失败不连坐其余三步：上面例子里媒体投影坏了，巡查照样把活排了出去。
计数只在 `outcome="ok"` 的行上出现；失败、没轮到、以及**开始了却没写完结（进程被杀）**的行
一律没有计数——「数过了是零」与「没数过」不能互相冒充。库里 `outcome IS NULL` 的那一行就是
最后这种情况，它既不写成 `ok` 也不写成 0。

### 7.1 字段白名单

事件只能带这 13 个字段（`crates/evidence/src/runtime_event.rs` 的 `EVENT_FIELD_WHITELIST`，
结构体里没有「随手塞一个键」的入口）：

| 字段 | 含义 | 边界 |
|---|---|---|
| `ts` | 事件发生的时刻 | **进程时钟**（UTC、秒），不是数据库时钟 |
| `service` | 谁在说话 | `worker` / `media-worker` |
| `revision` | 这份进程是哪个部署 | 读不到写 `unknown`，不拿别的东西冒充 |
| `event` | 事件类型 | `startup` / `readiness` / `tick` / `tick_step` |
| `tickRef` | 这一轮 tick 的号 | 与 `scheduler_run_ref` 是同一个值，串证的入口 |
| `stepKey` | 哪一步 | 四步之一；`media_acquisition` 这类受限词 |
| `outcome` | 这一步（或这一轮）的结局 | `ok` / `failed` / `skipped` |
| `reason` | 没轮到的原因 | 受限码 `[a-z0-9_]{1,32}`，如 `schema_unavailable` |
| `errorClass` | 失败的类别 | 受限码，如 `sqlstate_42703`；**不是报文** |
| `durationMs` | 这一步花了多久 | 进程时钟测出来的毫秒数 |
| `considered` / `produced` / `skipped` | 这一步数过的三个计数 | 只在跑完的步骤上出现 |

两条纪律：**引用只到 tick 号为止**——目标、工单、租约、任务、提交这些引用住在数据库里，
把副本抄进日志只会多出一份会漂移的东西，也会让「什么算敏感」在第二个地方重新判一遍；
**理由是受限码**——不规则形状（空格、斜杠、问号、中文、连接串）一律记 `unclassified`，
不把散文按字符挑成一个「看起来像原因码」的词。

页面结构自检的快照另有自己的一份字段表（`crates/evidence/src/selector_health.rs` 的
`SELECTOR_HEALTH_SNAPSHOT_FIELDS`，与插件 `src/shared/selectorHealth.js` 里的同名常量是同一份
合同的两侧），一条平台记录九个键：`platform`、`pageType`、`capability`、`checkedAt`、
`verifiedAt`、`checkedCategories`、`missingCategories`、`staleCategories`、`failureCounts`
（服务端比插件多最后一项：连续次数由本机留存层补上，页面看到的那一次里没有「连续几次」）。

快照里**没有**这两样，也不要去找：`pluginVersion`（报到自述里本来就有，存进
`plugin_installation.plugin_version`——同一件事不能有两个答案）、`ruleVersion`（今日它就是
`verifiedAt` 的别名，另起一个名字会让人以为存在一套独立的规则版本）。

白名单不是承诺，是测试判据：Rust 侧 `an_event_carries_only_whitelisted_fields` 与
`every_field_the_event_can_carry_is_whitelisted_and_used` 断言事件的字段**逐字等于**那张表
（多一个、少一个都变红），串证用例再从真实 tick 路径上验一遍；
`nothing_outside_the_field_whitelist_survives_into_the_snapshot` 断言一份夹带了选择器串、
DOM 文本、带签名的地址的载荷收下来之后那些键一个不剩。插件侧另有 node 用例断言出门前
只带快照字段。

### 7.2 这一节不证明什么

- 样例是**描出来的**，不是抓来的：它证明字段表长得对、查得到，不证明任何一次真实故障被这样
  串起来过（那要有一次真实提交，属真实平台访问，未授权）；
- 只覆盖本机三个常驻服务，不含部署机（Mac mini）与任何远端环境；
- 日志只带引用，**不带目标与工单的内容**：要回答「排出给谁、排的是什么」必须真的查库；
- 库里的步骤、决定与工单是采集链的事实，日志只是进入那条链的入口。两者不一致时以库为准，
  并把不一致本身当作一次待查的缺陷。


## 8. 本手册不证明什么

- 不证明部署机（Mac mini）或任何远端环境采用同一模型——这里只描述本机；
- 不授权服务自行执行迁移、访问平台或修改数据库；
- 不保证开机首次启动时迁移检查一定生效（见第 4 节的已知边界）。


## 9. COMMENT-RESEARCH-RESET-001 V1 的发布前条件

此段规定当前唯一评论研究路径；CI-AUTO-004 的 daily/Task B/P4/本地 Python 聚类实现是历史记录，不是 runtime 依赖。

1. 先在交付 head 执行 `bash scripts/test-comment-research-postgres.sh`、`npm test --prefix apps/pi-adapter` 与 `cargo check -p linggan-intelligence -p linggan-api -p linggan-worker`。前者会在随机隔离 PostgreSQL 中从历史 migration 完整应用到 `0085`，验证旧研究派生被显式退役、V2 Atom→Stable Problem 的受限归并、归属修正会生成新 derivation head、冻结 Run 仍可完成而整版旧结果撤出可读投影；它绝不访问开发库。
2. V1 不需要 Python/HDBSCAN/Leiden runtime。Pi adapter 只需在实际 runtime checkout 执行 `bash scripts/runtime/prepare-pi-adapter.sh --install`，再用 `--check` 验证固定 Node/npm 依赖。
3. 在运行目录更新前，通过本节既有受控 `install.sh` 取得 worker drain 回执。旧 worker 的在途调用不能在删除旧表期间继续写入；未结束调用必须保留 invocation ledger 的未知用量事实，不能计作零。
4. 更新后的代码仍不能自行迁移。取得 drain 后，从 canonical main 使用第 4 节的 `./scripts/local-runtime.sh migrate` 显式应用 `0068`–`0085`。`0069` 是终态删除 migration：清除旧研究派生和可能已存在的早期 V1 派生结果，不使用 `CASCADE`，并保留 Raw Comment/Evidence、作者归属、来源资格、通用模型连接/配置、embedding 设置和 invocation ledger；`0070` 固化 V1 derivation identity/read boundary：新 Run 选当前 head，冻结 Run 保留原输入可读性，不迁移或恢复任何旧研究结果；`0084`/`0085` 只增添 V2 Frame、closed-world Resolution 和可恢复 pair checkpoint，绝不重写既有 Problem 或原始评论。
5. migration 后安装并刷新服务，逐项核对 exact Git revision、migration ledger、三个 PID、`/health` 和 `:3000` 的 V1 页面。旧 route/page 不应再可访问。
6. 发布、保存连接或保存 policy 均不会调用真实模型；连续排程没有入口且保持关闭。只有用户在页面主动点击“开始研究”才会冻结 V1 Run 并发送已获许可的评论。

真实 provider 的语义质量与 Mog 业务验收不由上述基础设施步骤推断。


### 限定一个单次采集的语料到图谱实跑

保持常规采集处在 `recovery`。通过 `POST /api/collection/runs` 创建 `selected_works` 单次采集，最多 10 篇明确选中的作品，`commentMode` 为 `none`。在同一发布启动配置内，为 API、巡检 worker 和 AI 执行器传入同一个 `LINGGAN_SELECTED_COLLECTION_RUN=<runRef>@<Unix 秒到期时间>`，时限最长 24 小时。持久化的冻结清单决定工单和 AI 作品范围。在窗口内重新执行进程启动使用同一个 runRef 和原到期时间。`/health.selectedCollectionRun` 显示活动的引用或 `blocked`，常规采集恢复状态仍由 `collectionUpgradePhase` 表示。

受限运行对入选作品重新采集详情及媒资。从本轮接纳的详情继续复核当前材料和底稿。API 推进单次采集。巡检保留心跳和收尾，常规巡查与历史补采不排新单。已有本地媒体处理器继续处理已接纳的文件。AI 只自动执行这份清单上的 L1 和作者底稿主题研究，仍须通过现有模型配置、来源、许可和结果接纳检查。过期、暂停、权限撤销或引用无效时停止新派发。验收完成后先停止受限 AI 执行器接单并等在途调用结算，按单次采集的原有命令收尾，再撤掉启动配置并以 `recovery` 恢复 API。确认期间没有其他工单领取和外发，保留单次采集、原始回执和模型执行回执。

## 8. COLLECTION-UPGRADE-001 分阶段刷新与停止新访问

先应用 0096–0101，再从已合并 main 的最新脚本执行部署。部署源 `.env` 明确设
`LINGGAN_COLLECTION_UPGRADE_PHASE=recovery`；缺失/未知值同样为 recovery。`install.sh`
会同步该配置并受控 drain/restart。核对 `/health.collectionUpgradePhase`、readiness、
导航准备契约和部署 revision 后，才将部署源配置改为 `governance`，再次受控刷新。
recovery 下旧包的 Attempt 重放与 Submission 保持开放，不应清空浏览器数据库。

插件从本次 0.8.55 release-manifest 指定 ZIP/源码 dist 切换，保留同一个扩展 ID 与用户数据。
核验加载路径、版本和新的工位报到，不能把 ZIP 已生成写成实际插件已升级。

有问题时使用**新版二进制切回 recovery**：它能识别新台账、准备身份与 input_blocked。
不得重置远端 main，也不执行 down migration。旧二进制会将 input_blocked 误读为排队；
未经新库兼容实证不得切回旧二进制。恢复阶段的 PostgreSQL 用例证明禁止新 claim 时旧包仍可接纳。

历史处置工具默认只读（命令运行环境需设置正确的 `LINGGAN_LOCAL_DATABASE_URL`）：

`COLLECTION-REPLIES-CONTRACT-001` 的回复历史恢复使用同一个 `linggan-material-reproject` 运维入口，
但只处理旧任务把 `replyExpandLimit` 放入 `target`、且原处置恰为
`task_package_contract_mismatch` 的 replies Package。先执行 `0105` migration，再预览；
预览只读。`--apply` 在一个事务内用当前任务/包绑定与逐条回复关系 validator 重判，
将原始隔离判定留在同一 disposition 行的 `initial_*` 字段，并调用既有 Material 投影。
身份不符、已有投影或不完整的原包均不得恢复；关系不合格的记录不得准入，同包合法回复仍可恢复。该操作不扫描实时提交流程的历史，
不改不可变 Task、Attempt、CapturePackage 或 Receipt。共享库执行需受控发布授权和运行态核验。

```bash
cargo run --locked -p linggan-worker --bin linggan-material-reproject -- --requalify-replies
cargo run --locked -p linggan-worker --bin linggan-material-reproject -- --requalify-replies --apply
```

```bash
cargo run --locked -p linggan-worker --bin linggan-collection-repair > /tmp/collection-repair-preview.json
# 默认只展示最近 100 个对象；truncated=true 时可按原 taskId 精确查看：
cargo run --locked -p linggan-worker --bin linggan-collection-repair -- --task-id <UUID>
# 经逐项批准后的显式应用；UUID/hash 必须来自同一原始预览：
cargo run --locked -p linggan-worker --bin linggan-collection-repair -- --apply /tmp/collection-repair-preview.json --batch-id <UUID> --preview-hash <SHA256>
```

默认预览只 SELECT；应用逐项重新核对并输出批次/哈希/结果。每批最多 100 个对象，
每项锁等待 2 秒、语句 5 秒。冲突跳过而不强制重试，需重新预览；已成功项重放无额外事件。
仅停止有明确作用域、缺输入且尚无任何在途材料的 pending 通道。旧 released/in_progress、
已开始或有准备会话的对象不改写；本地 terminal/缺历史身份材料是 NOT_OBSERVED，需在原浏览器
另作逐项核验，不得据服务端预览批量复活。输入历史未知的失败预算不追溯猜造。
保存预览与应用 JSON 作为运维回执，原 Package、Receipt、失败历史均保留。
