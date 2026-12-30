"""Single source for the embedded and shareable CLI handbook."""

import html
import json

from sync import HERE, REPO, catalog

repo = REPO
meta = catalog()
caps = meta["commands"]
h = html.escape
url = "https://intelligence.lingganboom.fun"
install = f"curl -fsS {url}/cli/install.sh | /bin/sh"
icons = {
    "start": "M4 4h16v16H4z M8 9l3 3-3 3m5 0h4",
    "map": "M3 5l6-2 6 2 6-2v16l-6 2-6-2-6 2z M9 3v16m6-14v16",
    "people": "M3 20v-2a5 5 0 015-5h3a5 5 0 015 5v2m-3-13a3.5 3.5 0 11-7 0 3.5 3.5 0 017 0M16 4a3 3 0 010 6m1 3q4 0 4 6",
    "watch": "M2 12Q12 -3 22 12 12 27 2 12zm13 0a3 3 0 11-6 0 3 3 0 016 0",
    "single": "M5 3h10l4 4v14H5z M14 3v6h5M8 12h8m-8 4h5",
    "keywords": "M9 3L6 21m12-18-3 18M3 9h18M2 15h18",
    "batch": "M2 7l10-5 10 5-10 5zM2 12l10 5 10-5M2 17l10 5 10-5",
    "insights": "M4 4h5v5H4zM15 4h5v5h-5zM10 16h5v5h-5zM6.5 9v3.5h11V9m-5 3.5V16",
    "export": "M3 4h18v16H3zM3 10h18M3 15h18M10 4v16",
    "publications": "M4 5h16v16H4zM8 3v4m8-4v4M4 10h16m-12 5 3 3 5-5",
    "resume": "M3.5 10a9 9 0 119 11q-5 0-8-4M3 4v6h6M12 7v6l3 2",
    "prompts": "M3 4h18v13H9l-5 4v-4H3zM7 9h10M7 13h6",
    "commands": "M9 6l-6 6 6 6M15 6l6 6-6 6M13 4l-2 16",
    "faq": "M21 12a9 9 0 11-18 0 9 9 0 0118 0M9 9a3 3 0 116 0c0 3-3 2-3 5m0 2v1",
    "copy": "M8 8h12v13H8zM4 15V3h11",
    "arrow": "M4 12h16m-7-7 7 7-7 7",
    "external": "M5 19L19 5M6 5h13v13",
    "search": "M17 10.5a6.5 6.5 0 11-13 0 6.5 6.5 0 0113 0M15 15l6 6",
    "print": "M6 8V3h12v5M6 17H3V8h18v9h-3M6 14h12v7H6zM17 11h1",
    "menu": "M3 5h18M3 12h18M3 19h18",
    "close": "M5 5l14 14M5 19L19 5",
    "check": "M4 12l5 5L20 6",
    "down": "M6 9l6 6 6-6",
    "book": "M3 4h6l3 2 3-2h6v15h-6l-3 2-3-2H3zM12 6v15",
    "download": "M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5",
    "next": "M9 5l7 7-7 7",
    "laptop": "M4 4h16v13H4zM2 20h20",
    "tick": "M5 12l5 5L19 7",
}


def ic(k):
    return f'<svg class="ico" aria-hidden="true" viewBox="0 0 24 24"><path d="{icons[k]}"/></svg>'


groups = [
    (
        "新手入门",
        [("start", "安装与登录"), ("map", "功能总览"), ("people", "账号与权限")],
    ),
    (
        "任务教程",
        [
            ("watch", "添加观察目标"),
            ("single", "单篇采集与助手研究"),
            ("keywords", "关键词批量采集"),
            ("batch", "批量助手研究"),
            ("insights", "跨篇洞察与选题"),
            ("export", "查资料与导表"),
            ("publications", "团队发布记录"),
            ("resume", "查进度与接续"),
        ],
    ),
    (
        "工具与帮助",
        [("prompts", "提问模板"), ("commands", "命令速查"), ("faq", "常见问题")],
    ),
]
names = dict(x for g, ls in groups for x in ls)
group = {k: g for g, ls in groups for k, n in ls}
pages = {}
templates = []


def link(id, name=None):
    return f'<a href="#{id}">{name or names[id]}{ic("arrow")}</a>'


def jump(id, name=None):
    return f'<a class="simple" href="#{id}">{name or names[id]}</a>'


def block(s, kind="终端", label="复制", main=False):
    return f'<div class="snippet {"primary" if main else ""}"><div class="snippet-head"><span>{ic("start" if kind == "终端" else "prompts")}{kind}</span><button class="copy" type="button">{ic("copy")}<span>{label}</span></button></div><pre class="value">{h(s)}</pre></div>'


def cmd(s):
    return block(s)


def prompt(s, name="", tag="只读", key=None):
    if name:
        templates.append((name, tag, s, key or active))
    return block(s, "发给助手", "复制提问")


def note(t, flag="提示"):
    return f'<div class="notice"><b>{flag}</b><div>{t}</div></div>'


def para(t):
    return "<p>" + t + "</p>"


def sec(t, body):
    return '<section class="part"><h2>' + t + "</h2>" + body + "</section>"


def step(n, t, body, check=False):
    mark = (
        f'<label class="tick"><input type="checkbox" data-tick="{n}"><span>已完成</span></label>'
        if check
        else ""
    )
    return f'<section class="step"><div class="num">{n:02}</div><div class="stepbody"><div class="stephead"><h2>{t}</h2>{mark}</div>{body}</div></section>'


def detail(t, body, cls=""):
    return f'<details class="{cls}"><summary>{t}{ic("down")}</summary><div class="inner">{body}</div></details>'


def table(head, rows):
    s = (
        '<div class="table"><table><thead><tr>'
        + "".join("<th>" + a + "</th>" for a in head)
        + "</tr></thead><tbody>"
    )
    return (
        s
        + "".join(
            "<tr>"
            + "".join(f'<td data-th="{head[i]}">{a}</td>' for i, a in enumerate(r))
            + "</tr>"
            for r in rows
        )
        + "</tbody></table></div>"
    )


def begin(k, title, desc, role="", extra=""):
    global active
    active = k
    art = (HERE / "art.svg").read_text() if k == "start" else ""
    badge = f'<div class="role"><i></i>{role}</div>' if role else ""
    pages[k] = (
        f'<div class="intro"><div>{badge}<h1>{title}</h1><p>{desc}</p>{extra}</div>{art}</div>'
    )


def add(body):
    pages[active] += body


def related(*keys):
    return '<div class="links">' + "".join(link(x) for x in keys) + "</div>"


def term(s, comment=""):
    return detail(
        "想自己敲命令？查看终端示例",
        para(comment) + "".join(cmd(x) for x in s),
        "technical",
    )


def example(head, desc):
    return f'<div class="example"><b>{head}</b><p>{desc}</p></div>'


def tips(*rows):
    return '<ul class="tips">' + "".join("<li>" + x + "</li>" for x in rows) + "</ul>"


def key(s):
    return "<kbd>" + s + "</kbd>"


