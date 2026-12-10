# 运营页面接口合同（OPS-HTTP-001）

> 状态: 权威当前
> 最后核对: 2026-10-23
> 适用范围: OPS-MIGRATION-001 第 D2 步（Issue #405）：一级页面「运营」四个二级页面读取的 JSON 接口、导出、历史封面图，以及业务选择的作用范围；第 D3 步（Issue #409）：总览读取与周、月加微目标的设定（本合同唯一的写接口）
> 事实来源: [PAGE-OPS-001](../design/pages/ops-page.md)、[PAGE-OPS-002](../design/pages/ops-overview-page.md)、[OPS-LEDGER-001](ops-ledger-001.md)、Mog 2026-10-13 的确认
> 冲突时以谁为准: [OPS-LAUNCH-001](../plans/active/ops-launch-001.md)、Mog 最新确认、AGENTS.md、OPS-LEDGER-001、真实 API/schema/代码

> **2026-10-23 边界：** 本文的历史读接口、目标修订和 `null`/未知语义仍有效；“所有运营接口只接受本机读取守卫、除目标外均只读”的结论仅描述迁入阶段。邀请会话、原生写命令、逐条批量回执和发布同步必须由 OPS-LAUNCH-001 的正式认证/HTTP 合同替代，不能把 localhost、前端隐藏按钮或成功 toast 当授权。
> **2026-10-26 范围补充：** 公网运营成员读取这三项台账时，`businesses`、`summary`、列表、导出和封面都按 [OPS-TEAM-RESPONSIBILITY-001](ops-team-responsibility-001.md) §5 的当前成员范围收窄；本合同下文“全部”仅表示该成员权限内的全部。概览和目标接口仍只供管理员使用。匿名请求、客户端传来的运营人筛选或历史姓名都不能扩大范围。
> 当前实现状态: D2、D3 已随 PR #407 / #415 上线；D3 三处修复随 PR #418 上线为 14ee80b1；Issue #417 的读屏说明跟进为候选，未合并部署

除 §4 设定目标外，接口只读（GET），沿用本机读取守卫：只接受本机访问，响应 `no-store`、`nosniff`。D2 不新增写接口；发布记录、账号与每日数据写入随 D4b。

## 1. 业务选择

参数 `domain`：省略或取 `all` 表示「全部业务」；取某个领域编号时只看该业务。

| 数据 | 「全部业务」 | 某个业务 |
|---|---|---|
| 账号 | 全部在台账的账号 | 归属该领域的账号 |
| 发布记录 | 全部 | 所属账号归属该领域的；没有账号的记录不出现 |
| 每日数据、本月加微 | 全部 | **不分业务**：照样返回全部，并带 `scope: "all_businesses"` 说明 |

可选业务只列有在台账账号的领域；账号都已在工作台删除的领域也不列出。传入的领域编号不存在，或没有在台账的账号，返回 404 `ops_business_not_found`。

## 2. 通用约定

- 除 §4 的设定目标外，都是只读的 GET。
- 只看在最新导出中的记录（`missing_since_batch_ref` 为空）；被合并的重复登记只出现在主记录的 `duplicates` 里。
- 日期一律是北京时间的业务日，格式 `YYYY-MM-DD`；「本月」是今天所在的北京时间月份。
- 未知或没有值返回 `null`，不返回 0；0 只表示已确认为零。
- 每个响应带 `asOf`：最近一次**历史导入**批次的导出时间与批次号，`{ "exportedAt"（UTC 时刻）, "exportedAtBeijing"（北京时间 `YYYY-MM-DD HH:MM`）, "batchRef" }`。从未导入时为 `null`；原生事实绝不伪造此值。
- 失败统一返回 `{ "operation": "local_read", "outcome": "unavailable", "code": "<代码>" }`：参数不合法 400 `ops_parameter_invalid`，业务不存在 404 `ops_business_not_found`，读取不可用 503 `ops_read_unavailable`，本机服务没有连数据库 503 `read_model_not_connected`。页面把代码翻成中文原因显示，不直接显示代码。

