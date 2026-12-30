"""Refresh with a freshly built lgi; check during preflight without needing Rust."""

import hashlib
import json
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
CLI = REPO / "apps/cli"
SNAPSHOT = HERE / "catalog.json"


def inputs():
    digest = hashlib.sha256()
    for folder in ("src", "install", "skills"):
        for p in sorted((CLI / folder).rglob("*")):
            if (
                p.is_file()
                and "__pycache__" not in p.parts
                and not p.name.startswith(".")
            ):
                digest.update(
                    p.relative_to(CLI).as_posix().encode() + b"\0" + p.read_bytes()
                )
    digest.update((CLI / "Cargo.toml").read_bytes())
    lib = REPO / "crates/intelligence/src"
    for name in ("l1", "comment", "discovery", "system"):
        digest.update(
            (
                lib / f"ai_foundation/content_understanding/frozen_r21/{name}.md"
            ).read_bytes()
        )
    digest.update((lib / "insights/research/work_lane/method.txt").read_bytes())
    return digest.hexdigest()


def refresh():
    subprocess.run(["cargo", "build", "--locked", "-p", "lgi"], cwd=REPO, check=True)
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--format-version=1", "--no-deps"], cwd=REPO
    )
    binary = Path(json.loads(metadata)["target_directory"]) / "debug/lgi"

    def run(*args):
        return subprocess.check_output([binary, *args], text=True).strip()

    commands = json.loads(run("capabilities", "--json"))["data"]["commands"]
    for cmd in commands:
        cmd["help"] = run(*cmd["command"].split(), "--help")
    value = {
        "source": inputs(),
        "version": run("--version").split()[1],
        "commands": commands,
        "skills": sorted(p.parent.name for p in (CLI / "skills").glob("*/SKILL.md")),
    }
    SNAPSHOT.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n")


def catalog():
    value = json.loads(SNAPSHOT.read_text())
    if (
        f"# lgi-version: {value['version']}"
        not in (CLI / "install/install.sh").read_text().splitlines()
    ):
        raise SystemExit("请同步正式安装器版本")
    if value["source"] != inputs():
        raise SystemExit(
            "CLI 已变化。请同步团队手册的操作步骤与提问示例，再运行 python3 apps/web/cli-guide/sync.py --update 并提交 catalog.json。"
        )
    return value


if __name__ == "__main__":
    if sys.argv[1:] == ["--update"]:
        refresh()
    elif sys.argv[1:] != ["--check"]:
        raise SystemExit("sync.py --update | --check")
    catalog()
    subprocess.run(
        [sys.executable, "-B", HERE / "render.py"],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    print("CLI 使用手册、技能和命令目录已核对")
