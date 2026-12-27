//! Batch independently qualified Core windows in a single exported snapshot.
//! The existing reader remains the only authority for material and Core eligibility.
use super::{BTreeSet, FrozenScope, FrozenScopes, HashMap, ResearchInput, Uuid};

struct Request {
    key: FrozenScope,
    works: BTreeSet<Uuid>,
    cutoff: String,
    floor: Option<String>,
}

pub(super) struct Group(Vec<Request>);

impl Group {
    pub(super) fn scope(&self) -> &FrozenScope {
        &self.0[0].key
    }

    pub(super) fn works(&self) -> Vec<Uuid> {
        self.0
            .iter()
            .flat_map(|r| r.works.iter().copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    // from_core rebuilds all fragment identities. As in the ordinary source
    // reader, the normalized UTC cutoff is in coverage; the external lookup
    // key retains the manifest's original text (including offset and precision).
    pub(super) fn restore(
        self,
        values: Vec<ResearchInput>,
        out: &mut HashMap<FrozenScope, Vec<ResearchInput>>,
    ) {
        for request in &self.0 {
            out.insert(request.key.clone(), Vec::new());
        }
        for input in values {
            let consumers: Vec<_> = self
                .0
                .iter()
                .filter(|r| r.works.contains(&input.work.work_ref))
                .collect();
            let Some((last, rest)) = consumers.split_last() else {
                continue;
            };
            let mut put = |r: &Request, mut value: ResearchInput| {
                value.coverage["asOf"] = r.cutoff.clone().into();
                out.get_mut(&r.key).expect("initialized scope").push(value);
            };
            for request in rest {
                put(request, input.clone());
            }
            put(last, input);
        }
    }
}

/// Group only requests with identical domain and config, in ascending UTC
/// order. The anchor is the earliest requested cutoff, never the current time.
/// Every member must admit that anchor, regardless of intervening members.
fn combine(mut requests: Vec<Request>, limit: usize) -> Vec<Group> {
    requests
        .sort_unstable_by(|a, b| (a.key.0, a.key.1, &a.cutoff).cmp(&(b.key.0, b.key.1, &b.cutoff)));
    let mut groups: Vec<Group> = Vec::new();
    let mut size = 0;
    for r in requests {
        if let Some(Group(members)) = groups.last_mut()
            && members.len() < limit
            && size + r.works.len() <= 64
            && members[0].key.0 == r.key.0
            && members[0].key.1 == r.key.1
            && r.floor.as_ref().is_none_or(|lo| lo <= &members[0].cutoff)
        {
            size += r.works.len();
            members.push(r);
        } else {
            size = r.works.len();
            groups.push(Group(vec![r]));
        }
    }
    groups
}

pub(super) async fn plan(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    scopes: &FrozenScopes,
    limit: usize,
) -> Result<Option<Vec<Group>>, sqlx::Error> {
    if scopes.is_empty() {
        return Ok(None);
    }
    let scopes = scopes.iter().collect::<Vec<_>>();
    let mut ordinals = Vec::new();
    let mut works = Vec::new();
    let mut times = Vec::new();
    let mut domains = BTreeSet::new();
    for (idx, (key, refs)) in scopes.iter().enumerate() {
        domains.insert(key.0);
        for work in refs.iter() {
            ordinals.push(idx as i32);
            works.push(*work);
            times.push(&key.2);
        }
    }
    let rows = sqlx::query_as::<_, (i32, String, Option<String>)>(include_str!("intervals.sql"))
        .bind(ordinals)
        .bind(times)
        .bind(works)
        .bind(domains.into_iter().collect::<Vec<_>>())
        .fetch_all(&mut **tx)
        .await?;
    if rows.len() != scopes.len() {
        return Ok(None);
    }
    let requests = rows
        .into_iter()
        .map(|(n, cutoff, floor)| {
            let (key, works) = scopes[n as usize];
            Request {
                key: key.clone(),
                works: works.clone(),
                cutoff,
                floor,
            }
        })
        .collect();
    Ok(Some(combine(requests, limit)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(config: u128, micros: u32, floor: Option<u32>) -> Request {
        let instant = |n: u32| format!("2026-01-01T00:00:00.{n:06}Z");
        Request {
            key: (Uuid::nil(), Uuid::from_u128(config), instant(micros)),
            works: BTreeSet::from([Uuid::from_u128(u128::from(micros))]),
            cutoff: instant(micros),
            floor: floor.map(instant),
        }
    }

    #[test]
    fn compatible_cutoffs_use_the_earliest_anchor_in_each_config() {
        let groups = combine(
            vec![
                request(1, 3, Some(2)),
                request(1, 2, Some(1)),
                request(1, 1, None),
                request(2, 1, None),
            ],
            32,
        );
        assert_eq!(groups.len(), 3);
        assert_eq!(
            groups[0].works(),
            vec![Uuid::from_u128(1), Uuid::from_u128(2)]
        );
        assert_eq!(groups[1].works(), vec![Uuid::from_u128(3)]);
        assert_eq!(groups[2].scope().1, Uuid::from_u128(2));
    }

    #[test]
    fn batch_limits_bound_both_work_count_and_window_count() {
        let mut full = request(1, 1, None);
        full.works = (1..=64).map(Uuid::from_u128).collect();
        let groups = combine(
            vec![
                full,
                request(1, 2, None),
                request(1, 3, None),
                request(1, 4, None),
            ],
            2,
        );
        assert_eq!(
            groups.iter().map(|g| g.0.len()).collect::<Vec<_>>(),
            vec![1, 2, 1]
        );
    }
}