## 3. 接口

### `GET /api/local/ops/businesses`

可选业务：`[{ "domainRef", "name", "accountCount" }]`，按领域创建时间排序。`accountCount` 只数在台账的账号（不含已在工作台删除的账号），与账号管理的「总账号」一致。

### `GET /api/local/ops/account-creation-businesses`

已启用的团队成员可读取新增账号所用的业务选项。只返回已有运营台账账号的启用业务，每项包含 `domainRef` 和 `name`。台账筛选、账号数量及明细仍按当前成员的可见范围读取。

### `GET /api/local/ops/summary?domain=`

发布记录页读数条：

| 字段 | 含义 |
|---|---|
| `month` | 本月，`YYYY-MM` |
| `activeAccounts` / `ledgerAccounts` | 使用中与养号中的账号数 / 在台账的账号数 |
| `monthPublished` | 本月发布的主记录条数 |
| `effectivePublication` | 固定 `{ "state": "not_connected" }`，自动发现（D5）上线前不给数值 |
| `monthFollowersGained` | `{ "value", "scope": "all_businesses" }`，本月每日数据加微之和 |
| `monthHits` | 本月发布的小红书主记录中，最新阅读量 ≥ 5000 的条数 |
| `nativeDataPresent` | 是否存在有效原生运营事实。它只说明可读事实存在，不表示历史导入覆盖完整；在 `asOf=null` 时区分「尚无历史迁入但已有原生台账」与「完全没有数据」。 |

### `GET /api/local/ops/publications`

参数：`domain`、`operator`（发布人名，精确匹配）、`platform`（`xhs` / `douyin`）、`account`（账号名包含匹配）、`from` / `to`（业务日，含首尾）、`views=pending` 或 `views=hit`（二选一，其他取值返回 400 `ops_parameter_invalid`）、`publication_ref`（精确发布编号）、`page`（从 1 开始）。

- 排序：发布时间从新到旧；`views=pending` 时只返回小红书、阅读量未填的主记录，按发布时间从旧到新，最该补的排在前面。
- `views=hit` 只返回小红书、最新阅读量已填且达到爆款线（`items[].views.hit` 为真，同一常量 5,000）的主记录，仍按发布时间从新到旧，并与其他筛选和成员可见范围叠加；`total` 按筛选后的条数。抖音永不是爆款，阅读量未填的不计入。
- 每页 50 条。返回 `page`、`pageSize`、`total`、`totalPages`、`operators`（当前业务下全部发布人名，供页签使用）与 `items`。

每条 `item`：

| 字段 | 含义 |
|---|---|
| `ref` | 发布登记编号 |
| `creation` | 有效稿件关联的 `{ workId, domainRef, revisionId }`。只有可见此发布的稿件创建人或管理员可读取该关联。其他情况为 `null`。 |
| `source` | `imported`（历史工作台迁入）或 `native`（运营台账原生登记）；来源不可由页面猜测。 |
| `businessDate`、`publishedAt`、`dateState` | 业务日、原始发布时间、`as_recorded` / `suspect_year` |
| `platform`、`title`、`body`、`url` | 原值；`url` 是发布链接 |
| `account` | `{ "name", "ledgerState" }`；没有账号为 `null` |
| `publisher` | 发布人名或 `null` |
| `historicalOwnerState` | 迁入记录的最新归属核实状态。取值为 `matched`、`unresolved`、`conflict_pending`。未产生核实记录或原生发布为 `null`。 |
| `views` | `{ "state", "value", "asOf", "overdue", "hit" }`。`state` 取值：`value` 已填；`pending` 小红书未填；`optional` 抖音未填。`overdue` 表示小红书未填且发布已满 7 天，`hit` 表示小红书且 `value` ≥ 5000 |
| `likes`、`collects`、`comments`、`coverClickRate` | 迁入旧值或 `null` |
| `systemCheck` | 固定 `not_checked`，D5 前不给其他值 |
| `sync` | 当前登记版本所见的最新同步状态 `state`、准入决定 `decision`、决定代码 `decisionCode`、命令提交时刻 `submittedAt`、同版本上次详情回写时刻 `lastProjectedAt`。时刻采用 UTC ISO 8601。完整回执的 `requestRef` 仅发起人和管理员可见。 |
| `duplicates` | 被合并进来的重复登记：`[{ "businessDate" }]` |
| `cover` | `{ "available": true/false }`；为真时可读 `/ops/covers/{ref}`；source 为 imported、collected_cover、collected_image 或 null。 |

