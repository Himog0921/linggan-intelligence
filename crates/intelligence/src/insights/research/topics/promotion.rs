use super::super::source::context_version;
use crate::{
    ai_foundation::comment_understanding::RESULT_CONTRACT,
    comment_cleaning::{CLEANER_VERSION, clean},
    insights::rules::Rules,
    research_text::content_hash,
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Debug)]
pub(super) struct Work {
    pub profile: Uuid,
    pub platform: String,
    pub author: Option<String>,
    pub tier: Option<String>,
    checked: Option<String>,
    pub verified: Option<usize>,
    rules: Option<Rules>,
}

impl Work {
    fn high_discussion(&self) -> bool {
        self.tier.as_deref() == Some("high_discussion")
    }

    fn sampled(&self) -> bool {
        self.checked.as_deref() == Some("CHECKED_CLEAN")
    }

    fn eligible(&self) -> bool {
        self.author.is_some()
            && matches!(
                self.tier.as_deref(),
                Some("high_discussion" | "high_save_utility" | "viral_allround" | "like_breakout")
            )
            && (self.sampled() || self.checked.as_deref() == Some("NOT_APPLICABLE"))
    }

    fn hook(&self, text: &str) -> bool {
        self.rules
            .as_ref()
            .is_some_and(|rules| rules.is_hook(text, false))
    }

    fn identified_author(&self) -> Option<(&str, &str)> {
        Some((&self.platform, self.author.as_deref()?))
    }
}

pub(super) async fn works(
    conn: &mut PgConnection,
    profiles: &[Uuid],
) -> sqlx::Result<BTreeMap<Uuid, Work>> {
    let mut works = BTreeMap::new();
    let mut discussion = Vec::new();
    for row in sqlx::query(include_str!("works.sql"))
        .bind(profiles)
        .fetch_all(&mut *conn)
        .await?
    {
        let profile = row.try_get("profile_ref")?;
        let facts: Value = row.try_get("facts")?;
        let config: Option<Value> = row.try_get("config")?;
        let rules = config.and_then(|config| serde_json::from_value(config).ok());
        let work = Work {
            profile,
            platform: row.try_get("platform")?,
            author: row.try_get("author_id")?,
            tier: facts["external_tier"].as_str().map(str::to_owned),
            checked: facts["hook_check_state"].as_str().map(str::to_owned),
            verified: None,
            rules,
        };
        if work.high_discussion() {
            discussion.push(profile);
        }
        works.insert(profile, work);
    }
    if discussion.is_empty() {
        return Ok(works);
    }
    for row in sqlx::query(include_str!("verified.sql"))
        .bind(&discussion)
        .fetch_all(conn)
        .await?
    {
        let profile: Uuid = row.try_get("profile_ref")?;
        let raw: String = row.try_get("body_text")?;
        let detail: Value = row.try_get("detail")?;
        let result: Value = row.try_get("result")?;
        let parent_key: Option<String> = row.try_get("parent_key")?;
        let parent: Option<String> = row.try_get("parent_text")?;
        let parent_speaker: Option<String> = row.try_get("parent_speaker")?;
        let context = parent.zip(parent_key).map(|(raw, key)| {
            context_version(&key, &raw, parent_speaker.as_deref().unwrap_or_default())
        });
        if let Some(work) = works.get_mut(&profile) {
            let usable = !work.hook(&raw) && effective(&raw, &detail, &result, context.as_deref());
            *work.verified.get_or_insert(0) += usize::from(usable);
        }
    }
    Ok(works)
}

fn effective(raw: &str, detail: &Value, result: &Value, context: Option<&str>) -> bool {
    if result["contract"] != RESULT_CONTRACT
        || result["outcome"] != "signals"
        || result["reasonCode"] == "promotion"
        || raw.contains(['█', '�'])
        || detail["cleaner_version"] != CLEANER_VERSION
        || detail["raw_digest"] != content_hash(raw)
    {
        return false;
    }
    let cleaned = clean(raw);
    matches!(cleaned.state.as_str(), "direct" | "context")
        && detail["research_text_digest"] == content_hash(&cleaned.text)
        && detail["context"]["version"]
            .as_str()
            .is_none_or(|version| Some(version) == context)
        && (cleaned.state != "context" || detail["context"]["version"].is_string())
        && result["signals"]
            .as_array()
            .is_some_and(|signals| !signals.is_empty())
}

