use std::collections::HashSet;

use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::{ADHD, Result, TAG};

pub(super) struct Candidate {
    pub profile_ref: Uuid,
    pub work_ref: Uuid,
    pub has_old_card: bool,
    pub comment_refs: Vec<Uuid>,
    pub already_selected: bool,
}

pub(super) async fn inventory(db: &Database, selected: Option<&[Uuid]>) -> Result<Vec<Candidate>> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let rows = sqlx::query(include_str!("inventory.sql"))
        .bind(ADHD)
        .bind(selected)
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    rows.into_iter()
        .map(|row| {
            Ok(Candidate {
                profile_ref: row.try_get("profile_ref")?,
                work_ref: row.try_get("work_ref")?,
                has_old_card: row.try_get("has_old_card")?,
                comment_refs: row.try_get("comment_refs")?,
                already_selected: row.try_get("already_selected")?,
            })
        })
        .collect()
}

pub(super) fn summary(rows: &[Candidate]) -> Value {
    json!({
        "domain_ref":ADHD,"eligible":rows.len(),
        "with_same_domain_old_card":rows.iter().filter(|row| row.has_old_card).count(),
        "with_confirmed_reply_to_reply":rows.iter().filter(|row| !row.comment_refs.is_empty()).count(),
        "already_selected":rows.iter().filter(|row| row.already_selected).count(),
    })
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Group {
    OldCard,
    NoOldCard,
    MultiRound,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub profile_ref: Uuid,
    pub work_ref: Uuid,
    pub group: Group,
    pub comment_refs: Vec<Uuid>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    pub schema: String,
    pub batch_ref: Uuid,
    pub domain_ref: Uuid,
    pub first: bool,
    pub works: Vec<Entry>,
}

impl Manifest {
    pub fn read(path: &str) -> Result<Self> {
        let manifest: Self = serde_json::from_slice(&std::fs::read(path)?)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn version(&self) -> String {
        format!("{TAG}:{}", self.batch_ref)
    }

    pub fn plan(rows: &[Candidate], first: bool) -> Result<Self> {
        let mut works = Vec::new();
        let available = || rows.iter().filter(|row| !row.already_selected);
        if first {
            works.extend(
                available()
                    .filter(|row| !row.comment_refs.is_empty())
                    .take(5)
                    .map(|row| entry(row, Group::MultiRound)),
            );
            let threads: HashSet<_> = works.iter().map(|work| work.work_ref).collect();
            for (old, limit) in [(true, 20), (false, 5)] {
                works.extend(
                    available()
                        .filter(|row| row.has_old_card == old && !threads.contains(&row.work_ref))
                        .take(limit)
                        .map(|row| entry(row, group(row.has_old_card))),
                );
            }
        } else {
            works.extend(available().take(30).map(|row| {
                if row.comment_refs.is_empty() {
                    entry(row, group(row.has_old_card))
                } else {
                    entry(row, Group::MultiRound)
                }
            }));
        }
        let manifest = Self {
            schema: TAG.into(),
            batch_ref: Uuid::new_v4(),
            domain_ref: ADHD,
            first,
            works,
        };
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> Result<()> {
        if self.schema != TAG
            || self.domain_ref != ADHD
            || self.batch_ref.is_nil()
            || !(1..=30).contains(&self.works.len())
        {
            return Err("批次版本、领域或作品数无效".into());
        }
        let mut profiles = HashSet::new();
        let mut works = HashSet::new();
        let mut groups = [0; 3];
        for work in &self.works {
            if !profiles.insert(work.profile_ref) || !works.insert(work.work_ref) {
                return Err("同批次包含重复档案或作品".into());
            }
            match work.group {
                Group::OldCard if work.comment_refs.is_empty() => groups[0] += 1,
                Group::NoOldCard if work.comment_refs.is_empty() => groups[1] += 1,
                Group::MultiRound
                    if work.comment_refs.len() == 3
                        && work.comment_refs.iter().collect::<HashSet<_>>().len() == 3 =>
                {
                    groups[2] += 1
                }
                _ => return Err("分组或评论证据范围无效".into()),
            }
        }
        if self.first && groups != [20, 5, 5] {
            return Err("首批须含 20 篇有旧卡、5 篇无旧卡、5 篇有多轮评论的不同作品".into());
        }
        Ok(())
    }
}

fn group(has_old_card: bool) -> Group {
    if has_old_card {
        Group::OldCard
    } else {
        Group::NoOldCard
    }
}

fn entry(row: &Candidate, group: Group) -> Entry {
    Entry {
        profile_ref: row.profile_ref,
        work_ref: row.work_ref,
        comment_refs: if group == Group::MultiRound {
            row.comment_refs.clone()
        } else {
            Vec::new()
        },
        group,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(index: u128, old: bool, thread: bool) -> Candidate {
        Candidate {
            profile_ref: Uuid::from_u128(index),
            work_ref: Uuid::from_u128(index + 100),
            has_old_card: old,
            comment_refs: if thread {
                (0..3)
                    .map(|offset| Uuid::from_u128(1_000 + 3 * index + offset))
                    .collect()
            } else {
                Vec::new()
            },
            already_selected: false,
        }
    }

    #[test]
    fn first_batch_reserves_multiround_works_before_filling_card_strata() {
        let rows: Vec<_> = (1..=34)
            .map(|id| candidate(id, id <= 27, id <= 7))
            .collect();
        let mut manifest = Manifest::plan(&rows, true).unwrap();
        assert_eq!(manifest.works.len(), 30);
        assert_eq!(
            manifest
                .works
                .iter()
                .filter(|entry| entry.group == Group::OldCard)
                .count(),
            20
        );
        assert_eq!(
            manifest
                .works
                .iter()
                .filter(|entry| entry.group == Group::NoOldCard)
                .count(),
            5
        );
        assert_eq!(
            manifest
                .works
                .iter()
                .filter(|entry| entry.group == Group::MultiRound)
                .count(),
            5
        );
        manifest.works[0].work_ref = manifest.works[1].work_ref;
        assert!(manifest.validate().is_err());
    }

    #[test]
    fn continuation_skips_already_selected_and_never_pads_a_short_batch() {
        let mut rows: Vec<_> = (1..=32).map(|id| candidate(id, true, false)).collect();
        rows[0].already_selected = true;
        assert_eq!(Manifest::plan(&rows, false).unwrap().works.len(), 30);
        rows[2..]
            .iter_mut()
            .for_each(|row| row.already_selected = true);
        let manifest = Manifest::plan(&rows, false).unwrap();
        assert_eq!(manifest.works.len(), 1);
        assert_eq!(manifest.works[0].work_ref, rows[1].work_ref);
        assert!(Manifest::plan(&rows, true).is_err());
    }
}
