use std::{
    io::Write,
    process::{Command, Stdio},
};

fn parse(text: &str) -> (i32, serde_json::Value) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lgi"))
        .env_remove("LGI_SERVER")
        .env_remove("LGI_SESSION")
        .args([
            "works",
            "collect",
            "--stdin",
            "--domain",
            "ADHD",
            "--dry-run",
            "--json",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    (
        output.status.code().unwrap(),
        serde_json::from_slice(&output.stdout).unwrap(),
    )
}
#[test]
fn phone_share_is_one_unresolved_link() {
    let (exit, v) = parse(
        "示例笔记 排版技巧... https://xhslink.com/o/DemoNote123 复制后前往【小红书】，好内容不容错过！",
    );
    assert_eq!(exit, 0);
    assert_eq!(v["status"], "preview");
    assert_eq!(v["data"]["link"], "https://xhslink.com/o/DemoNote123");
    assert!(v["data"]["workRef"].is_null());
    assert!(v["data"].get("l1").is_none());
}
#[test]
fn no_guessing_or_leaking_query() {
    assert_eq!(
        parse("https://xhslink.com/o/Ab1 https://xhslink.cn/a/Cd2").0,
        2
    );
    assert_eq!(
        parse("https://www.xiaohongshu.com/user/profile/1234567890abcdef12345678").0,
        2
    );
    let (exit, v) = parse(
        "https://www.xiaohongshu.com/explore/1234567890abcdef12345678?xsec_token=secret，复制",
    );
    assert_eq!(exit, 0);
    assert!(!v.to_string().contains("secret"));
}

#[test]
fn duplicate_links_and_punctuation_do_not_widen_the_scope() {
    let link = "https://xhslink.cn/a/CaseSensitive";
    let (exit, v) = parse(&format!("分享\n{link}，复制后打开 {link}。"));
    assert_eq!(exit, 0);
    assert_eq!(v["data"]["link"], link);
    assert_eq!(v["data"]["commentMode"], "none");
    assert_eq!(v["data"]["addAuthor"], false);
    assert_eq!(parse("没有分享链接").0, 2);
}
#[test]
fn capabilities_distinguish_read_and_execution() {
    let out = Command::new(env!("CARGO_BIN_EXE_lgi"))
        .args(["capabilities", "--json"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let commands = v["data"]["commands"].as_array().unwrap();
    for (name, write) in [
        ("targets add", true),
        ("patrol enable", true),
        ("jobs wait", false),
        ("works collect", true),
        ("l1 show", false),
    ] {
        assert_eq!(
            commands.iter().find(|r| r["command"] == name).unwrap()["requiresApply"],
            write
        )
    }
}

#[test]
fn legacy_research_producers_are_absent() {
    let output = Command::new(env!("CARGO_BIN_EXE_lgi"))
        .args(["capabilities", "--json"])
        .output()
        .unwrap();
    let data: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let commands = data["data"]["commands"].as_array().unwrap();
    for command in ["research", "l1 run", "l1 preview", "batch submit"] {
        assert!(!commands.iter().any(|row| row["command"] == command));
    }
    let collect = commands
        .iter()
        .find(|row| row["command"] == "works collect")
        .unwrap();
    assert!(
        !collect["options"]
            .as_array()
            .unwrap()
            .iter()
            .any(|option| option == "l1")
    );
}

#[test]
fn search_card_url_identifies_one_note_without_exposing_the_signature() {
    let (exit, v) = parse(
        "https://www.xiaohongshu.com/search_result/1234567890abcdef12345678?xsec_token=secret",
    );
    assert_eq!(exit, 0);
    assert_eq!(
        v["data"]["link"],
        "https://www.xiaohongshu.com/discovery/item/1234567890abcdef12345678"
    );
    assert!(!v.to_string().contains("secret"));
    assert_eq!(
        parse("https://www.xiaohongshu.com/search_result?keyword=example").0,
        2
    );
}
