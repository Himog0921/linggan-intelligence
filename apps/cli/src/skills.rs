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
    skill!("lgi-batch"),
    skill!("lgi-insights", "analysis.md"),
    skill!("lgi-discovery"),
    skill!("lgi-comments"),
    skill!("lgi-watch"),
    skill!("lgi-keywords", "scripts/batch.py"),
    skill!("lgi-export", "scripts/export.py"),
];

fn original(name: &str, file: &str, body: &[u8]) -> bool {
    let digest = hex::encode(Sha256::digest(body));
    let key = format!("{digest} {name}/{file}");
    include_str!("official-skills.txt")
        .lines()
        .any(|line| line == key)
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
    let mut retired = Vec::new();
    for root in roots {
        let previous = root.join("skills/lgi-topics/SKILL.md");
        if let Ok(bytes) = fs::read(&previous) {
            if original("lgi-topics", "SKILL.md", &bytes)
                && !previous.with_extension("md.retired").exists()
            {
                retired.push(previous);
            } else {
                eprintln!(
                    "旧选题技能保留在 {}，请核对自定义说明，旧周选题命令已停用",
                    previous.display()
                );
            }
        }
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
    for path in retired {
        fs::rename(&path, path.with_extension("md.retired"))
            .map_err(|_| bad("无法备份旧选题技能"))?;
    }
    for (dest, content) in writes {
        fs::create_dir_all(dest.parent().ok_or_else(|| bad("无效技能路径"))?)
            .and_then(|()| fs::write(dest, content))
            .map_err(|_| bad("无法写入技能目录"))?;
    }
    Ok(installed)
}
