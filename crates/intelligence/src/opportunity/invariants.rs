//! Active opportunity invariant checks. Every check is a static read-only query; a check whose
//! tables do not exist yet is reported as unavailable rather than silently passing.

use linggan_storage_postgres::Database;
use serde::Serialize;
use sqlx::PgConnection;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvariantCheck {
    pub id: &'static str,
    pub name: &'static str,
    pub available: bool,
    pub violations: i64,
    pub missing_tables: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvariantReport {
    pub checks: Vec<InvariantCheck>,
    pub total_violations: i64,
    pub incomplete: bool,
}

impl InvariantReport {
    pub fn failed(&self) -> bool {
        self.total_violations > 0
    }
}

struct Definition {
    id: &'static str,
    name: &'static str,
    requires: &'static [&'static str],
    sql: &'static str,
}

const DEFINITIONS: &[Definition] = &[
    Definition {
        id: "I6",
        name: "mention_points_to_stable_comment",
        requires: &[
            "linggan_opportunity_comment_mention",
            "linggan_opportunity_comment_fact",
        ],
        sql: "SELECT count(*) FROM linggan_opportunity_comment_mention mention
              LEFT JOIN linggan_opportunity_comment_fact fact
                ON fact.content_ref = mention.content_ref
               AND fact.comment_external_id = mention.comment_external_id
              WHERE fact.content_ref IS NULL",
    },
    Definition {
        id: "I6b",
        name: "unknown_commenter_has_no_hash",
        requires: &["linggan_opportunity_comment_mention"],
        sql: "SELECT count(*) FROM linggan_opportunity_comment_mention
              WHERE (commenter_hash IS NULL)
                    <> (excluded_reason IS NOT DISTINCT FROM 'commenter_unknown')",
    },
    Definition {
        id: "I11",
        name: "platform_time_not_after_first_observation",
        requires: &[
            "linggan_material_comment_platform_time_current",
            "linggan_opportunity_comment_fact",
        ],
        sql: "SELECT count(*) FROM linggan_material_comment_platform_time_current platform
              JOIN linggan_opportunity_comment_fact fact
                ON fact.content_ref = platform.content_public_ref
               AND fact.comment_external_id = platform.comment_external_id
              WHERE platform.published_at > fact.first_observed_at",
    },
];

pub async fn check_invariants(database: &Database) -> Result<InvariantReport, sqlx::Error> {
    let mut connection = database.pool().acquire().await?;
    check_on_connection(&mut connection).await
}

async fn check_on_connection(connection: &mut PgConnection) -> Result<InvariantReport, sqlx::Error> {
    let mut checks = Vec::with_capacity(DEFINITIONS.len());
    for definition in DEFINITIONS {
        let mut missing_tables = Vec::new();
        for table in definition.requires {
            let present: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
                .bind(*table)
                .fetch_one(&mut *connection)
                .await?;
            if !present {
                missing_tables.push(*table);
            }
        }
        let violations = if missing_tables.is_empty() {
            sqlx::query_scalar::<_, i64>(definition.sql)
                .fetch_one(&mut *connection)
                .await?
        } else {
            0
        };
        checks.push(InvariantCheck {
            id: definition.id,
            name: definition.name,
            available: missing_tables.is_empty(),
            violations,
            missing_tables,
        });
    }
    let total_violations = checks.iter().map(|check| check.violations).sum();
    let incomplete = checks.iter().any(|check| !check.available);
    Ok(InvariantReport {
        checks,
        total_violations,
        incomplete,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn registry_covers_active_checks_once() {
        let ids: Vec<&str> = DEFINITIONS.iter().map(|definition| definition.id).collect();
        assert_eq!(ids, vec!["I6", "I6b", "I11"]);
        assert_eq!(ids.len(), ids.iter().collect::<HashSet<_>>().len());
        for definition in DEFINITIONS {
            assert!(!definition.name.is_empty());
            assert!(!definition.requires.is_empty());
            assert!(!definition.sql.is_empty());
        }
    }
}