begin(
    "start",
    "第一次使用 Intelligence CLI",
    "在 Mac 上装好一次，以后就能在 Codex 或 Claude Code 里用中文做调研、整理表格和找选题。",
    extra='<div class="links">'
    + link("prompts", "已安装，直接复制提问")
    + jump("map", "看看能做什么")
    + "</div>",
)
add(
    """<div class="progress"><span>上手清单</span><div class="segments"><i></i><i></i><i></i><i></i></div><b id="progress">0 / 4</b><button id="reset" title="清空完成标记">重置</button></div>"""
)
add(
    step(
        1,
        "打开 Mac 终端",
        para(
            "按下 "
            + key("⌘")
            + " + "
            + key("空格")
            + "，输入「终端」，按回车。看到可以输入文字的窗口，就可以继续了。"
        )
        + detail(
            "我的电脑可以安装吗？",
            para(
                '点屏幕左上角的  菜单 →「关于本机」。芯片一栏写着 Apple M 系列即可。请使用原生终端。Intel Mac、Windows 和手机可以访问<a href="'
                + url
                + '" target="_blank" rel="noopener">网页版</a>。'
            )
            + para(
                "你需要自己的 Intelligence 团队账号。如要用中文交代任务，请先安装并登录 Codex 或 Claude Code。没有助手也能在终端使用基础命令。"
            ),
        ),
        True,
    )
)
add(
    step(
        2,
        "复制安装命令，粘贴后回车",
        para(
            "从 0.6.0 升级或首次安装都用这一行。安装后重启助手，新开对话。以后可用 <code>lgi update</code> 检查新版。点「复制命令」，切回终端，按 "
            + key("⌘")
            + " + "
            + key("V")
            + " 粘贴，再按回车。"
        )
        + block(install, "终端", "复制命令", True)
        + para(
            "等终端出现安装结果或浏览器授权页。已有版本无需卸载，脚本会从正式站下载当前版本，安装 <code>lgi</code>、更新 @SKILLS@ 个技能并检查 Excel 支持。"
        )
        + f'<div class="links"><a href="{url}/cli/install.sh" target="_blank" rel="noopener">查看官方安装脚本 {ic("external")}</a>{jump("faq", "安装报错怎么办？")}</div>',
        True,
    )
)
add(
    step(
        3,
        "在浏览器确认本人的账号",
        para("如果终端已经显示本人账号，直接去第 4 步。需要登录时，按下面的顺序操作。")
        + tips(
            "在打开的网页点「打开登录页」，用自己的团队账号登录。回到授权页，点「我已登录，继续」。",
            "对照终端与网页上的 <b>8 位配对码</b>。两处相同，并且是你刚发起的登录，才在 5 分钟内点「确认授权」。",
            "回到终端等授权结束。若 Mac 提示访问钥匙串，核对请求来自本次 <code>lgi</code> 且对应 <code>linggan.lgi</code>。密码只在系统弹窗输入。",
        )
        + detail(
            "没有弹出网页，或配对码已经过期",
            para(
                "在终端运行下面一行，打开终端显示的链接，重新核对配对码。不要把配对链接转给同事。"
            )
            + cmd("lgi login --no-open"),
        ),
        True,
    )
)
add(
    step(
        4,
        "新开终端检查，再试一句中文",
        para(
            "按 "
            + key("⌘")
            + " + "
            + key("N")
            + " 新开一个终端窗口，复制下面两行运行。"
        )
        + cmd("lgi --version\nlgi whoami")
        + example(
            "看到什么算成功？",
            "第一行显示 <code>lgi @VERSION@</code>，接着显示「已登录」、本人姓名和角色。研究员还应看到「可研究」以及领域名。如果安装的版本更高，请以该版本的帮助为准。",
        )
        + para(
            "完全退出并重新打开 Codex 或 Claude Code。选择一个用于保存结果的工作文件夹，新建对话。把下面这句话发给助手，<b>这一步不用打开终端</b>。"
        )
        + prompt(
            "请用 Intelligence CLI 检查我现在登录的是谁、能研究哪些领域、默认领域是什么。只查询，不修改设置。",
            "检查我的账号和权限",
        )
        + para(
            "助手返回的名字与终端一致，就可以开始了。没有研究领域时，先看"
            + jump("people", "权限说明")
            + "。"
        ),
        True,
    )
)
add(
    sec(
        "第一次上手，选一件小事试试",
        related("watch", "single", "keywords", "prompts")
        + para(
            "已打开的手册可直接阅读。复制只会把内容放进剪贴板，勾选进度也不会执行命令。安装、登录和访问站点需要联网。"
        ),
    )
)
begin(
    "map",
    "@VERSION@ 能做什么",
    "选择手上的材料，找到最短的操作路径。安装后在助手中直接用中文说明目的，助手会挑选相应的技能。",
)
add(
    sec(
        "按手头的材料选入口",
        table(
            ["你手里有", "想拿到什么", "从这里开始"],
            [
                ("作者主页或一个词", "先放进观察名单，暂时不采集", link("watch")),
                (
                    "手机分享文案、短链或完整链接",
                    "保存单篇，或进一步读懂这篇笔记",
                    link("single"),
                ),
                (
                    "多个词或关键词表",
                    "按词找一批笔记，去重做成 Excel",
                    link("keywords"),
                ),
                ("已入库的作品或调研计划", "给收藏较高的笔记做基础研究", link("batch")),
                (
                    "一批已有 L1 研究卡",
                    "找共同需求、内容机会和新选题",
                    link("insights"),
                ),
                (
                    "笔记编号、已有资料或评论",
                    "查原文、整理互动数据、导出表格",
                    link("export"),
                ),
                ("团队发布记录", "查发布记录与表现", link("publications")),
                (
                    "上次的 JSON 文件或任务号",
                    "确认进度，处理超时和缺口",
                    link("resume"),
                ),
            ],
        ),
    )
)
add(
    sec(
        "从两个关键词到一份选题清单",
        para(
            "示例领域是「考研自习」。换成你自己的授权领域。建议每次给项目建一个独立文件夹，把计划和表格放在一起。"
        )
        + "".join(
            step(i, t, b)
            for i, (t, b) in enumerate(
                [
                    (
                        "先看采集规模",
                        prompt(
                            "在「考研自习」领域，给「考研自习室」「冲刺计划」各安排最多 20 篇，按收藏排序，不采评论。把计划存为调研.json，先告诉我上限，不要提交。"
                        )
                        + para("两个词最多占 40 个位置，去重后的笔记可能少于 40 篇。"),
                    ),
                    (
                        "确认后采集和导表",
                        prompt(
                            "确认按刚才的调研.json 采集，按原范围执行，不加观察目标或巡检。结束后按作品去重，保留命中词和缺口，给我作品.xlsx。"
                        )
                        + note(
                            "会访问平台。站点已有自动研究设置可能产生费用。只想试用时请停在上一步。",
                            "执行前",
                        ),
                    ),
                    (
                        "复用已有卡，研究剩余笔记",
                        prompt(
                            "用已完成的调研.json，跨词去重后按收藏取前 10 篇。列出可复用、缺少研究和缺收藏数的篇数。在当前对话按项目提示词做剩余的基础研究，核对每条引文。只在本机保存报告.json 和研究.xlsx。"
                        ),
                    ),
                    (
                        "读证据，决定下一篇怎么写",
                        prompt(
                            "用报告.json 里的已有成果做跨篇洞察。按同一读者任务聚类，找本批仍没讲透的内容，最多推荐 3 题。附提纲、反例和可核对的原文，导出洞察.xlsx。不要补做研究。"
                        ),
                    ),
                ],
                1,
            )
        ),
    )
)
add(
    sec(
        "三个常见名词",
        table(
            ["名词", "你需要知道的事"],
            [
                ("CLI / lgi", "CLI 是命令行工具。lgi 是在终端里调用它的名字。"),
                (
                    "Skill / 技能",
                    "教助手如何调工具的操作说明。说清你要的结果即可，不需要背技能名。",
                ),
                (
                    "L1 / 基础研究",
                    "单篇笔记的历史摘要、标签、知识单元和证据。",
                ),
            ],
        ),
    )
)
begin(
    "people",
    "账号、领域与权限",
    "一个人用自己的账号登录。在网页和终端分别确认身份。网页能打开，并不代表 CLI 的会话仍然有效。",
)
add(
    sec(
        "先看自己的身份",
        cmd("lgi whoami")
        + para(
            "在输出里找「可研究」和「默认」。领域可以理解为团队划分的不同研究方向。这份手册以「考研自习」为例。"
        )
        + table(
            ["身份", "可以做什么", "还需要什么"],
            [
                (
                    "团队成员",
                    "查看授权范围内的发布记录",
                    "做采集或研究需要具体领域的授权",
                ),
                (
                    "领域研究员",
                    "在授权领域观察作者和词、采集单篇、按词调研、查历史理解和跨篇洞察",
                    "按本人批次导出互动数据。完整库检索、历史建档和巡检找管理员",
                ),
                (
                    "管理员",
                    "管理成员授权、查看完整证据库、配置巡检和发起历史建档",
                    "确认目标、范围和费用后再操作",
                ),
            ],
        )
        + note(
            "管理员在「运营 → 团队与权限 → 研究授权」里选择成员和领域，点击「授予研究权限」。撤权后无法继续读取受限内容，已受理的任务仍可能运行。",
            "如何开通",
        ),
    )
)
add(
    sec(
        "设置默认领域",
        para(
            "先查可用领域，再把示例中的名称换成你实际看到的名称。第二条命令会更改本机默认设置。"
        )
        + cmd("lgi domains list")
        + cmd('lgi use "考研自习"')
        + para(
            '只想临时换一次，在提问中明确写出领域，或在终端命令里加 <code>--domain "领域名"</code>。设置默认领域不会新增权限。'
        ),
    )
)
add(
    sec(
        "切换账号或退出",
        para(
            "浏览器授权页显示的会话有效期为 7 天。换账号时先退出 CLI，再在网页切到本人账号，然后运行登录命令。"
        )
        + cmd("lgi auth logout")
        + cmd("lgi login")
        + para(
            "请用新的 <code>lgi whoami</code> 结果复核。需要接续旧计划时，用原账号、站点和领域。"
        ),
    )
)
researcher = "领域研究员 / 管理员"
begin(
    "watch",
    "添加观察目标",
    "想以后留意一个作者或关键词，先登记到观察名单。登记时不会开启定时巡检。",
    researcher,
)
add(
    step(
        1,
        "准备作者主页或关键词",
        para(
            "观察作者时复制小红书作者主页或稳定的作者 ID。只有笔记链接时，请先走"
            + jump("single", "单篇采集")
            + "并明确说明是否还要登记作者。"
        )
        + prompt(
            "在「考研自习」领域，先核对「自习室」「冲刺计划」是否已经在观察名单里。给我登记预览，不保存，不采集。",
            "检查观察名单",
            "预览",
        ),
    )
)
add(
    step(
        2,
        "确认后再登记",
        prompt(
            "确认把上面两个关键词加入「考研自习」观察名单。已有目标复用，不要启动采集、历史建档或巡检。列出新增和复用结果。",
            "登记关键词",
            "登记",
        )
        + prompt(
            "把下面这个作者加入「考研自习」的观察名单。只登记，不采集，不巡检。请告诉我目标编号和当前巡检状态。\n【把此行换成作者主页或作者 ID】",
            "登记作者",
            "登记",
        )
        + example(
            "保存什么？",
            "目标编号 targetRef、目标类型和巡检状态。如果目标以前已开启巡检，复用目标不会自动替你关闭。",
        ),
    )
)
add(
    sec(
        "需要定期检查时",
        para(
            "巡检只开放给管理员。请先确认目标和已有规则，避免重复启用。关键词还需要满足巡检条件。"
        )
        + prompt(
            "请检查「考研自习」中「自习室」的目标编号、已有巡检规则和建档状态。预览每 24 小时巡检一次的设置，先别启用。",
            "预览巡检规则",
            "管理员",
        )
        + prompt(
            "先列出「考研自习」里这个目标的规则编号和当前状态。等我指定要暂停的规则后再操作，不要修改其他规则。",
            "准备暂停巡检",
            "管理员",
        )
        + term(
            [
                'lgi watch -k "自习室" --domain "考研自习" --dry-run',
                'lgi targets list --domain "考研自习"',
            ],
            "第一条只预览。第二条返回名单，列表有条数限制。没看到时先核对范围。",
        ),
    )
)
begin(
    "single",
    "采集和研究一篇笔记",
    "从手机分享文案、小红书 xhslink 短链或完整笔记链接开始。每次只给一篇。",
    researcher,
)
add(
    step(
        1,
        "在小红书里点「分享 → 复制链接」",
        para(
            "可以保留标题和「复制后前往小红书」等分享文字。把文案传到 Mac，再粘到下方提问的最后一行。不要把私人分享链接贴进公共群或手册搜索框。"
        )
        + prompt(
            "请在「考研自习」里预览下面这篇小红书笔记。告诉我将做什么、能否复用已有材料、还缺什么。先不要采集或研究。\n【替换为一整段手机分享文案】",
            "预览手机分享链接",
            "预览",
        )
        + para("短链预览通过只表示识别出了输入。实际访问时仍可能需要新的分享链接。"),
    )
)
add(
    step(
        2,
        "确认采集范围",
        note(
            "采集会访问平台。已有作品编号可以直接跳到第 4 步。",
            "执行前",
        )
        + prompt(
            "确认只把刚才那一篇采集到「考研自习」。本次采集一篇，不登记作者，不开巡检。完成后给我作品编号和材料缺口。",
            "只采集一篇",
            "采集",
        ),
    )
)
add(
    step(
        3,
        "核对是否真的完成",
        para("按任务编号核对采集结果。已有历史研究卡可按材料和引用状态核对。")
        + prompt(
            "只读核对刚才这篇的采集、图片或视频、评论与 L1 状态。把模型结论和原文证据分开列出，标出未完成项，不重发。",
            "核对单篇进度与证据",
        )
        + term(
            [
                'lgi collect --clipboard --domain "考研自习" --dry-run',
                'lgi result --domain "考研自习"',
            ],
            "第一条会读取当前剪贴板。请先把命令粘进终端，暂不按回车；再复制笔记分享文案，回到终端按回车。最后一条查本领域最近的单篇任务，有多项任务时按编号查。".replace(
                "；", "，"
            ),
        )
        + related("resume"),
    )
)
add(
    step(
        4,
        "让你正在用的助手完成研究",
        para(
            "在 Codex 或 Claude Code 里发送下面这段话。助手读取项目提示词和授权的文字材料，自己分析，CLI 逐条核对引文。你不用写 JSON 或提供模型密钥。"
        )
        + prompt(
            "用 Intelligence 研究刚才这篇笔记。优先复用有效的旧研究。缺少时，请你按项目 L1 提示词完成研究，附原句、出处和看不到的材料，把研究报告和 Excel 留在本机。",
            "让助手研究一篇笔记",
        )
        + note(
            "这一步不调用 Intelligence 的模型 API，使用当前助手的额度。研究材料会进入当前对话，请按团队许可使用。报告仅保存在本机，不会自动进入站内研究库或选题池。",
            "研究费用与去向",
        )
        + term(
            [
                "lgi research prompt --method l1",
                'lgi research prepare --domain "考研自习" --work 作品编号 --out 研究包.json',
            ],
            "作品编号要换成实际值。prepare 只准备材料，终端不会自己生成答案。将研究包交给当前助手，按包内 instructions 完成答卷。",
        ),
    )
)
add(
    sec(
        "从每日发现找素材",
        prompt(
            "查询「考研自习」的每日发现，按收藏量找 10 篇外部作品。选一篇查看站内研究进度、证据和缺口。只查已有数据。",
            "查看站内洞察",
        )
        + term(
            [
                'lgi discovery list --domain "考研自习" --sort collect_count --limit 10',
                "lgi discovery brief 发现编号",
                "lgi discovery evidence 发现编号 证据编号 --revision 卡片版本",
            ],
            "发现编号取 profile_ref，研究作品时另用作品编号。请勿混用。",
        ),
    )
)
begin(
    "keywords",
    "按关键词批量采集",
    "一次性调研适合找固定数量的笔记。多个词可以一起交给助手，跨词命中的同一篇作品只在明细里保留一行。",
    researcher,
)
add(
    step(
        1,
        "输入关键词，或交给助手一张表",
        para("几个词直接写在对话里。词很多时，上传文件或把它放进助手当前工作目录。")
        + table(
            ["文件", "填写方式"],
            [
                ("TXT", "每行一个词，不加表头。"),
                (
                    "CSV / XLSX",
                    "表头中保留一个名为「关键词」或 keyword 的列。Excel 读取第一张表。公式先粘贴成文本。",
                ),
            ],
        )
        + f'<button type="button" id="csv" class="outline">{ic("download")}下载关键词示例 CSV</button>',
    )
)
generator = (
    """<div class="maker"><div class="maker-head"><b>生成我的采集预览</b><button id="resetMaker">恢复示例</button></div>
<p>只在浏览器里拼好提问，不会访问平台。关键词每行一个，每个最多 80 个字符。</p>
<div class="formrow"><label>研究领域<input id="kwdomain" value="考研自习" maxlength="64"></label>
<label>每词最多几篇<input inputmode="numeric" id="kwlimit" type="number" min="1" max="200" value="20"></label>
<label>排序<select id="kwsort"><option>最多收藏</option><option>最新</option><option>综合</option><option>最多点赞</option><option>最多评论</option></select></label>
<label>评论范围<select id="kwcomments"><option>不采评论</option><option>每篇抽样 30 条评论</option><option>采集全部公开评论</option></select></label></div>
<label>关键词<textarea rows="3" id="kwlist">自习室
冲刺计划</textarea></label>
<div id="kwinfo" role="status"></div>"""
    + block("填写领域与关键词后自动生成。", "发给助手", "复制提问")
    + "</div>"
)
add(
    step(
        2,
        "先看每个词各采多少篇",
        generator
        + detail(
            "更多预览模板",
            prompt(
                "在「考研自习」里按「自习室」「冲刺计划」两个词，各取最多 20 篇，按收藏从多到少，不采评论。保存调研.json，先预览词数和总上限，不提交。",
                "按两个关键词预览采集",
                "预览",
            )
            + prompt(
                "读取我提供的关键词表，在「考研自习」里按输入顺序去重，每词最多 10 篇，按最新排序，评论只抽样 30 条。只生成计划，不执行。",
                "用关键词表做采集计划",
                "预览",
            ),
        )
        + tips(
            "每词上限为 1 至 200 篇。「每词 20 篇」与「合计 20 篇」含义不同。总量固定时写清各词如何分配。",
            "排序可选综合、最新、最多点赞、最多收藏、最多评论。评论可选不采、抽样 30 条或全部公开评论，实际以采集回执为准。",
            "2 个词各 20 篇，最多 40 个位置。复用作品也占位置，跨词重复和材料缺口都会影响最终数量。",
        ),
    )
)
add(
    step(
        3,
        "核对计划后提交，再导表",
        note(
            "此步骤会访问平台。洞察的研究审批范围可向领域管理员核对。",
            "执行前",
        )
        + prompt(
            "确认执行刚才的调研.json，严格按原计划采集，不登记观察目标，不开启巡检。完成后导出作品.xlsx，保留关键词命中关系、互动数据、作品编号和缺口。",
            "确认按计划采集并导表",
            "采集",
        )
        + example(
            "交付检查",
            "请保留调研.json 和作品.xlsx。两行关键词关系可能对应同一篇作品，按作品编号计算唯一篇数。",
        )
        + related("batch", "export", "resume"),
    )
)
add(
    sec(
        "管理员要补的是历史档案？",
        para(
            "历史建档针对已经登记的长期关键词，不支持限定固定篇数。需要从未完成部分继续时，请明确说「只补缺口」。"
        )
        + prompt(
            "请预览「考研自习」已观察关键词「自习室」的历史建档情况。只列出缺口和补齐操作，先不要访问平台或提交任务。",
            "预览历史建档缺口",
            "管理员",
        )
        + term(
            [
                'lgi keywords collect "自习室" --domain "考研自习" --limit 20 --sort most-collected --comments none --dry-run'
            ],
            "这是一个词的单次采集预览。多词计划由 lgi-keywords 技能的脚本处理。",
        ),
    )
)
begin(
    "batch",
    "让当前助手批量研究",
    "优先复用材料未变的研究。当前助手按项目提示词处理剩余笔记，保存本机报告。",
    researcher,
)
add(
    step(
        1,
        "请助手选篇并准备材料",
        prompt(
            "用上次的调研.json，按收藏取前 10 篇，去重并复用有效研究。剩下的按 Intelligence 提示词逐篇做基础研究。按原文核对每条引用，交付报告.json、研究.xlsx 和未完成清单。不要新采集。",
            "批量助手研究",
        )
        + para(
            "只想看规模时，在对话末尾加上「只生成研究包，先别分析」。有上次的本机报告时一起提供，助手可用 --reuse 核对同一账号、领域、方法和材料版本。明确要求重新研究才用 --fresh。"
        )
        + table(
            ["想做什么", "可以直接这样说"],
            [
                (
                    "基础研究 · l1",
                    "提炼作者要解决的问题、已采取的行动和限制，逐项附原句。",
                ),
                (
                    "原作成题 · tasks",
                    "从正文找读者能做的下一步。只有标题或缺证据时先暂缓。",
                ),
                (
                    "评论理解 · comments",
                    "只看每篇现有的前 20 条高赞评论样本，区分需求、做法和反例。",
                ),
                (
                    "独立发现 · signals",
                    "单独看读者发言，找出他们真正需要作的决定，并列出还缺什么证据。",
                ),
            ],
        )
        + prompt(
            "对这批作品做评论理解，再从读者原话独立发现每个问题的下一步。每篇最多看 20 条已有评论，不补采，分两份表交付。",
            "研究评论与读者需求",
        )
        + term(
            [
                "lgi research prepare --batch 调研.json --sort collects --top 10 --out 研究包.json",
                "lgi research status 研究包.json --answers 答卷.json",
                "lgi research finish 研究包.json --answers 答卷.json --out 报告.json --excel 研究.xlsx",
                "lgi insights prepare 报告.json --from-report --out 材料.json",
            ],
            "助手按研究包写完答卷后执行后两步。全部复用时省略 --answers 答卷.json。只完成部分时保留原答卷，补齐 remaining 里的作品后另存新报告。",
        )
        + para(
            "表格展示摘要和证据，完整答卷与限制在报告.json。校验通过代表引文可以在本次材料定位，仍需判断原句是否支持结论。"
        ),
    )
)
add(
    step(
        2,
        "只查历史研究时",
        prompt(
            "读取已完成的调研.json，跨词去重后按收藏数降序取前 10 篇。只生成研究.json。告诉我多少篇可复用、缺少成果、受阻或缺少收藏数。",
            "历史研究盘点",
            "预览",
        )
        + para(
            "也可以提供已完成的关键词采集任务编号，或多个已入库作品编号。每份计划用一种来源。可按收藏、点赞、评论或输入顺序选篇。已知的 0 会参与排序，未知值不参排，并列按输入顺序。前 N 篇有受阻项时不自动补位。"
        ),
    )
)
add(
    step(
        3,
        "核对原次研究并导出",
        prompt(
            "按原研究.json 查回进度，导出研究.xlsx。区分新完成、复用、等待、失败和未提交。请按原研究编号读取，不补做，不替换成最新卡。",
            "重导原批次研究",
        )
        + table(
            ["打开哪张表", "核对什么"],
            [
                ("调研概览 / 缺口", "选了多少篇、多少能读、哪些未参排或受阻。"),
                (
                    "研究卡 / 标签分布",
                    "看摘要和涉及篇数。标签按同一维度、原文完全相同统计。",
                ),
                (
                    "知识单元 / 证据",
                    "先筛同一篇的序号，再按证据编号核对。图片的识读和观察需回看原图。",
                ),
            ],
        )
        + term(
            [
                "lgi batch plan --batch 调研.json --sort collects --top 10 --out 研究.json",
                "lgi batch status 研究.json --wait --timeout 15m",
                "lgi batch report 研究.json --out 研究.xlsx",
            ],
            "在计划文件所在目录执行。状态和报告按原研究编号读取，导出使用新文件名。",
        )
        + related("insights", "resume"),
    )
)
begin(
    "insights",
    "把多篇研究变成候选选题",
    "用已有研究判断读者想完成什么、这批材料还缺哪一步、下一篇怎么写。",
    "已有 L1 研究",
)
add(
    step(
        1,
        "提供研究计划或完整回执",
        para(
            "优先交给助手本机 <code>报告.json</code>，或历史研究计划 <code>研究.json</code>。只有完整的 <code>batch report --json</code> 回执也能离线整理。只有 Excel 时，先找回原计划或原报告 JSON。"
        )
        + prompt(
            "用研究.json 的已有研究卡，把处境和目标相似的读者需求归组。每个需求至少由两篇不同笔记支持，单篇线索另列。附原文引用和反例。先不要拟题，不新增研究。",
            "找跨篇共同需求",
        )
        + para(
            "联网读取需要原账号、站点和领域。材料已变化或无法确认、没有有效证据的作品会记录缺口。离线结果反映保存当时的材料。"
        ),
    )
)
add(
    step(
        2,
        "从问题里挑内容机会",
        prompt(
            "继续用这份材料。逐组比较样本已经回答了什么、还没说清哪一步、建议从哪里切入，以及打算怎么验证。没证据就留空。",
            "发现内容机会",
        )
        + prompt(
            "从刚才的机会里最多推荐 3 个选题。给出标题、目标读者、形式、提纲、理由和原文证据。标明反例和适用边界。保存材料.json、归纳.json 和洞察.xlsx。不要写入选题池。",
            "生成带证据的选题清单",
        )
        + note(
            "助手阅读原文并撰写归纳稿，CLI 核对编号、统计和导表。不会额外启动站点模型任务。引用能定位，仍需核对句意。",
            "分工",
        ),
    )
)
add(
    step(
        3,
        "读懂七张表",
        table(
            ["查看顺序", "你要找的答案"],
            [
                ("调研范围", "入选、可用、被引用和未引用的样本有多少。"),
                (
                    "选题推荐 → 内容机会",
                    "按需求编号找到标题、提纲、内容切口与验证办法。",
                ),
                (
                    "需求聚类 → 引用证据",
                    "哪些作品支持，哪些提供反例。1/u3/ev5 表示作品序号 1、单元 u3、证据 ev5。",
                ),
                ("样本作品 → 缺口", "查回笔记标题、研究编号，以及材料为什么没有参与。"),
            ],
        )
        + para(
            "同篇多条证据只算一篇。先列未发现反例的候选，再列需要复核的候选。各组按独立支持篇数降序，并列沿用归纳顺序。上限只限制推荐题数，不裁掉需求或机会。"
        )
        + example(
            "为什么只推荐了两个选题？",
            "例如三篇自习室笔记里，两篇能用于讨论「如何复盘学习效果」，只有一篇提到门店充电。后者先保留为线索。样本频次不能代表市场规模，也不能预测咨询量。",
        )
        + prompt(
            "请回查第二个选题，把直接原句、图片观察和你的推断分开。找出最强的限制条件，告诉我还要补什么材料。",
            "检查建议有没有充分依据",
        )
        + term(
            [
                "lgi insights prepare 研究.json --out 材料.json",
                "lgi insights prepare 回执.json --from-report --out 离线材料.json",
                "lgi insights build 材料.json --analysis 归纳.json --top 3 --out 洞察.xlsx",
            ],
            "前两条是二选一的材料来源。第三条使用第一条的材料和配套归纳稿。助手会写归纳稿，纯终端用户可参考下方格式。",
        )
        + detail(
            "纯终端用户如何填写归纳稿",
            '<div class="reference">'
            + h(
                (repo / "apps/cli/skills/lgi-insights/analysis.md")
                .read_text()
                .split("以下为")[1]
                .split(" ```")[0]
            )
            .replace("```json", "")
            .replace("```", "")
            + "</div>".strip(),
        ).replace('class="reference">虚构示例', 'class="reference">以下为虚构示例')
        + related("publications"),
    )
)
begin(
    "export",
    "查已有资料，整理成 Excel",
    "如果只想用现有数据，请在第一句明确说「不要重新采集，不补做研究」。",
    researcher,
)
add(
    sec(
        "按范围查资料",
        prompt(
            "只用「考研自习」库里已有的数据，查标题含「自习室」的笔记。说明我的权限覆盖范围，列出标题、作者、发布时间、收藏和作品编号。不要采集。",
            "检索已有笔记",
        )
        + prompt(
            "在「考研自习」中查已有评论里提到「坐不住」的原话，按点赞排序。给出作品来源、原句、覆盖范围和缺口。不要重新采集评论。",
            "查评论原话",
        )
        + note(
            "研究员的普通作品目录只包含有合格评论的作品。管理员可用 works find 查完整证据库。目录里没搜到时，不能直接断言没入库。",
            "检索边界",
        ),
    )
)
add(
    sec(
        "选对数据表",
        table(
            ["你想要的结果", "优先提供", "数据范围"],
            [
                (
                    "采集明细与命中词",
                    "调研.json 或关键词任务编号",
                    "这次采集命中的作品",
                ),
                ("指定笔记的已有研究", "作品编号", "最新已存研究，可用性以材料为准"),
                ("当时做的 L1", "研究.json", "原计划中固定的研究编号"),
                (
                    "跨篇选题与证据",
                    "研究.json 或材料与归纳稿",
                    "这份样本中的归纳与依据",
                ),
            ],
        )
        + prompt(
            "只导出本人上次调研.json 中的笔记，明细按作品编号去重，另列命中词关系、互动数据、已有 L1 和缺口。保存为作品.xlsx，不新采集或补做研究。",
            "导出上次的笔记表",
        )
        + tips(
            "核对明细行数和唯一作品数。互动数据没有测到时保留空值，不把未知当成 0。",
            "平台显示的评论数和本次采到的评论量是两个数。按收藏排序时说明有多少篇具备可比较的数据。",
            "让助手给出文件路径和可打开的链接。再次导出使用新文件名，发给他人前核对材料权限。",
        )
        + term(
            [
                'lgi search "自习室" --type works --domain "考研自习"',
                'lgi comments search "坐不住" --sort likes --domain "考研自习"',
                'lgi works find "自习室" --domain "考研自习"',
            ],
            "前两条查已有目录与评论。最后一条仅限管理员。关键词批次 Excel 交给 lgi-export 技能生成。",
        ),
    )
)
begin(
    "publications",
    "查看发布记录",
    "周会前核对指定日期内的团队发布与表现，按当前台账权限读取。",
    "团队成员及以上",
)
add(
    sec(
        "核对发布与填报",
        prompt(
            "查询「考研自习」最近一周的团队发布记录，告诉我具体日期范围。分别列出有阅读数据、缺阅读数据和仍未到期的作品。",
            "核对团队发布记录",
        )
        + note(
            "总阅读量无法单独说明有多少目标读者或带来多少咨询。",
            "复盘口径",
        )
        + term(
            ['lgi ops publications --domain "考研自习" --page 1'],
            "查看发布记录第一页。指定日期或需要后续分页时，先检查命令速查。",
        ),
    )
)
begin(
    "resume",
    "任务中断了，如何继续",
    "先查原任务，再决定下一步。关掉终端或等待超时，服务端已受理的工作仍可能继续。",
)
add(
    sec(
        "先把这一句发给助手",
        prompt(
            "刚才的任务中断了。只查原计划和原回执，分别告诉我哪些成功、正在等待、未提交、受阻或失败。先不要重发、补采或启动新的研究。",
            "中断后核对原任务",
        )
        + para(
            "附上原来的 JSON 或任务编号。聊天记录不完整时先找工作目录，再查原账号和领域。不要改请求编号或另建同名计划。"
        ),
    )
)
add(
    sec(
        "用哪份文件、哪个编号",
        table(
            ["保留的东西", "它代表什么", "怎么接续"],
            [
                (
                    "调研.json",
                    "多个关键词的采集计划",
                    "请助手检查原计划各词状态。需要继续时只处理原授权范围内待提交的词。",
                ),
                (
                    "研究.json",
                    "批量 L1 的计划和回执",
                    "用 batch status 查进度；明确确认后才按原计划、原上限接续。",
                ),
                (
                    "材料.json + 归纳.json",
                    "跨篇证据和配套解读",
                    "可以本地重导洞察表。两份文件须属于同一次材料。",
                ),
                (
                    "jobRef / requestId",
                    "单篇任务号 / 提交请求号",
                    "用 jobs show、jobs wait。只有请求号时用 jobs show --request-id 查回。",
                ),
                (
                    "runRef / targetRef",
                    "关键词采集号 / 观察目标号",
                    "采集用 keywords status，观察名单用 targets list，历史建档另查 archive 回执。",
                ),
                (
                    "workRef / requestRef",
                    "作品编号 / 对应的研究编号",
                    "按作品查详情。取当时的 L1 时给出研究编号，勿和提交请求号混用。",
                ),
            ],
        )
        + term(
            [
                "lgi batch status 研究.json",
                'lgi jobs --limit=2 --domain "考研自习"',
                'lgi result --domain "考研自习"',
            ],
            "请按任务类型选一条。回执不明时先查询，避免重复提交。",
        ),
    )
)
add(
    sec(
        "读懂状态与退出码",
        table(
            ["代码", "看到的状态", "下一步"],
            [
                (
                    "0",
                    "preview / accepted / succeeded",
                    "分别表示预览、已受理、命令成功。查看内层采集与研究状态。",
                ),
                ("2", "invalid", "检查输入、参数、文件类型和输出是否重名。"),
                ("3", "forbidden / unauthorized", "核对登录、原账号和本领域权限。"),
                ("4", "blocked", "检查阻塞原因，运行 doctor，不循环重试。"),
                ("5", "failed", "保留原回执，按失败原因处理。"),
                ("6", "partial", "先看成功部分和缺口。若已生成表格请打开「缺口」。"),
                ("7", "waiting", "等待完成，用原文件或任务号继续查询。"),
                ("8", "unknown", "结果不明，核对原回执再决定是否重发。"),
            ],
        ),
    )
    + related("faq")
)
begin(
    "faq",
    "遇到问题，先查这里",
    "按你看到的提示展开。先做只读检查，保留原计划、编号和错误信息。",
)