#[derive(Clone, Debug)]
pub(super) struct Utterance {
    pub id: Uuid,
    pub key: String,
    pub reader: Option<String>,
    pub digest: String,
    pub text: String,
}

pub(super) async fn utterances(
    conn: &mut PgConnection,
    evidence: &[Uuid],
) -> sqlx::Result<BTreeMap<Uuid, Utterance>> {
    sqlx::query(include_str!("votes.sql"))
        .bind(evidence)
        .fetch_all(conn)
        .await?
        .iter()
        .map(|row| {
            let id = row.try_get("evidence_ref")?;
            Ok((
                id,
                Utterance {
                    id,
                    key: row.try_get("stable_key")?,
                    reader: row.try_get("reader_id")?,
                    digest: row.try_get("raw_digest")?,
                    text: row.try_get("body_text")?,
                },
            ))
        })
        .collect()
}

#[derive(Clone, Copy)]
pub(super) struct Vote<'a> {
    pub work: &'a Work,
    pub utterance: &'a Utterance,
}

impl<'a> Vote<'a> {
    fn reader(&self) -> Option<&'a str> {
        self.utterance
            .reader
            .as_deref()
            .filter(|_| !self.work.hook(&self.utterance.text))
    }
}

#[derive(Default)]
struct Count<'a> {
    speakers: BTreeSet<(&'a str, &'a str)>,
    evidence: Vec<Uuid>,
    repeated: bool,
}

/// First collapse multiple extracts of a platform utterance. Exact repeats
/// from one reader across works count once. Exact wording shared by different
/// people stays available as evidence, but does not establish distinct votes.
fn counts<'a>(votes: impl Iterator<Item = &'a Vote<'a>>, disputed: &BTreeSet<&str>) -> Count<'a> {
    let mut count = Count::default();
    let mut stable = BTreeSet::new();
    let mut repeated = BTreeSet::new();
    for vote in votes {
        let Some(reader) = vote.reader() else {
            continue;
        };
        if disputed.contains(vote.utterance.digest.as_str()) {
            count.repeated = true;
            continue;
        }
        if stable.insert((vote.work.profile, vote.utterance.key.as_str()))
            && repeated.insert((
                vote.work.platform.as_str(),
                reader,
                vote.utterance.digest.as_str(),
            ))
        {
            count.speakers.insert((vote.work.platform.as_str(), reader));
            count.evidence.push(vote.utterance.id);
        }
    }
    count.evidence.sort_unstable();
    count
}

