//! Exact creator statistics first; only visible unjudged works expand full dossiers.
//! Research/manual support and full-text predicates always use canonical full reads.
use super::*;

pub async fn load_list(database: &Database, q: &CreatorScope) -> Result<Value, DiscoveryError> {
    load_list_timed(database, q).await.map(|(value, _)| value)
}

pub async fn load_list_timed(
    database: &Database,
    q: &CreatorScope,
) -> Result<(Value, ReadTimings), DiscoveryError> {
    load_projection(database, q, false).await
}

pub async fn load_card_list_timed(
    database: &Database,
    q: &CreatorScope,
) -> Result<(Value, ReadTimings), DiscoveryError> {
    load_projection(database, q, true).await
}

async fn load_projection(
    database: &Database,
    q: &CreatorScope,
    cards: bool,
) -> Result<(Value, ReadTimings), DiscoveryError> {
    q.validate().map_err(DiscoveryError::Invalid)?;
    let started = Instant::now();
    let mut timing = ReadTimings::default();
    let mut tx = database.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL jit=off").execute(&mut *tx).await?;
    timing.pool = started.elapsed();
    let value = read_in(&mut tx, q, &mut timing, cards).await?;
    tx.commit().await?;
    timing.read = started.elapsed();
    Ok((value, timing))
}

async fn read_in(
    tx: &mut Transaction<'_, Postgres>,
    q: &CreatorScope,
    timing: &mut ReadTimings,
    cards: bool,
) -> Result<Value, DiscoveryError> {
    let mut deferred = HashMap::new();
    let mut data =
        load_materials_scoped_in(tx, q, None, None, Some(&mut deferred), timing, None).await?;
    let aggregate_started = Instant::now();
    let mut page = aggregate(&data, q);
    timing.aggregate += aggregate_started.elapsed();
    if cards {
        for item in page["items"].as_array_mut().into_iter().flatten() {
            if let Some(works) = item["representatives"].as_array_mut() {
                works.truncate(1);
                if let Some(work) = works.first_mut().and_then(Value::as_object_mut) {
                    work.retain(|key, _| {
                        matches!(key.as_str(), "workRef" | "title" | "likes" | "relevance")
                    });
                }
            }
            item["representativesDeferred"] = json!(true);
        }
        return Ok(page);
    }
    let needed: HashSet<Uuid> = page["items"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|item| item["representatives"].as_array().into_iter().flatten())
        .filter_map(|work| work["workRef"].as_str()?.parse().ok())
        .filter(|reference| deferred.contains_key(reference))
        .collect();
    if needed.is_empty() {
        return Ok(page);
    }
    // The same transaction/as_of owns statistics, Current and dossier eligibility.
    // Reuse Current rather than repeating the whole domain/author metadata load.
    let currents: Vec<_> = needed
        .iter()
        .filter_map(|reference| deferred.get(reference))
        .collect();
    let dossier_started = Instant::now();
    let mut dossiers =
        crate::research_dossier::read_from_currents_in(tx, &currents, &data.as_of).await?;
    timing.dossier += dossier_started.elapsed();
    let representatives_started = Instant::now();
    for work in &mut data.works {
        if needed.contains(&work.work_ref) {
            let dossier = dossiers
                .remove(&work.work_ref)
                .ok_or(DiscoveryError::Invalid("dossier_unavailable"))?;
            material_read::hydrate(work, &data.domain, dossier);
        }
    }
    // No predicate input changes: only publish hydrated representatives. Exact
    // counts, same-work matches, author order and pagination were computed once.
    let hydrated: HashMap<_, _> = data
        .works
        .iter()
        .filter(|work| needed.contains(&work.work_ref))
        .map(|work| (work.work_ref, work))
        .collect();
    for item in page["items"].as_array_mut().into_iter().flatten() {
        for representative in item["representatives"].as_array_mut().into_iter().flatten() {
            let reference = representative["workRef"]
                .as_str()
                .and_then(|value| value.parse::<Uuid>().ok());
            if let Some(work) = reference.and_then(|reference| hydrated.get(&reference)) {
                *representative = json!(work);
            }
        }
    }
    timing.representatives += representatives_started.elapsed();
    Ok(page)
}