def qa(q, a):
    add(detail(q, a, "qa"))


qa(
    "终端提示 command not found 或找不到 lgi",
    para(
        "安装结束后新开终端，试试完整路径。若能显示版本，请重开终端和助手。若文件不存在，在搭载 Apple 芯片的 Mac 原生终端重新安装。"
    )
    + cmd('"$HOME/.local/bin/lgi" --version')
    + related("start"),
)
qa(
    "网页登录了，终端却提示未登录或会话过期",
    para(
        "浏览器和 CLI 分别登录。运行登录命令并在本人浏览器核对 8 位码。提示凭据不匹配时用 Intelligence 网站账号，切勿把密码发给助手。"
    )
    + cmd("lgi login")
    + cmd("lgi whoami"),
)
qa(
    "没有弹出浏览器，或配对码失效",
    para(
        "用下面命令生成新的授权链接，在本人浏览器打开。配对码不同请取消，5 分钟内重新确认。"
    )
    + cmd("lgi login --no-open"),
)
qa(
    "钥匙串弹窗、登录一直卡住",
    para(
        "先检查其他桌面和窗口。升级后 macOS 可能重新询问。只确认本次 lgi 对 linggan.lgi 的请求，单次允许可能再次询问。若一直没有弹窗，用 Control + C 结束等待，再运行 lgi whoami。不要向任何人提供系统密码。"
    ),
)
qa(
    "没有可研究领域，或提示 403 / 无权限",
    para(
        "先核对登录人、默认领域和当前文件的原账号。请管理员在团队与权限里为本人开通对应领域。管理员专属操作不会因获得研究授权而自动开放。"
    )
    + related("people"),
)
qa(
    "助手说没有这个技能，或不知道怎么用 lgi",
    para(
        "确认已装 @VERSION@，完全退出助手再新建对话。Claude Code 用户请先初始化 Claude 用户目录，再重跑安装。仅需重新安装技能时可运行下面的命令。"
    )
    + cmd("lgi setup --skip-login")
    + para(
        "如果提示同名文件发生冲突，先备份自己的修改，移走提示中的冲突文件再升级。不要直接覆盖团队自定义内容。"
    ),
)
qa(
    "短链失效、看不到图片或采集受阻",
    para(
        "确认只粘贴了一篇。如果需要新分享，在手机里重新复制原笔记，交给助手按原任务号预览接续。请先确认缺哪层材料，避免重复采整篇。"
    )
    + cmd('lgi doctor --for collect --domain "考研自习"'),
)
qa(
    "如何核对研究记录和材料缺口",
    para(
        "换成实际领域执行下面的只读诊断。区分当前阻塞和历史预警。需要处理账号或站点配置时，把错误码和任务编号交给管理员。"
    )
    + cmd('lgi doctor --for collect --domain "考研自习"')
    + cmd('lgi doctor --for research --domain "考研自习"')
    + prompt(
        "请运行 Intelligence 的只读环境诊断，检查登录、研究领域、采集工位和媒体。把当前阻塞与历史警告分开，不采集、不试跑模型。",
        "只读检查环境",
    ),
)
qa(
    "导不出 Excel、缺少 Python 或 openpyxl",
    para(
        "安装器会检查 Python 3.10 及以上和 openpyxl 3.1 系列。先确保机器有符合条件的 Python 和网络，再执行官方更新命令。新文件名请使用 .xlsx。暂时可让助手交付可读取的 JSON 结果。"
    )
    + related("start"),
)
qa(
    "表格行数变少、排序不对、结果有空白",
    para(
        "先看调研概览和缺口。每词上限包含复用，跨词命中会去重，互动指标未知会被排除在对应排序外。图像证据要看模型观察列。研究员目录可能不含没有合格评论的笔记。"
    )
    + related("export"),
)
qa(
    "采集等待超时或退出码 6 / 7",
    para("等待超时不会取消任务。用原计划核对回执，保留已完成结果。")
    + related("resume"),
)
qa(
    "跨篇洞察没有推荐，或提示归纳稿不匹配",
    para(
        "查看可用作品和引用缺口。至少两篇独立支持才可推荐。检查 sampleId 是否属于同一份材料，归纳稿是否引用真实的作品、单元和证据。不要手改材料编号。"
    )
    + related("insights"),
)
qa(
    "网络报错、502 或下载中断",
    para(
        "先检查网络，稍后重新打开官方安装页。安装或更新下载失败可以重新执行安装命令。提交采集或研究后遇到网络错误，请先核对原任务是否已受理。"
    )
    + related("resume"),
)
add(
    sec(
        "仍然无法处理",
        para(
            "向管理员提供 CLI 版本、发生时间、领域、操作类型、退出码和任务编号。隐去密码、会话、配对码、签名链接和不必要的私人内容。"
        ),
    )
)
begin(
    "prompts",
    "复制一句话给助手",
    "下面的文字发给 Codex 或 Claude Code。可先换成你的研究领域，再选一条复制。需要文件或链接的，发送前请附上对应材料。",
)
add(
    note(
        "选择「采集」「登记」「研究」时，先核对上一步的计划和授权范围。标有「刚才」或「上次」的模板请在原对话使用，或附上对应的文件。",
        "发送前",
    )
)
add(
    """<div class="personal"><label for="domain">示例领域</label><input id="domain" maxlength="48" placeholder="考研自习" value="考研自习"><span>只替换模板里的「考研自习」，不修改 CLI 设置</span></div><div class="filters" id="promptFilters"></div><p id="pcount" class="count"></p>"""
)
for name, tag, s, k in templates:
    add(
        f'<section class="promptitem" data-filter="{tag}"><div class="meta"><span class="badge">{tag}</span>{link(k, "操作说明")}</div><h2>{name}</h2>'
        + block(s, "发给助手", "复制提问")
        + "</section>"
    )
