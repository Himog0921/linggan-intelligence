//! Page-scoped eligibility. No result may survive the exported snapshot.
//! Only the Core page calls preload. Non-Core readers retain the full
//! comment inventory and perform the original lookups in their transaction.
use super::{BTreeSet, OnceCell, Uuid, Value};

#[derive(Default)]
pub(crate) struct PageSources {
    pub(super) usage: Option<linggan_evidence::creator_discovery::TopicPageUsage>,
    pub(super) history:
        Option<std::sync::Arc<crate::ai_foundation::content_understanding::CoreHistory>>,
    pub(super) catalog: OnceCell<Value>,
    pub(super) membership: Option<Membership>,
}

pub(super) struct Membership {
    pub(super) primary: BTreeSet<Uuid>,
    pub(super) core: BTreeSet<Uuid>,
}

impl PageSources {
    pub(crate) fn card_scope(&self, works: &[Uuid]) -> Option<Vec<Uuid>> {
        let membership = self.membership.as_ref()?;
        Some(
            works
                .iter()
                .copied()
                .filter(|work| membership.primary.contains(work) && membership.core.contains(work))
                .collect(),
        )
    }

    pub(crate) async fn preload(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        domain: Uuid,
        works: BTreeSet<Uuid>,
        snapshot: &crate::topic_map::page_snapshot::PageSnapshot,
    ) -> Result<Self, sqlx::Error> {
        let works: Vec<_> = works.into_iter().collect();
        let primary = sqlx::query_scalar("SELECT DISTINCT content_public_ref FROM insights_research_usage WHERE domain_ref=$1 AND role='primary' AND content_public_ref=ANY($2)")
            .bind(domain).bind(&works).fetch_all(&mut **tx).await?.into_iter().collect();
        let core = sqlx::query_scalar("SELECT DISTINCT w.work_ref FROM linggan_topic_research_window w JOIN linggan_topic_research_run r USING(run_ref) WHERE r.domain_ref=$1 AND w.work_ref=ANY($2) AND w.input_refs->>'inputContract'=$3")
            .bind(domain).bind(&works).bind(super::super::CORE_INPUT_CONTRACT).fetch_all(&mut **tx).await?.into_iter().collect();
        Ok(Self {
            catalog: OnceCell::new(),
            history: Some(snapshot.history.clone()),
            usage: Some(
                linggan_evidence::creator_discovery::TopicPageUsage::preload(tx, domain, &works)
                    .await?,
            ),
            membership: Some(Membership { primary, core }),
        })
    }
}
