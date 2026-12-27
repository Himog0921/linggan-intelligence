use super::{SOURCE_TABLES, SourceRevision, source_revision_query_in};
use sqlx::{Postgres, Transaction, types::Json};
use std::collections::BTreeMap;

const CLOCK_TABLE: &str = "linggan_material_media_disposition_event";
const INSTALL: &str =
    include_str!("../../../../../database/migrations/0307_topic_map_revisions.sql");

type Writers = BTreeMap<String, Vec<(i32, String)>>;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Stamp {
    coverage: String,
    vectors: Writers,
}

impl Stamp {
    // Always compare to the immutable full build, including on consecutive hits.
    pub(super) fn tables_to_scan(&self, current: &Self) -> Option<Vec<&'static str>> {
        if self.coverage != current.coverage {
            return None;
        }
        let mut tables = vec![CLOCK_TABLE];
        for &table in SOURCE_TABLES {
            if table != CLOCK_TABLE && self.vectors.get(table)? != current.vectors.get(table)? {
                tables.push(table);
            }
        }
        // The three reading authority filters query sibling tables.
        const READING: [&str; 3] = [
            "linggan_material_unit",
            "linggan_material_reading",
            "linggan_material_reading_selection",
        ];
        if READING.iter().any(|name| tables.contains(name)) {
            for table in READING {
                if !tables.contains(&table) {
                    tables.push(table);
                }
            }
        }
        Some(tables)
    }
}

pub(super) async fn capture(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<Option<Stamp>, sqlx::Error> {
    if std::env::var("LINGGAN_TOPIC_MAP_REVISION").as_deref() == Ok("off") {
        return Ok(None);
    }
    let tables = SOURCE_TABLES
        .iter()
        .copied()
        .filter(|t| *t != CLOCK_TABLE)
        .collect::<Vec<_>>();
    // A missing optional installation or access denial must not abort the
    // transaction containing the authoritative queries.
    // ROLLBACK TO alone leaves a subtransaction open, which prevents the
    // cold page builder from exporting this same snapshot to its readers.
    sqlx::query("SAVEPOINT topic_map_generation_probe")
        .execute(&mut **tx)
        .await?;
    let result = sqlx::query_as::<_, (String, Json<Writers>)>(include_str!("stamp.sql"))
        .bind(tables)
        .bind(
            INSTALL
                .split("$mark$")
                .nth(1)
                .expect("generation trigger body"),
        )
        .fetch_optional(&mut **tx)
        .await;
    if result.is_err() {
        sqlx::query("ROLLBACK TO SAVEPOINT topic_map_generation_probe")
            .execute(&mut **tx)
            .await?;
    }
    sqlx::query("RELEASE SAVEPOINT topic_map_generation_probe")
        .execute(&mut **tx)
        .await?;
    let stamp = result
        .ok()
        .flatten()
        .map(|(coverage, Json(vectors))| Stamp { coverage, vectors });
    Ok(stamp)
}

pub(super) async fn digest_in(
    tx: &mut Transaction<'_, Postgres>,
    baseline: Option<(&SourceRevision, &Stamp)>,
) -> Result<SourceRevision, sqlx::Error> {
    if let Some((revision, stamp)) = baseline
        && let Some(current) = capture(tx).await?
        && let Some(tables) = stamp.tables_to_scan(&current)
    {
        let candidate =
            source_revision_query_in(tx, false, None, Some((revision, tables)), true).await?;
        if candidate.schema == revision.schema {
            return Ok(candidate);
        }
    }
    source_revision_query_in(tx, false, None, None, true).await
}