begin(
    "commands",
    "命令速查",
    "收录正式版 @VERSION@ 的全部 @TOTAL@ 条命令。展开一行查看原版用法和参数。命令列表中的按钮只复制帮助命令，不会发起任务。",
)
add(
    detail(
        "如何读懂终端参数",
        table(
            ["写法", "含义"],
            [
                ("lgi --version", "显示当前版本。直接运行 lgi --help 查看总入口。"),
                (
                    "方括号和尖括号",
                    "方括号表示可选项，尖括号代表需要替换的内容。不要原样粘贴符号。编号从真实回执中取。",
                ),
                ("--domain", "指定本次领域。带空格的名称和路径请用英文双引号包裹。"),
                (
                    "--dry-run / --apply",
                    "支持这两个参数的操作可明确预览或确认执行。交互终端里 research、collect、watch 省略时可能询问是否提交。",
                ),
                (
                    "--json",
                    "输出机器可读的结果。不要把含个人信息的完整回执发到公开群。",
                ),
                (
                    "--request-id",
                    "在支持的写操作中使用 UUID 标记一次请求，重试时沿用原编号。",
                ),
                (
                    "--wait / --timeout",
                    "等待任务并限制本次等待时长，例如 15m。超时不取消任务。",
                ),
                ("--server", "全局选项，团队日常使用默认正式站即可。"),
                ("--help", "查看当前命令的完整参数。"),
            ],
        )
        + cmd("lgi capabilities --json"),
    )
)
descs = {
    "research prompt": "查看项目提示词和答卷格式",
    "research prepare": "按作品或批次生成当前助手的研究包",
    "research status": "查验已完成项和剩余作品",
    "research finish": "校验证据，保存本机 JSON 报告和 Excel",
    "discovery list": "筛选每日发现的外部作品",
    "discovery brief": "核对站内研究卡、进度与缺口",
    "discovery evidence": "按卡片版本查看原文证据",
    "update": "检查正式版本和升级方式，不安装",
    "setup": "安装内置技能并检查登录",
    "login": "在浏览器配对登录",
    "whoami": "查看当前账号、权限和默认领域",
    "use": "更改本机默认领域",
    "collect": "仅采集一篇笔记",
    "watch": "登记作者或关键词，不主动开启巡检",
    "result": "查看本领域最近一次单篇任务",
    "doctor": "诊断登录、服务、媒体和研究环境",
    "capabilities": "查看客户端命令、角色和影响范围",
    "auth login": "登录账号，支持旧版终端登录选项",
    "auth status": "核对 CLI 会话状态",
    "auth logout": "退出 CLI 会话",
    "domains list": "查看可见领域",
    "system status": "查看系统状态",
    "targets add": "登记观察目标",
    "targets list": "读取观察名单",
    "targets show": "查看目标详情及建档信息",
    "patrol list": "查看目标的巡检规则",
    "patrol enable": "启用定期巡检",
    "patrol pause": "暂停指定规则",
    "patrol resume": "恢复指定规则",
    "keywords collect": "按一个临时关键词采集一批",
    "keywords archive": "为长期观察的关键词建档或补缺口",
    "keywords receipt": "用请求编号找回采集回执",
    "keywords status": "查询关键词采集进度",
    "keywords works": "翻页查看本次笔记和材料缺口",
    "batch plan": "筛选作品并生成本地研究计划",
    "batch status": "查回任务状态，更新本地计划",
    "batch report": "读取原研究卡，导出批量研究报告",
    "insights prepare": "从计划取证，或离线整理已有报告",
    "insights build": "核对配套归纳稿，生成跨篇洞察表",
    "works find": "检索完整证据库，含无评论作品",
    "works metadata": "查看作者、发布时间和互动快照",
    "works collect": "按链接或已有作品采集",
    "works list": "浏览评论研究目录内的作品",
    "works show": "查看作品详情",
    "works dossier": "查看指定笔记的材料档案",
    "l1 show": "读取已有研究或指定研究编号",
    "jobs list": "列出近期单篇任务",
    "jobs show": "按任务或请求编号核对单篇任务",
    "jobs wait": "等待原单篇任务",
    "jobs resume": "用新的分享材料接续原任务",
    "search": "搜索作品标题和评论",
    "comments search": "查评论原话，可指定作品和点赞数",
    "ops publications": "分页查看团队发布记录",
}
if set(descs) != {c["command"] for c in caps}:
    raise SystemExit("请同步命令说明 " + str(set(descs) ^ {c["command"] for c in caps}))
