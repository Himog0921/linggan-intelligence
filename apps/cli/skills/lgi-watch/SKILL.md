---
name: lgi-watch
description: 使用灵感 Intelligence 登记小红书观察作者或关键词，核对领域、目标关系及巡检状态。
---

用 lgi whoami --json 核对研究权限和领域。找不到程序时用 ~/.local/bin/lgi。用 lgi targets list --domain "领域" 查现有目标。

作者用 lgi watch "作者主页或稳定 ID" --domain "领域" --dry-run --json，关键词用 lgi watch -k "关键词" --domain "领域" --dry-run --json。作品链接不等于作者主页。核对目标、领域和已有关系。仅在用户要求登记时，将 --dry-run 替换为 --apply。回报目标编号和实际登记结果，短链未展开时不要猜测身份。

登记不会启动巡检。只有用户另行明确要求且有管理员权限时，才查看 lgi patrol --help 并预览相应规则。不要将登记扩展为批量采集。
