---
name: lgi-topics
description: 通过灵感 Intelligence 查询本周选题、入选依据、发布台账，适用于运营、组长和研究人员的只读复盘。
---

使用 lgi 或 ~/.local/bin/lgi。先用 lgi whoami --json 和 lgi domains list 查看账号和默认领域。必要时让用户本人完成 lgi login 的浏览器授权。

用 lgi topics week --domain "领域" --json 查看 data.picks。用返回的 pickRef 运行 lgi topics explain 入选编号 --domain "领域" --week current --json，保持周次和领域一致。根据 pick、rules 和 detail 区分系统依据和你的建议，说明缺失明细。
用 lgi ops publications --domain "领域" --page 1 --json 查看发布记录，必要时翻页。未知阅读量、无权限、空列表和接口失败分别说明。不要为查询触发采集或模型研究。