roles = {
    "admin": "管理员",
    "member": "团队成员",
    "researcher": "研究员",
    "public": "通用",
}
effects = {
    "model": "模型研究",
    "configuration": "本机配置",
    "session": "会话操作",
    "read": "只读",
    "write": "写入",
    "resume": "接续任务",
    "external_capture": "采集相关",
    "local_file": "本地文件",
}
add(
    detail(
        "没有助手，如何用终端走完一批调研？",
        para(
            "先在一个新的工作文件夹打开终端并确认登录。下面以考研自习为例，换成实际领域，并逐条执行。只想看规模时，完成第 1 步就停。"
        )
        + step(
            1,
            "生成多词计划",
            para("下面使用默认 Codex 技能路径。使用其他安装目录时，换成实际技能路径。")
            + cmd(
                'python3 "$HOME/.codex/skills/lgi-keywords/scripts/batch.py" plan --domain "考研自习" --keyword "自习室" --keyword "冲刺计划" --limit 20 --sort most-collected --out 调研.json'
            ),
        )
        + step(
            2,
            "确认后执行，核对每个关键词",
            note(
                "先核对范围。以下第一条会实际采集，已有自动化可能产生费用。重复查询时只用第二条。",
                "执行前",
            )
            + cmd(
                'python3 "$HOME/.codex/skills/lgi-keywords/scripts/batch.py" submit --batch 调研.json --apply'
            )
            + cmd(
                'python3 "$HOME/.codex/skills/lgi-keywords/scripts/batch.py" status --batch 调研.json'
            ),
        )
        + step(
            3,
            "采集完成后导表",
            cmd(
                'python3 "$HOME/.codex/skills/lgi-export/scripts/export.py" --batch 调研.json --out 作品.xlsx'
            )
            + para(
                '如果 python3 缺少 openpyxl，可将 python3 替换为安装器创建的 <code>"$HOME/.local/share/lgi/venv/bin/python3"</code> 或 Codex 自带的 <code>"$HOME/.cache/codex-runtimes/codex-primary-runtime/dependencies/python/bin/python3"</code>，先确认对应路径存在。'
            ),
        )
        + step(
            4,
            "继续做研究或跨篇洞察",
            para(
                "用调研.json 生成研究.json。助手研究的制包步骤和跨篇归纳稿格式见下列教程，展开「终端示例」。"
            )
            + related("batch", "insights"),
        ),
    )
)
add(
    para(
        "按命令所需的最低角色筛选。管理员也能操作研究员和团队成员的功能。通用命令可在本机使用，部分诊断仍取决于登录状态。"
    )
)
add(
    '<div class="findline">'
    + ic("search")
    + '<input id="cmdfilter" placeholder="搜命令、功能或参数，如 --domain" aria-label="筛选命令"></div><div class="filters" id="cmdFilters"></div><p id="ccount" class="count"></p>'
)
for c in caps:
    k = c["command"]
    r = roles[c["role"]]
    e = effects[c["effect"]]
    if k == "auth status":
        e = "只读"
    if k == "insights prepare":
        r = "研究员"
        e = "取证与保存"
    tip = {
        "insights prepare": "使用 --from-report 读取已有完整 JSON 时可离线进行。",
        "keywords receipt": "历史建档回执需要管理员使用 --archive。",
        "works metadata": "研究员限本人批次作品。",
        "doctor": "运行诊断本身无需研究权限，受限检查取决于当前账号。",
        "insights build": "只处理本地材料和对应归纳稿。",
        "setup": "还会检查登录，需要时进入浏览器。",
        "keywords collect": "每词上限为 1 至 200。",
        "use": "只修改当前用户的默认领域。",
    }.get(k, "")
    add(
        f'<details class="command" data-filter="{r}"><summary><code>lgi {k}</code><span>{descs[k]}</span><small>{r}</small><small>{e}</small>{ic("down")}</summary><div class="inner">'
        + (para(tip) if tip else "")
        + block(f"lgi {k} --help", "终端", "复制帮助命令")
        + f'<pre class="help">{h(c["help"])}</pre></div></details>'
    )
