use super::*;
use std::process::{Command, Stdio};

pub fn interpreter(excel: bool) -> Result<std::path::PathBuf> {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| bad("找不到用户目录"))?;
    [
        home.join(".local/share/lgi/venv/bin/python3"),
        home.join(".cache/codex-runtimes/codex-primary-runtime/dependencies/python/bin/python3"),
        "python3".into(),
    ]
    .into_iter()
    .find(|bin| {
        Command::new(bin)
            .args([
                "-B",
                "-c",
                if excel {
                    "import openpyxl"
                } else {
                    "import sys;sys.exit(sys.version_info < (3,10))"
                },
            ])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
    .ok_or_else(|| {
        bad(if excel {
            "Excel 需要 Python 和 openpyxl，请重跑安装命令"
        } else {
            "请安装 Python 3.10 或更高版本"
        })
    })
}