### `GET /api/local/ops/accounts?domain=&responsible=`

只列在台账的账号，按当前负责人、平台、账号名升序。`responsible` 为当前在职负责人的成员编号。账号接口对旧 `operator` 参数返回 400 `ops_account_responsible_required`，避免把旧的按人请求当成全部账号。`total` 与 `active` 从实际返回的 `items` 计数。`active` 仅数「运营中」，归档账号的状态为 `archived`。`responsibles` 返回当前业务和权限范围内的候选页签，每项含 `memberRef` 和 `displayName`。所选页签不影响候选集合。

每条 `item`：`ref`、`source`（`imported` / `native`）、`platform`、`name`、`profileUrl`、`deviceCode`、`followerCount`、`ipLocation`、`operator`、`status`、`isRetained`、`notes`，以及固定为 `{ "state": "not_filled" }` 的 `health`。账号健康改为运营手动填写，D4b 前没有值。

`syncIdentity` 是小红书账号在发布同步中的身份准备情况。`identified` 表示能从平台 ID 或有效主页识别作者，`duplicate` 表示当前用户可见的台账中多个有效账号使用同一作者身份。查重范围独立于业务和负责人页签。`short_link` 表示待展开主页短链，`homepage_required` 表示待补完整主页。`not_applicable` 用于抖音和归档的原生账号。

### `GET /api/local/ops/daily?domain=&operator=`

最近 200 行，按业务日从新到旧、同一天按运营人。返回 `scope`（固定 `all_businesses`）、`limit`、`operators`、`items` 与 `progress`。行内 `memberRef` 是原生日报的成员编号或迁入日报最近一次核对的归属，未核对归属时为 `null`。

填写进度 `progress` 按北京时间的原生填报日期分组，包括原生填报开始后的今天和昨天。每组返回 `date`、`weekday`、应填人数 `expected`、已填人数 `submitted` 和未填报姓名 `missing`。依据当前可见的正式运营名单，包含已激活的在营账号负责人及配置为只填推卡数的成员。正式运营填打开或加微，助理填推卡数，各自填写了适用指标即计入已填；明确填 0 有效。发布状态独立，历史迁入日报不填补原生日期的提交状态。历史日期按当前运营名单回看。

每条 `item`：

| 字段 | 含义 |
|---|---|
| `ref`、`businessDate`、`weekday`、`operator` | 原值；星期按业务日计算 |
| `published` | 该运营人当天的主记录条数。用原生成员编号或已核对的归属匹配，只有未核对人员的历史日报和历史发布按来源姓名匹配 |
| `linksOpened`、`followersGained` | 原值；原生行的 `null` 为未填，`0` 才是确认零；历史迁入的 `0` 保留其旧时无法区分的语义。 |
| `addRate` | `followersGained ÷ linksOpened`；打开为 0、任一指标未填或此日报已按推卡数填报时为 `null` |
| `hits` | 该运营人当天发布的小红书主记录中，最新阅读量 ≥ 5000 的条数 |
| `monthFollowersGained`、`monthPublished` | 当月截至该日按成员编号累计。加微同一成员同日优先用原生日报；已填推卡数的日报保留原值供审计，既有打开、加微字段不进入统计。累计发布从主发布记录计算，包含没有日报的发布日。未核对人员的历史值按来源姓名单独累计 |

### `GET /api/local/ops/export?kind=&format=&domain=`