add('<p id="none" hidden>没有匹配的命令。试试切换到「全部」，或缩短关键词。</p>')
skills = [
    ("shared", "核对账号、环境和领域"),
    ("comments", "评论理解和读者独立发现"),
    ("discovery", "每日发现和站内研究详情"),
    ("watch", "登记观察目标，管理巡检"),
    ("research", "单篇笔记、评论和 L1"),
    ("keywords", "关键词计划与批量调研"),
    ("batch", "选篇、批量 L1 与进度"),
    ("insights", "跨篇需求与选题建议"),
    ("export", "整理已有数据并导表"),
]
pages["map"] += sec(
    "@SKILLS@ 个技能分别负责什么",
    table(["技能", "适合的任务"], [(f"<code>lgi-{k}</code>", v) for k, v in skills])
    + para(
        "技能随安装器写入 Codex 技能目录，以及已有的 Claude 用户目录。助手可以组合多个技能。"
    )
    + related("prompts", "commands"),
)
order = list(names)
titles = {
    "新手入门": "start",
    "任务教程": "watch",
    "提问模板": "prompts",
    "命令速查": "commands",
    "常见问题": "faq",
}


def navrow(k, n):
    return f'<a href="#{k}" data-go="{k}">{ic(k)}<span>{n}</span></a>'


