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
    skill!("lgi-watch"),
    skill!("lgi-keywords", "scripts/batch.py"),
    skill!("lgi-export", "scripts/export.py"),
];

fn original(name: &str, file: &str, body: &[u8]) -> bool {
    let digest = hex::encode(Sha256::digest(body));
    // Allow the exact installed 0.6.0 assets to advance to the retired workflow.
    if matches!(
        (name, file, digest.as_str()),
        ("lgi-research", "SKILL.md", "a9e01c962d1bb7b298e513e85c318decce4440c9c349b2b874fa6f8f0dfae779")
            | ("lgi-research", "agents/openai.yaml", "e42d1522a74bb090d283ba88a409de8a63768f02a6ff4ddfc9d610fc280ee184")
            | ("lgi-batch", "SKILL.md", "df586b370aeabb66115229f6004bcd1192ba41a45a2b87ab50d5782bf9444c43")
            | ("lgi-batch", "agents/openai.yaml", "a01e32fac866d80c2238ac186f3bb5e902eb8455797953df4d1cefcfd2c93579")
            | ("lgi-shared", "SKILL.md", "9aae5642a387ee8b82884a168ea05be152c8f9bbf16361f03430267f4130db9e")
    ) {
        return true;
    }
    // Unmodified 0.4.0 and 0.4.1 packages can be updated in place, including Python helpers.
    if matches!(
        (name, file, digest.as_str()),
        (
            "lgi-research",
            "SKILL.md",
            "d0e2f7b5bd20f2a1e7503689ddb4642f9ee89a7002514dfef425eea5faac0917"
        ) | (
            "lgi-keywords",
            "SKILL.md",
            "92a96dcde71232177c608fbdd3b65d29563825b7de357a61846d6c1a6c761a74"
        ) | (
            "lgi-export",
            "SKILL.md",
            "f2c952df8d32a032e38361cf33d2acc6c079414074b437bcb7fc6e826175f8a8"
        ) | (
            "lgi-shared",
            "SKILL.md",
            "ef568d5f145672d789e995d59a62999e2642d13243b7fff71d8f9b85cd300cc7"
        ) | (
            "lgi-export",
            "SKILL.md",
            "1cbcaf559e29ec93f61dd0b8cff70e9f22c3060b4df3d54fe779cf46b0a015cf"
        ) | (
            "lgi-export",
            "scripts/export.py",
            "7cc100eef0b37f2b7de8fd0f92c72b6a58cca45d1ed23a89b6a9ec5bcac32873"
        ) | (
            "lgi-keywords",
            "SKILL.md",
            "996ccf6cc8326b387d7f587b3f2a9ff0c6309876dbe0fde3fae5d59712ee659d"
        ) | (
            "lgi-keywords",
            "scripts/batch.py",
            "cfe118e50308cc5b698a80a4b4ed37716ba7121f13598afc53719041aeaa1eed"
        ) | (
            "lgi-shared",
            "SKILL.md",
            "f88eec6a6639bea5f9db59767b645ba9697a9442298dc5b77a43025b916a1ad8"
        ) | (
            "lgi-shared",
            "scripts/lgi_client.py",
            "bf778185248c642469899bcbe9e17f32bc1d308d78c532313bd2e8d4fc9315fc"
        )
    ) {
        return true;
    }
    file == "SKILL.md"
        && matches!(
            (name, digest.as_str()),
            (
                "lgi-shared",
                "bb66705f8432fcade9b67da1ee0d95dbb729d2efec1447eab52a8539087e030c"
            ) | (
                "lgi-batch",
                "15f03a858499f379daf1942d5a355341e5cb0988b3a75dd59242df61fa4110e5"
            ) | (
                "lgi-shared",
                "d786d101eb852a93572540f4c1cd0cb8d3e3b14ce4a97444c72202f610c5a8c4"
            ) | (
                "lgi-export",
                "893a859c7e882a3e43c12d3357ea348b68e8bec119ca40853c681011def82b74"
            ) | (
                "lgi-research",
                "5c070b28a4004a734cec9e0ae7463df799015831ba8be8eabc8c745b7599a65f"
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