`kind` 取 `accounts` / `publications` / `daily`，`format` 取 `csv` / `json`。导出当前业务下的全部记录，不分页；列与页面一致，另附来源记录号和数据截至时间。CSV 用 UTF-8 并带 BOM，便于表格软件直接打开；CSV 的「数据截至（北京时间）」列写 `YYYY-MM-DD HH:MM` 北京时间，JSON 的 `asOf` 保留 UTC 时刻。

### `GET /ops/covers/{ref}`

返回该发布的本地图片。优先展示历史迁入封面，其次使用当前登记版本经合格回执关联的本地封面，再使用首张可用正文图片。正文图片作为预览展示。发布记录权限和本地媒体交付校验均适用。没有合格图片时返回 404。

## 4. 总览与目标（D3）

口径见 [PAGE-OPS-002](../design/pages/ops-overview-page.md)。

- 时间段参数：`slice=yesterday|week|month|custom`；`custom` 时必须带 `from`、`to`（`YYYY-MM-DD`，北京时间的业务日，含首尾，最长 366 天）。参数不合法返回 400。
- 上期与本期天数相同，算法见 PAGE-OPS-002 §2。
- `completeThrough` 记录最近一次导出前的最后一个完整业务日，限定历史值的取数。所选日期内的原生登记直接进入本期。原生登记超出历史覆盖时，本期总量仍返回，上期和环比为空。没有历史覆盖或对应登记的指标保持未知。
- 「不分业务」的数字带 `dailyScope: "all_businesses"`。
- 接口只返回数字、名称和状态，结论文字由页面拼出。
- 未知一律为 `null`，不写 0。

### `GET /api/local/ops/overview?domain=&slice=&from=&to=`

返回所选时段的总览：

| 字段 | 内容 |
|---|---|
| `asOf` | 最近一次迁入的批次与导出时间（国际时间和北京时间）；还没迁入过时为 `null` |
| `businessSelected` | 是否选了某个业务 |
| `window` | `slice`、`today`、本周与本月的周期写法（`thisWeek`、`thisMonth`，供设定目标用）、`completeThrough`、`current`（日历上的本期）、`covered`（本期中已迁入的部分）、`previous`（存在可比完整天数时的匹配上期）；后三者都是 `{from, to, days}` |
| `nativeFacts` | 所选期间是否有原生指标或发布、最近登记日、原生发布数、链接打开、加微和小红书爆款数。登记与历史完整覆盖独立计量。 |
| `kpi` | 本期、上期：发布、链接打开、加微、转化率、爆款；有效发布为 `{"state": "not_connected"}`；各项环比（任一边未知或上期为 0 时为 `null`）；`dailyScope` |
| `funnel` | 发布 → 打开、打开 → 加微的转化率，本期与上期；选了业务时 `publishToOpenAvailable` 为 `false`（链接打开不分业务） |
| `target` | `state`：`set`（周期起止、目标值、按已登记加微计算的本期完成量和完成率、已结束自然日的时间进度、按已登记加微计算的每日还需（剩余天数含今天）、预计周期末、节奏 `achieved` / `on_track` / `behind`、最新修改记录）、`not_set`、`not_applicable`（自定义时段）；昨日与本周都按 `window.today` 所在 ISO 周读取，本月按今天所在月份，与对话框的 `thisWeek` / `thisMonth` 一致；完成量计至今天，节奏和预测使用连续覆盖的已结束天数及其加微总量。原生日期需每位应填加微的成员都有有效加微数，历史日期沿用导出覆盖。预测结合今日已登记数，结果以已登记累计为下限。缺少完整覆盖时预测为空，已达到目标时仍可识别 |
| `insights` | 自动结论的材料（类别 `pace` / `drag` / `review` 与相应数字、名单），最多 3 条 |
| `attention` | 今日必须处理：`items`（类别 `drop` / `zero_report` / `pending_views` / `owner_mismatch`、程度、运营人、账号、指标、本期与上期值、降幅、`count`、最早日期、`zeroMetrics`），只含排在前面的 5 项；`rest` 是其余各项（同样排序，页面折叠、点开在原处显示）；`hiddenCount` 等于 `rest` 的条数；`totalCount`。`count` 对待补阅读量是篇数，对负责人不一致是登记条数，对 `zero_report` 是本期有每日数据的天数；`zeroMetrics` 只在 `zero_report` 里有内容：本期每天都记 0 的指标及其上期值 |
| `ranking` / `rankingCovered` | 排行覆盖表示已有完整历史天数或可展示的运营数据。发布和爆款可为空，负责账号取有效当前负责人。仅填推卡数的日报本身不进入加微排行。近 7 天加微保留未填和零的区别。风险字段取自运营人最严重的提醒。 |
| `dailyOutput` | `days`、历史 `coveredTo`、运营人列表及逐日的登记发布数和已填写加微数。原生登记可出现在历史覆盖之后。 |
| `platformShare` | 所选时段已登记发布按平台汇总为 `{xhs, douyin}`。既没有已覆盖日也没有已登记发布时为 `null`。 |
| `matrix` | 按发布人和账号汇总登记发布与爆款。已有历史覆盖日或矩阵记录时 `covered` 为真；已移出台账或归档的账号标记为 `retired`。 |