side = "".join(
    f'<div class="group"><div class="glabel">{g}</div>'
    + "".join(navrow(k, n) for k, n in ls)
    + "</div>"
    for g, ls in groups
)
topnav = "".join(f'<a data-top="{n}" href="#{k}">{n}</a>' for n, k in titles.items())
assert set(order) == set(pages)
articles = ""
for i, k in enumerate(order):
    prev = order[i - 1] if i else None
    nxt = order[i + 1] if i + 1 < len(order) else "start"
    foot = (
        f'<a href="#{prev}">上篇　{names[prev]}</a>' if prev else "<span></span>"
    ) + link(nxt, "下一篇　" + names[nxt] if nxt != "start" else "回到首页")
    articles += f'<article id="{k}" data-key="{k}" data-group="{group[k]}" data-name="{names[k]}" data-top="{group[k] if i < 11 else names[k]}">{pages[k]}<footer>{foot}</footer></article>'
if sorted("lgi-" + name for name, _ in skills) != meta["skills"]:
    raise SystemExit("请更新使用手册中的技能说明")
fonts = ""
for folder, font in [
    ("albertsans", "Albert"),
    ("jetbrainsmono", "Mono"),
    ("manrope", "Digits"),
]:
    file = next((repo / "apps/web/public/fonts/lids" / folder).glob("*.woff2"))
    fonts += f'@font-face{{font-family:{font};src:url("/ui-assets/fonts/lids/{folder}/{file.name}") format("woff2");font-weight:100 900;font-display:swap}}'
