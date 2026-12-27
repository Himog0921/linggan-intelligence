use serde_json::Value;
use std::{fs, process::Command};
use uuid::Uuid;

#[test]
fn setup_installs_skills_in_an_empty_home_and_respects_existing_content() {
    let home = std::env::temp_dir().join(format!("lgi-{}", Uuid::new_v4()));
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_lgi"))
            .env("HOME", &home)
            .env_remove("CODEX_HOME")
            .args(["setup", "--skip-login", "--json"])
            .output()
            .unwrap()
    };
    fs::create_dir_all(home.join(".claude")).unwrap();
    let result = run();
    assert!(result.status.success());
    let receipt: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(receipt["data"]["skills"].as_array().unwrap().len(), 14);
    for app in [".codex", ".claude"] {
        let root = home.join(app).join("skills");
        assert!(!root.join("lgi-topics").exists());
        for entry in fs::read_dir("skills").unwrap() {
            let src = entry.unwrap().path();
            let dst = root.join(src.file_name().unwrap());
            for name in [
                "SKILL.md",
                "analysis.md",
                "agents/openai.yaml",
                "scripts/batch.py",
                "scripts/lgi_client.py",
                "scripts/export.py",
            ] {
                if src.join(name).is_file() {
                    assert_eq!(
                        fs::read(src.join(name)).unwrap(),
                        fs::read(dst.join(name)).unwrap()
                    );
                }
            }
        }
    }
    assert!(run().status.success());
    let file = home.join(".codex/skills/lgi-watch/SKILL.md");
    fs::write(&file, "personal").unwrap();
    assert!(!run().status.success());
    assert_eq!(fs::read_to_string(file).unwrap(), "personal");
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn shortcuts_report_access_and_writes() {
    let out = Command::new(env!("CARGO_BIN_EXE_lgi"))
        .args(["capabilities", "--json"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    for name in [
        "keywords collect",
        "keywords archive",
        "keywords status",
        "keywords receipt",
        "keywords works",
        "works metadata",
        "works find",
    ] {
        let row = v["data"]["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["command"] == name)
            .unwrap();
        assert_eq!(
            row["role"],
            if matches!(name, "keywords archive" | "works find") {
                "admin"
            } else {
                "researcher"
            }
        );
        assert_eq!(
            row["requiresApply"],
            matches!(name, "keywords collect" | "keywords archive")
        );
    }
    for name in ["collect", "watch", "research"] {
        let row = v["data"]["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["command"] == name)
            .unwrap();
        assert_eq!(row["role"], "researcher");
        assert_eq!(row["requiresApply"], true);
    }
}

#[test]
fn jobs_shortcut_respects_global_options_and_explicit_subcommands() {
    let help = |args: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_lgi"))
            .args(args.split_whitespace())
            .arg("--help")
            .output()
            .unwrap();
        assert!(output.status.success(), "{args}: {output:?}");
        output.stdout
    };
    let list = help("jobs list");
    for args in [
        "jobs --limit 2",
        "jobs --limit=2",
        "--json jobs --limit 2",
        "--domain jobs --server=http://localhost jobs --limit=2",
        "jobs --json --domain=demo --limit 2",
        "jobs --server http://localhost --limit=2",
    ] {
        assert_eq!(help(args), list, "{args}");
    }
    for action in ["list", "wait", "show", "resume"] {
        assert_eq!(
            help(&format!("jobs --json --domain jobs {action}")),
            help(&format!("jobs {action}"))
        );
    }
    assert_ne!(help("jobs"), list);
}
