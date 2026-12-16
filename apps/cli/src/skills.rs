use super::*;
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};

// Ship the same reviewed assets to Codex and Claude. Keep existing personal edits intact.
macro_rules! skill {
    ($name:literal $(, $extra:literal)*) => {
        ($name, &[
            ("SKILL.md", include_str!(concat!("../skills/", $name, "/SKILL.md"))),
            ("agents/openai.yaml", include_str!(concat!("../skills/", $name, "/agents/openai.yaml"))),
            $(($extra, include_str!(concat!("../skills/", $name, "/", $extra))),)*
        ])
    };
}
type Package = (&'static str, &'static [(&'static str, &'static str)]);
const PACKAGES: &[Package] = &[
    skill!("lgi-shared", "scripts/lgi_client.py"),
    skill!("lgi-research"),
    skill!("lgi-watch"),
    skill!("lgi-topics"),
    skill!("lgi-keywords", "scripts/batch.py"),
    skill!("lgi-export", "scripts/export.py"),
];

fn original(name: &str, file: &str, body: &[u8]) -> bool {
    let digest = hex::encode(Sha256::digest(body));
    file == "SKILL.md"
        && matches!(
            (name, digest.as_str()),
            (
                "lgi-research",
                "5c070b28a4004a734cec9e0ae7463df799015831ba8be8eabc8c745b7599a65f"
            ) | (
                "lgi-topics",
                "fd68e6d16d6d713c8edff258a105858e587baeda4ff38cb648a4c1fcfece32e9"
            ) | (
                "lgi-watch",
                "3d57c4859d89a3b09a2523a1e7ebfd90c888e56cbbb825259719b696b9664419"
            ) | (
                "lgi-shared",
                "03c73655c5686babf1b5c357fe2d36c7ccdfb47c0a85d917e6b5c8db5be1bf2b"
            ) | (
                "lgi-export",
                "3ffaa13fa478c5db8ee3f8d32c6448f5ea1bf80812ce430a72a1038197c932eb"
            ) | (
                "lgi-keywords",
                "a0031b85776e4806ed28de6247e630a1608098791ce0fb97eee82ebfab0afe45"
            )
        )
}

pub fn install(home: PathBuf) -> Result<Vec<String>> {
    let mut roots = vec![
        std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".codex")),
    ];
    if home.join(".claude").is_dir() {
        roots.push(home.join(".claude"));
    }
    let mut installed = Vec::new();
    let mut writes = Vec::new();
    for root in roots {
        for &(name, files) in PACKAGES {
            let dir = root.join("skills").join(name);
            for &(file, content) in files {
                let dest = dir.join(file);
                if dest.exists() {
                    let body = fs::read(&dest).map_err(|_| bad("无法核对本地技能文件"))?;
                    if body == content.as_bytes() {
                        continue;
                    }
                    if !original(name, file, &body) {
                        return Err(bad(&format!(
                            "请先备份或移走已有的同名技能文件 {}",
                            dest.display()
                        )));
                    }
                }
                writes.push((dest, content));
            }
            installed.push(dir.display().to_string());
        }
    }
    for (dest, content) in writes {
        fs::create_dir_all(dest.parent().ok_or_else(|| bad("无效技能路径"))?)
            .and_then(|()| fs::write(dest, content))
            .map_err(|_| bad("无法写入技能目录"))?;
    }
    Ok(installed)
}
