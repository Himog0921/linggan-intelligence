//! Full qualified comment pagination for Topic Map; Study preview APIs stay bounded.
use super::*;

pub(crate) async fn eligible_sources_for_topic_research_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    as_of: &str,
    selections: &[(Uuid, StudySourceRole)],
) -> Result<Vec<StudySource>, StudySourceError> {
    let mut selected_roles = BTreeMap::new();
    for &(work, role) in selections {
        selected_roles
            .entry(work)
            .and_modify(|current: &mut StudySourceRole| *current = (*current).min(role))
            .or_insert(role);
    }
    let selections: Vec<_> = selected_roles.into_iter().collect();
    if selections.is_empty() {
        return Ok(Vec::new());
    }
    let mut sources = Vec::new();
    for selections in selections.chunks(100) {
        let mut after = (0, Uuid::nil());
        loop {
            let page = candidate_page(tx, domain, as_of, Some(selections), None, after).await?;
            let mut candidates = Vec::new();
            for row in &page {
                after = (row.try_get("rank")?, row.try_get("content_public_ref")?);
                if let Ok(candidate) = classify(row)? {
                    candidates.push(candidate);
                }
            }
            let page_sources = attach_context(tx, domain, as_of, candidates).await?;
            sources.extend(page_sources);
            if page.len() < SOURCE_PAGE_SIZE as usize {
                break;
            }
        }
    }
    Ok(sources)
}