pub(super) fn paths(works: &[&Work], votes: &[Vote<'_>]) -> [Value; 2] {
    let eligible: BTreeSet<_> = works
        .iter()
        .filter(|work| work.eligible())
        .map(|work| work.profile)
        .collect();
    let authors = works
        .iter()
        .filter(|work| eligible.contains(&work.profile))
        .filter_map(|work| work.identified_author())
        .collect::<BTreeSet<_>>();
    let mut seen = BTreeMap::new();
    let mut disputed = BTreeSet::new();
    for vote in votes {
        if let Some(reader) = vote.reader() {
            let author = (vote.work.platform.as_str(), reader);
            let text = vote.utterance.digest.as_str();
            if *seen.entry(text).or_insert(author) != author {
                disputed.insert(text);
            }
        }
    }
    let multi = counts(
        votes
            .iter()
            .filter(|vote| eligible.contains(&vote.work.profile)),
        &disputed,
    );
    let mut gaps = Vec::new();
    if eligible.len() < 2 {
        gaps.push("two_eligible_works");
    }
    if authors.len() < 2 {
        gaps.push("two_distinct_authors");
    }
    if multi.evidence.len() < 3 {
        gaps.push("three_direct_statements");
    }
    if works
        .iter()
        .any(|w| w.checked.as_deref() == Some("UNCHECKED_LOW_SAMPLE"))
    {
        gaps.push("review_required");
    }
    if multi.repeated {
        gaps.push("duplicate_text_needs_review");
    }
    let multi_path = json!({
        "kind":"multi","qualified":eligible.len()>=2 && authors.len()>=2 && multi.evidence.len()>=3,
        "gaps":gaps,"works":eligible.len(),"authors":authors.len(),"statements":multi.evidence.len(),
        "people":multi.speakers.len(),"verified_comments":null,"evidence_refs":multi.evidence,
        "profile_refs":eligible
    });

    let mut per_work: Vec<_> = works.iter().filter(|work| work.high_discussion()).map(|work| {
        let support = counts(votes.iter().filter(|vote| vote.work.profile==work.profile), &disputed);
        let mut gaps = Vec::new();
        if !work.sampled() {
            gaps.push("review_required");
        }
        if work.verified.unwrap_or(0)<100 {
            gaps.push("hundred_verified_comments");
        }
        if support.evidence.len()<5 {
            gaps.push("five_same_pain_statements");
        }
        if support.repeated {
            gaps.push("duplicate_text_needs_review");
        }
        let qualified = work.author.is_some() && work.sampled()
            && work.verified.is_some_and(|n| n>=100) && support.evidence.len()>=5;
        ((qualified,work.sampled(),support.evidence.len().min(5),work.verified,work.profile), json!({
            "kind":"discussion","qualified":qualified,"gaps":gaps,"works":1,"authors":usize::from(work.author.is_some()),
            "statements":support.evidence.len(),"people":support.speakers.len(),"verified_comments":work.verified,
            "evidence_refs":support.evidence,"profile_refs":[work.profile]
        }))
    }).collect();
    per_work.sort_unstable_by_key(|(key, _)| std::cmp::Reverse(*key));
    let mut discussion = per_work.first().map(|(_, value)| value.clone()).unwrap_or_else(|| json!({
        "kind":"discussion","qualified":false,"gaps":["high_discussion_required"],
        "works":0,"authors":0,"statements":0,"people":0,"verified_comments":null,"evidence_refs":[],"profile_refs":[]
    }));
    discussion["works_detail"] = json!(per_work.into_iter().map(|(_, v)| v).collect::<Vec<_>>());
    [multi_path, discussion]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_promotion_path_has_its_own_thresholds() {
        let mut discussion = Work {
            profile: Uuid::from_u128(1),
            platform: "xhs".into(),
            author: Some("work-author".into()),
            tier: Some("high_discussion".into()),
            checked: Some("CHECKED_CLEAN".into()),
            verified: Some(100),
            rules: None,
        };
        let mut second = Work {
            profile: Uuid::from_u128(2),
            platform: "xhs".into(),
            author: Some("second-author".into()),
            tier: Some("high_save_utility".into()),
            checked: Some("NOT_APPLICABLE".into()),
            verified: None,
            rules: None,
        };
        let statements: Vec<_> = (1..=5)
            .map(|n| Utterance {
                id: Uuid::from_u128(n),
                key: format!("comment-{n}"),
                reader: Some("same-reader".into()),
                digest: format!("statement-{n}"),
                text: format!("第{n}次在读书时尝试了另一种方法"),
            })
            .collect();
        let check = |discussion: &Work, second: &Work| {
            let votes = statements
                .iter()
                .map(|utterance| Vote {
                    work: discussion,
                    utterance,
                })
                .collect::<Vec<_>>();
            paths(&[discussion, second], &votes)
        };
        let both = check(&discussion, &second);
        assert_eq!(both[0]["qualified"], true);
        assert_eq!(both[1]["qualified"], true);
        assert_eq!(both[1]["people"], 1);
        discussion.verified = Some(99);
        let multi_only = check(&discussion, &second);
        assert_eq!(multi_only[0]["qualified"], true);
        assert_eq!(multi_only[1]["qualified"], false);
        second.author = discussion.author.clone();
        discussion.verified = Some(100);
        let discussion_only = check(&discussion, &second);
        assert_eq!(discussion_only[0]["qualified"], false);
        assert_eq!(discussion_only[1]["qualified"], true);
    }
}
