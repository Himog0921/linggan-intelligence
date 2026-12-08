# 模型与 Pi 本机运行说明

> 状态: 权威当前
> 最后核对: 2026-09-30
> 适用范围: COMMENT-RESEARCH-RESET-001 V1 的 Pi adapter 依赖、模型连接与受控调用
> 事实来源: `.nvmrc`、固定 npm lock、V1 worker/API 合同与本机 runtime 部署手册
> 冲突时以谁为准: 用户对真实外发/费用的授权、真实运行回执和当前代码

模型设置只管理连接、模型、V1 默认研究模型、embedding 配置及不可变调用账本。保存配置或进入评论研究不会发送评论；持续自动排程没有入口。

## 运行依赖

Pi adapter 使用 `.nvmrc` 固定的 Node 版本。运行：

```bash
bash scripts/runtime/prepare-pi-adapter.sh --install
bash scripts/runtime/prepare-pi-adapter.sh --check
npm test --prefix apps/pi-adapter
```

安装只在当前 checkout 的 `apps/pi-adapter/node_modules/` 执行 `npm ci --ignore-scripts`，并写入 gitignored 安装 hash；不读取模型凭据、不访问数据库或调用 provider。adapter 由构建该 Rust binary 的 checkout 定位，不能脱离来源目录单独搬运。

开发期正式凭据由 API 写入唯一的本机文件 SecretStore：`<LINGGAN_SUPPORT_DIR>/model-secrets/<workspace UUID>/<secret UUID>`，未显式设置 support dir 时使用 `~/Library/Application Support/Linggan Intelligence`。目录只允许当前用户访问（0700），每个凭据文件为 0600，写入先落同目录临时文件再原子替换；宽权限或符号链接会拒绝读写。API 与 worker 通过同一 workspace/secret 引用读写此目录，不查 macOS Keychain、不做第二路径回退。文件在磁盘上未额外加密；本机账户、磁盘和备份保护是使用条件。不得把 API key 写入 `.env`、数据库、日志、Git 或测试 fixture。

从旧版本升级时，先逐项从旧 Keychain 条目读入并校验新文件，切换到新 SecretStore 后删除旧条目；历史调用账本和配置版本不改。迁移失败时保留原件并停止切换，不能把缺钥作为成功模型调用。旧版本的 Keychain 使用方式仅是升级来源，不再是运行时合同。

## V1 调用边界

1. 用户在模型设置保存并测试可调用的生成模型，以及独立的 embedding 配置。
2. 用户在评论研究保存一次 policy（研究模型与单轮总 Token 限额）。这只保存策略；语义提取、向量候选与问题归并的每笔调用都附属该 Run 并写入通用调用账本。
3. 受控安装会在重启旧 API 前，以有界 `linggan-comment-worker --derive-current` 确定性补齐当前输入合同的评论派生；每次本机 API 启动在绑定 3000 前和常驻 `linggan-worker` 的循环中也会执行同一补齐。它们只读取已采集评论并写入可审计的派生记录，不保存 policy、不创建 Run，也不调用 provider；安装预热失败时旧 API 不重启，API 启动门失败时新 API 不绑定 3000。用户点击“开始研究”后，V1 才冻结当前普通用户且可读的评论；`linggan-comment-worker --execute [--once]` 依次执行语义提取、embedding、候选归并和结果发布。
4. 生成模型只输出 semantic Atom 或 same/new problem JSON；embedding 只返回向量。统计、membership、变化与发布由 Rust/SQL 校验和写入。
5. 每次调用落入通用 `linggan_model_invocation`：请求 hash、模型/连接版本、预留与实际用量、provider 失败及 V1 stage/run reference 可审计。adapter/provider 的短暂失败最多重试到队列上限；不兼容输入/配置与无效输出终态留痕，不阻塞后续 Item。

真实评论外发、费用和语义质量仅在用户主动开始一轮研究后产生；部署、保存策略、调用测试和本 runbook 不构成此授权。供应商测试应使用最小 synthetic input；真实材料需遵守当前用途、最小样本与输出边界。

## 评论研究派发的连接诊断

当前 `comment_understanding` 的外部调用回执可在 `linggan_model_invocation.result.diagnostic.connection` 查看。`startedAtUnixMs` 用于对齐本机日志，其余毫秒字段按同一调用内的单调时钟计时。缺失的阶段保留为 `null`。旧回执和未进入外部请求的调用没有连接诊断对象。

- `fetchStartedMs` 表示本地开始请求。`socketWriteStartedMs` 表示 HTTP 客户端已拿到套接字、即将写请求头。`requestBodySentMs` 表示客户端已写完请求体。这些事件均不能证明上游收到请求。
- `responseHeadersMs`、`firstBodyByteMs`、`bodyCompletedMs` 表示适配器收到响应头、首个非空响应块、正常读完响应体的时点。`terminalFrameMs` 只记录实际观察到的终帧。如果正常读完且未见终帧，可以与中途断开的流区分。
- `failureMs` 记录观察到的传输异常，`errorCode` 只保留预先允许的 Node 网络错误码。套接字只记录 `IPv4` 或 `IPv6`，回执没有地址、URL、请求头、原始错误或材料正文。

取证沿用现有 Node fetch 和 Pi SDK，评论研究每个条目仍只尝试一次。这些回执可以定位停在套接字分配前、等待 HTTP 响应、读取响应体或等待终帧。现有 HTTP 客户端的请求事件无法归属到底层 VPN、代理或上游服务中的哪一个节点中断，也无法可靠地把连接池事件拆成单笔 DNS、TCP、TLS 耗时。需要定位线路时，结合供应商或代理侧的时间记录复核。

## 验证边界

- `bash scripts/test-comment-research-postgres.sh`：随机隔离 PostgreSQL 的 V1 schema、queue、poison isolation、结果与 route proof；不访问共享数据库或 provider。
- `npm test --prefix apps/pi-adapter`：Pi SDK/transport/structured-output fixture proof；不含真实凭据或评论。
- `cargo test -p linggan-intelligence --test model_secrets_file --locked`：仅在随机系统临时目录写合成凭据，验证重启后读取、替换/删除和权限拒绝；不读取正式凭据。
- `docs/runbooks/local-runtime-deployment.md`：共享开发库 migration、runtime 切换与 :3000 验收的唯一运行步骤。

这些证明不等于真实 provider 可用、真实评论语义正确或用户业务验收。