### `GET /api/local/ops/overview/trend?domain=&granularity=day|week|month`

长趋势：按日近 90 天、按周近 12 周（ISO 周）、按月近 6 月，保留排到今天的时间桶；历史数值累计至 `completeThrough`，另计今天及以前的原生登记。回包另带 `asOf`、`completeThrough`、`nativeLatestBusinessDate`、`dailyScope`。每点包括：

- `start` / `label`：桶起始业务日与日期标签。
- `coverage`：`full`（截至今天应有的桶内日子均已迁入）、`partial`（只迁入部分）、`not_migrated`（桶内一天都没迁入，包括从未导入）。
- `coveredTo`：实际计算截至日；未覆盖为 `null`。周/月部分覆盖的数值只说明这一部分，页面可见说明「按 YYYY-MM-DD 及以前计算」，图的可访问名同样包含该说明，不外推整周/整月；今天之后的日期不参与覆盖判断。
- `followersGained` 不分业务，桶内没有已登记的加微数时为 `null`。
- `hits` 按发布日汇总。桶内既无历史覆盖也无原生发布时为 `null`。
- `nativeFacts` 表示桶中有原生登记。

### `GET /api/local/ops/targets?periodType=week|month&periodKey=`

这个周期的当前目标与全部修改记录，新的在前。周期写法为 `2026-W42` 或 `2026-10`。

### `POST /api/local/ops/targets`

设定目标，是本合同唯一的写接口。

- **请求限制**：只接受本机页面发出的请求（Host 为本机、同源），请求体必须是 JSON：`{ "periodType", "periodKey", "targetValue", "expectedRevision", "requestId" }`。
  - `targetValue`：1 到 1000000 的整数；
  - `expectedRevision`：页面看到的当前记录号，没有记录时为 `null`；
  - `requestId`：页面为这次保存生成的编号（UUID）。
- **回执**：每个请求都留回执，`outcome` 取下列之一：

  | `outcome` | 含义 |
  |---|---|
  | `accepted` | 追加了新的修改记录 |
  | `unchanged` | 目标值与当前相同，不追加修改记录 |
  | `stale` | `expectedRevision` 不是当前记录，未写入；回执带回当前记录 |

  回执里都带当前记录。
- **重复与冲突**：同一 `requestId` 再次提交，返回第一次的回执并标 `replayed: true`；同一 `requestId` 但内容不同，返回 409 `ops_target_request_conflict`。
- **失败**：参数不合法 400 `ops_parameter_invalid`；库不可用 503。

## 5. 不证明什么

- 接口只说明 Linggan 镜像里现在记着什么，不说明平台上的现状。
- `effectivePublication` 与 `systemCheck` 的固定取值表示能力未接入，不表示结果为零或未通过。
- 目标的修改记录只说明谁在何时把目标设成多少；登录（D4）之前「谁」只记到本机。
