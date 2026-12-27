//! The page's exported snapshot has a finite domain scope. Preserve the
//! discovery projection for each work and its exact first live domain usage.
//! Do not cache cutoffs, decisions, dossiers or evidence across input groups.
use super::*;
use sqlx::postgres::PgRow;
use std::collections::BTreeSet;

pub struct TopicPageUsage {
    domain: Uuid,
    requested: HashSet<Uuid>,
    rows: HashMap<Uuid, PgRow>,
    platforms: HashMap<Uuid, String>,
}

impl TopicPageUsage {
    pub async fn preload(
        tx: &mut Transaction<'_, Postgres>,
        domain: Uuid,
        works: &[Uuid],
    ) -> Result<Self, sqlx::Error> {
        let rows = usage_rows_in(tx, domain, "primary", Some(works))
            .await?
            .into_iter()
            .map(|r| (r.get("content_public_ref"), r))
            .collect();
        let platforms = sqlx::query_as(
            "SELECT public_ref,platform FROM linggan_material_content WHERE public_ref=ANY($1)",
        )
        .bind(works)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect();
        Ok(Self {
            domain,
            requested: works.iter().copied().collect(),
            rows,
            platforms,
        })
    }

    pub(super) fn covers(&self, works: &[Uuid]) -> bool {
        works.iter().all(|work| self.requested.contains(work))
    }

    pub(super) fn platforms(&self, works: &[Uuid]) -> Vec<String> {
        works
            .iter()
            .filter(|work| self.rows.contains_key(work))
            .filter_map(|work| self.platforms.get(work).cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub(super) fn rows(&self, works: &[Uuid]) -> Vec<&PgRow> {
        works
            .iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter_map(|work| self.rows.get(work))
            .collect()
    }

    /// insights_research_usage contains only live domain_research usages.
    /// EXISTS(created_at <= cutoff) is exactly min(created_at) <= cutoff.
    /// Keep PostgreSQL timestamp comparison and all fractional digits.
    pub async fn allowed_at_in(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        domain: Uuid,
        works: &[Uuid],
        cutoff: &str,
    ) -> Result<Vec<Uuid>, sqlx::Error> {
        self.check_domain(domain)?;
        if !self.covers(works) {
            return sqlx::query_scalar("SELECT DISTINCT content_public_ref FROM insights_research_usage WHERE domain_ref=$1 AND content_public_ref=ANY($2) AND created_at<=$3::timestamptz")
                .bind(domain).bind(works).bind(cutoff).fetch_all(&mut **tx).await;
        }
        let (refs, times): (Vec<Uuid>, Vec<String>) = self
            .rows(works)
            .iter()
            .map(|row| {
                (
                    row.get::<Uuid, _>("content_public_ref"),
                    row.get::<String, _>("first_domain_use"),
                )
            })
            .unzip();
        sqlx::query_scalar("SELECT work FROM unnest($1::uuid[], $2::text[]) AS usage(work,first_use) WHERE first_use::timestamptz <= $3::timestamptz")
            .bind(refs).bind(times).bind(cutoff).fetch_all(&mut **tx).await
    }

    pub(super) fn check_domain(&self, domain: Uuid) -> Result<(), sqlx::Error> {
        if domain != self.domain {
            return Err(sqlx::Error::Protocol("invalid_topic_page_domain".into()));
        }
        Ok(())
    }
}

pub struct TopicPageMaterials<'a> {
    pub usage: &'a TopicPageUsage,
    pub dossiers: BTreeMap<Uuid, crate::research_dossier::ResearchDossier>,
}

pub(super) async fn usage_rows_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    role: &str,
    works: Option<&[Uuid]>,
) -> Result<Vec<PgRow>, sqlx::Error> {
    sqlx::query("SELECT content_public_ref,min(created_at)::text AS first_domain_use,COALESCE(min(created_at) FILTER(WHERE role=$2),min(created_at))::text AS first_added,linggan_human_moment(COALESCE(min(created_at) FILTER(WHERE role=$2),min(created_at))) AS first_added_display,(extract(epoch FROM COALESCE(min(created_at) FILTER(WHERE role=$2),min(created_at)))*1000)::bigint AS first_added_ms,(extract(epoch FROM min(created_at))*1000)::bigint AS first_domain_added_ms,to_char(min(created_at) AT TIME ZONE 'Asia/Shanghai','YYYY-MM-DD') AS first_domain_added_date,linggan_human_moment(min(created_at)) AS first_domain_added_display,array_agg(DISTINCT role) AS roles FROM insights_research_usage WHERE domain_ref=$1 AND use_kind='domain_research' AND ($3::uuid[] IS NULL OR content_public_ref=ANY($3)) GROUP BY content_public_ref")
        .bind(domain).bind(role).bind(works).fetch_all(&mut **tx).await
}
