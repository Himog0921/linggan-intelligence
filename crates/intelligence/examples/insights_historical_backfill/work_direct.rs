use linggan_intelligence::insights::research::direct_research;
use linggan_storage_postgres::Database;
use serde_json::Value;
use uuid::Uuid;

use super::{Result, actor};

pub(super) const USAGE: &str = "--work-direct-preview 清单 --domain 经营域UUID | --work-direct-apply 清单 --domain 经营域UUID --maintenance --approved-sha256 摘要";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Command<'a> {
    path: &'a str,
    domain: Uuid,
    approved_sha256: Option<&'a str>,
}

impl<'a> Command<'a> {
    pub(super) fn parse(args: &'a [String]) -> Result<Option<Self>> {
        let mode = args.first().map(String::as_str);
        let (path, domain, approved_sha256) = match (mode, args) {
            (Some("--work-direct-preview"), [_, path, flag, domain]) if flag == "--domain" => {
                (path, domain, None)
            }
            (Some("--work-direct-apply"), [_, path, flag, domain, window, approved, digest])
                if flag == "--domain"
                    && window == "--maintenance"
                    && approved == "--approved-sha256" =>
            {
                if digest.len() != 64
                    || !digest
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                {
                    return Err("批准摘要须为 64 位小写 SHA-256".into());
                }
                (path, domain, Some(digest.as_str()))
            }
            (Some("--work-direct-preview" | "--work-direct-apply"), _) => {
                return Err(format!("用法：{USAGE}").into());
            }
            _ => return Ok(None),
        };
        let domain = Uuid::parse_str(domain).map_err(|_| "请指定有效的经营域 UUID")?;
        if domain.is_nil() {
            return Err("请指定有效的经营域 UUID".into());
        }
        Ok(Some(Self {
            path,
            domain,
            approved_sha256,
        }))
    }

    pub(super) async fn execute(self, db: &Database) -> Result<Value> {
        let input = std::fs::read_to_string(self.path)?;
        let actor = actor()?;
        let report = match self.approved_sha256 {
            Some(approved) => serde_json::to_value(
                direct_research::apply(db, actor, self.domain, &input, approved).await?,
            )?,
            None => serde_json::to_value(
                direct_research::preview(db, actor, self.domain, &input).await?,
            )?,
        };
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::Command;
    use uuid::Uuid;

    const DOMAIN: &str = "00000000-0000-4000-8000-000000000001";
    const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).into()).collect()
    }

    #[test]
    fn direct_preview_reads_manifest_and_explicit_domain() {
        let args = args(&["--work-direct-preview", "fixture.json", "--domain", DOMAIN]);
        let command = Command::parse(&args).unwrap().unwrap();
        assert_eq!(command.path, "fixture.json");
        assert_eq!(command.domain, Uuid::parse_str(DOMAIN).unwrap());
        assert_eq!(command.approved_sha256, None);
    }

    #[test]
    fn direct_apply_requires_maintenance_and_canonical_approval_digest() {
        let command = [
            "--work-direct-apply",
            "fixture.json",
            "--domain",
            DOMAIN,
            "--maintenance",
            "--approved-sha256",
            DIGEST,
        ];
        let valid = args(&command);
        assert_eq!(
            Command::parse(&valid).unwrap().unwrap().approved_sha256,
            Some(DIGEST)
        );
        assert!(Command::parse(&args(&command[..4])).is_err());
        let without_window = [&command[..4], &command[5..]].concat();
        assert!(Command::parse(&args(&without_window)).is_err());
        let mut invalid = command;
        invalid[6] = "-";
        assert!(Command::parse(&args(&invalid)).is_err());
        invalid[6] = "0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(Command::parse(&args(&invalid)).is_err());
    }

    #[test]
    fn direct_commands_reject_missing_or_invalid_domain_without_claiming_legacy_modes() {
        assert!(Command::parse(&args(&["--work-direct-preview", "fixture.json"])).is_err());
        for domain in ["invalid", "00000000-0000-0000-0000-000000000000"] {
            let args = args(&["--work-direct-preview", "fixture.json", "--domain", domain]);
            assert!(Command::parse(&args).is_err());
        }
        assert!(
            Command::parse(&args(&["--work-reuse-preview", "fixture.json"]))
                .unwrap()
                .is_none()
        );
    }
}