template = f"""<!doctype html>
<html lang="zh-CN" data-theme="linggan-intelligence"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Intelligence CLI 使用手册 · @VERSION@</title>
<noscript><style>article{{scroll-margin-top:110px}}.filters,.copy,.progress,.maker,#find,#print,#csv,.personal,.findline{{display:none!important}}</style></noscript><style>{fonts}{(HERE / "style.css").read_text()}</style></head>
<body>
{"".join(f'<template id="symbol-{k}">{ic(k)}</template>' for k in icons)}
<a href="#content" class="skip">跳到正文</a>
<header><div class="global">
<button id="menu" aria-label="打开目录" aria-expanded="false">{ic("menu")}</button>
<a class="brand" href="#start"><strong>LI</strong><div><b>Linggan Intelligence</b><span>领域情报工作台</span></div></a>
<nav class="top" aria-label="主要栏目">{topnav}</nav>
<div class="tools"><button id="find" aria-label="搜索手册">{ic("search")}<span>搜索手册</span><kbd>⌘ K</kbd></button>
<button class="outline" id="share">{ic("copy")}复制手册链接</button></div></div>
<div class="context"><div class="manual">{ic("book")}<b>CLI 使用手册</b><span>v@VERSION@</span></div><div class="crumb"><span id="area">新手入门</span><i>/</i><b id="chapter">安装与登录</b></div><button id="print" aria-label="打印手册">{ic("print")}<span>打印手册</span></button></div></header>
<div id="shade" hidden></div>
<aside id="sidebar"><div class="mobilehead">手册目录<button id="closeSide" aria-label="关闭目录">{ic("close")}</button></div><nav aria-label="章节目录">{side}</nav><div class="sidefoot"><span>版本 @VERSION@</span><span>团队使用手册</span></div></aside>
<main id="content" tabindex="-1"><noscript>当前为连续阅读模式。可手动选择文字复制。启用 JavaScript 可使用目录、搜索和复制功能。</noscript>{articles}</main>
<dialog aria-label="搜索手册" id="searchDialog"><div class="dialoghead">{ic("search")}<input id="q" type="search" aria-label="搜索关键词" autocomplete="off" placeholder="找任务、命令、问题，如「短链」"><button id="close" aria-label="关闭搜索">{ic("close")}</button></div><div id="results"></div></dialog>
<div class="toast" role="status" aria-live="polite" hidden></div>
<script src="__GUIDE_SCRIPT__"></script></body></html>"""
template = (
    template.replace("@VERSION@", meta["version"])
    .replace("@TOTAL@", str(len(caps)))
    .replace("@SKILLS@", str(len(skills)))
)
print(json.dumps({"version": meta["version"], "html": template}, ensure_ascii=False))
