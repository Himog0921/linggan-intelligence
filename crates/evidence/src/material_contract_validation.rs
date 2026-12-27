//! Task/package/record qualification before any typed material is projected.

use linggan_contracts::ProducerCapturePackage;
use serde_json::Value;

/// 这个包是不是这张任务单要的东西。
///
/// TaskSpec.target contains only source-object identity. Execution instructions are separate
/// TaskSpec fields, so identity comparison needs no capability-specific exemption list.
pub(crate) fn task_package_binding_valid(
    task_spec: &Value,
    package: &ProducerCapturePackage,
) -> bool {
    let requested = task_spec
        .get("capabilitiesRequested")
        .and_then(Value::as_array);
    let target = task_spec.get("target").and_then(Value::as_object);
    let coverage_target = package.coverage().get("target").and_then(Value::as_object);
    task_spec.get("platform").and_then(Value::as_str) == Some(package.platform())
        && requested.is_some_and(|values| {
            values
                .iter()
                .any(|value| value.as_str() == Some(package.package_kind()))
        })
        && unique_coverage_layer(package.coverage(), package.package_kind()).is_some()
        && target
            .zip(coverage_target)
            .is_some_and(|(expected, actual)| {
                expected
                    .iter()
                    .all(|(key, value)| actual.get(key) == Some(value))
            })
}

pub(crate) fn record_disposition(
    package: &ProducerCapturePackage,
    record_ordinal: usize,
    record: &Value,
) -> Option<(&'static str, &'static str)> {
    let accepted = "accepted_for_library_content";
    let quarantined = "quarantined";
    match package.package_kind() {
        "discovery_search" | "profile_discovery" => {
            let expected_kind = if package.package_kind() == "profile_discovery" {
                "profile_discovery_card"
            } else {
                "discovery_card"
            };
            if record.get("kind").and_then(Value::as_str) != Some(expected_kind) {
                return Some(("retained_uninterpreted", "typed_discovery_kind_unsupported"));
            }
            Some(
                if source_is(package, record, "content")
                    && discovery_payload_identity_matches_source(record)
                {
                    (
                        "accepted_for_library_discovery",
                        "typed_discovery_identity_valid",
                    )
                } else {
                    (quarantined, "typed_discovery_identity_invalid")
                },
            )
        }
        "content_detail" => Some(if content_record_valid(package, record) {
            (accepted, "typed_detail_identity_valid")
        } else {
            (quarantined, "typed_detail_identity_invalid")
        }),
        "comments" | "replies" => {
            let replies = package.package_kind() == "replies";
            let duplicated = duplicate_value(package, record_ordinal, "/payload/commentId", record);
            let valid = !duplicated && discussion_record_valid(package, record, replies);
            Some(if valid {
                (
                    accepted,
                    if replies {
                        "typed_reply_relationship_valid"
                    } else {
                        "typed_comment_identity_valid"
                    },
                )
            } else {
                (
                    quarantined,
                    if duplicated {
                        "typed_comment_identity_duplicate"
                    } else if replies {
                        "typed_reply_relationship_invalid"
                    } else {
                        "typed_comment_identity_invalid"
                    },
                )
            })
        }
        "author_profile" => Some(if author_record_valid(package, record) {
            (accepted, "typed_author_identity_valid")
        } else {
            (quarantined, "typed_author_identity_invalid")
        }),
        "media_slots" => crate::material_media::record_disposition(package, record_ordinal, record),
        _ => None,
    }
}

pub(crate) fn unique_coverage_layer<'a>(
    coverage: &'a Value,
    capability: &str,
) -> Option<&'a Value> {
    let mut matching = coverage
        .get("layers")?
        .as_array()?
        .iter()
        .filter(|layer| layer.get("capability").and_then(Value::as_str) == Some(capability));
    let layer = matching.next()?;
    matching.next().is_none().then_some(layer)
}

fn content_record_valid(package: &ProducerCapturePackage, record: &Value) -> bool {
    record.get("kind").and_then(Value::as_str) == Some("content_detail")
        && source_is(package, record, "content")
        && source_external_id(record) == target_string(package, "contentExternalId")
        && record.get("payload").is_some_and(Value::is_object)
}

fn discussion_record_valid(
    package: &ProducerCapturePackage,
    record: &Value,
    replies: bool,
) -> bool {
    let expected_kind = if replies { "reply" } else { "comment" };
    record.get("kind").and_then(Value::as_str) == Some(expected_kind)
        && source_is(package, record, "content")
        && source_external_id(record) == target_string(package, "contentExternalId")
        && record
            .get("payload")
            .and_then(Value::as_object)
            .is_some_and(|payload| {
                exact_string(payload, "noteId") == target_string(package, "contentExternalId")
                    && exact_string(payload, "commentId").is_some()
                    && if replies {
                        let comment_id = exact_string(payload, "commentId");
                        let root = exact_string(payload, "rootCommentId");
                        let parent = exact_string(payload, "parentCommentId");
                        let reply_to = exact_string(payload, "replyToCommentId");
                        let selected_parent = parent.or(reply_to);
                        let target_valid = match payload.get("replyTargetSource") {
                            None => parent.is_some() ^ reply_to.is_some(),
                            Some(source) if source == "platform_comment_id" => {
                                parent.is_none() && reply_to.is_some()
                            }
                            Some(source) if source == "unconfirmed" => {
                                parent.is_none() && reply_to.is_none()
                            }
                            Some(_) => false,
                        };
                        root.is_some()
                            && target_valid
                            && comment_id != root
                            && selected_parent.is_none_or(|target| Some(target) != comment_id)
                    } else {
                        ["rootCommentId", "parentCommentId", "replyToCommentId"]
                            .iter()
                            .all(|key| exact_string(payload, key).is_none())
                    }
            })
}

fn author_record_valid(package: &ProducerCapturePackage, record: &Value) -> bool {
    let author_id = target_string(package, "authorExternalId");
    record.get("kind").and_then(Value::as_str) == Some("author_profile")
        && source_is(package, record, "author")
        && source_external_id(record) == author_id
        && record
            .get("payload")
            .and_then(Value::as_object)
            .is_some_and(|payload| {
                exact_string(payload, "userId").or_else(|| exact_string(payload, "id")) == author_id
            })
}

pub(crate) fn duplicate_value(
    package: &ProducerCapturePackage,
    record_ordinal: usize,
    pointer: &str,
    record: &Value,
) -> bool {
    record
        .pointer(pointer)
        .and_then(Value::as_str)
        .is_some_and(|identity| {
            package
                .records()
                .iter()
                .enumerate()
                .any(|(other_ordinal, other)| {
                    other_ordinal != record_ordinal
                        && other.pointer(pointer).and_then(Value::as_str) == Some(identity)
                })
        })
}

fn source_is(package: &ProducerCapturePackage, record: &Value, subject_type: &str) -> bool {
    record
        .pointer("/sourceObject/platform")
        .and_then(Value::as_str)
        == Some(package.platform())
        && record.pointer("/sourceObject/type").and_then(Value::as_str) == Some(subject_type)
        && source_external_id(record).is_some()
}

fn source_external_id(record: &Value) -> Option<&str> {
    record
        .pointer("/sourceObject/externalId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// `sourceObject` 是 Producer 合同里的规范对象身份。平台 payload 会重复携带 noteId / id，
/// 它只能用于交叉校验，不能反过来覆盖规范身份；任意一个已出现的副本不一致都隔离整条记录。
fn discovery_payload_identity_matches_source(record: &Value) -> bool {
    let Some(source_external_id) = source_external_id(record) else {
        return false;
    };
    let Some(payload) = record.get("payload").and_then(Value::as_object) else {
        return true;
    };
    ["noteId", "contentId", "id"]
        .iter()
        .all(|key| match payload.get(*key) {
            None | Some(Value::Null) => true,
            Some(value) => value
                .as_str()
                .map(str::trim)
                .is_some_and(|identity| !identity.is_empty() && identity == source_external_id),
        })
}

pub(crate) fn target_string<'a>(
    package: &'a ProducerCapturePackage,
    field: &str,
) -> Option<&'a str> {
    package
        .coverage()
        .pointer(&format!("/target/{field}"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(crate) fn exact_string<'a>(
    payload: &'a serde_json::Map<String, Value>,
    key: &str,
) -> Option<&'a str> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod task_package_binding_tests {
    use super::*;
    use serde_json::json;

    /// 按真实链路构造：包只能由合同解析产生，不能在测试里直接拼结构体。
    fn package(package_kind: &str, coverage_target: Value) -> ProducerCapturePackage {
        let raw = json!({
            "contractVersion": "linggan.producer.capture-package.v1",
            "packageRef": "5a6563c6-b962-4916-a17c-04c660cb7313",
            "packageKind": package_kind,
            "platform": "xhs",
            "observedAt": "2026-09-10T10:57:26.801Z",
            "capturedAt": "2026-09-10T10:57:26.801Z",
            "coverage": {
                "target": coverage_target,
                "layers": [{
                    "capability": package_kind,
                    "observed": 20,
                    "attempted": 20,
                    "acquired": 20,
                    "verified": 0,
                    "failed": 0,
                    "notAttempted": 0,
                    "unknown": 4,
                    "stoppedReason": "surface_read_complete"
                }]
            },
            "records": []
        });
        linggan_contracts::parse_producer_capture_package(&raw.to_string())
            .expect("fixture is a valid capture package")
    }

    fn task_spec(capability: &str, target: Value) -> Value {
        json!({
            "platform": "xhs",
            "capabilitiesRequested": [capability],
            "target": target,
        })
    }

    /// 插件回执里的 `coverage.target`，只回显身份，不回显口径——这是真实形状。
    fn keyword_coverage_target() -> Value {
        json!({
            "basis": "current_visible_surface",
            "surface": "target_driven_surface",
            "query": "考研自习",
        })
    }

    #[test]
    fn material_field_readers_trim_strings_without_coercing_non_strings() {
        let fields = json!({"id":" 前🙂段 ", "blank":"  ", "number":0, "empty":null});
        let capture = package("discovery_search", fields.clone());
        for (key, expected) in [
            ("id", Some("前🙂段")),
            ("blank", None),
            ("number", None),
            ("empty", None),
            ("absent", None),
        ] {
            assert_eq!(target_string(&capture, key), expected);
            assert_eq!(exact_string(fields.as_object().unwrap(), key), expected);
        }
    }

    /// Sampling instructions live alongside the task identity, so the search term binds exactly.
    #[test]
    fn a_keyword_task_with_separate_sampling_instructions_binds() {
        let mut spec = task_spec("discovery_search", json!({ "query": "考研自习" }));
        spec["ranking"] = json!("most_liked");
        spec["topByLikes"] = json!(20);
        spec["scrollRounds"] = json!(3);
        spec["publishedWithinDays"] = json!(7);
        assert!(task_package_binding_valid(
            &spec,
            &package("discovery_search", keyword_coverage_target())
        ));
    }

    /// Search term identity must match the observed package.
    #[test]
    fn a_keyword_task_whose_term_differs_does_not_bind() {
        let spec = task_spec("discovery_search", json!({ "query": "考研自习" }));
        let mut elsewhere = keyword_coverage_target();
        elsewhere["query"] = json!("adhd");
        assert!(!task_package_binding_valid(
            &spec,
            &package("discovery_search", elsewhere)
        ));
    }

    /// 创作者通道原样不变：target 只有身份键，逐键全比对。
    #[test]
    fn a_creator_task_binds_exactly_as_before() {
        let spec = task_spec(
            "profile_discovery",
            json!({ "authorExternalId": "69aad16e000000003201b172" }),
        );
        assert!(task_package_binding_valid(
            &spec,
            &package(
                "profile_discovery",
                json!({
                    "basis": "current_visible_surface",
                    "surface": "target_driven_surface",
                    "authorExternalId": "69aad16e000000003201b172",
                })
            )
        ));
    }

    /// 创作者通道的负例同样不变：身份对不上就是不匹配。
    #[test]
    fn a_creator_task_pointing_at_another_author_does_not_bind() {
        let spec = task_spec(
            "profile_discovery",
            json!({ "authorExternalId": "69aad16e000000003201b172" }),
        );
        assert!(!task_package_binding_valid(
            &spec,
            &package(
                "profile_discovery",
                json!({
                    "basis": "current_visible_surface",
                    "surface": "target_driven_surface",
                    "authorExternalId": "578d8413bd0da503d085793c",
                })
            )
        ));
    }

    /// 口径键的豁免不跨通道生效：创作者任务的 target 里根本不会出现这些键，
    /// 真出现了也不该被当成口径放过——这里锁住「只改了关键词」这件事。
    #[test]
    fn the_exemption_does_not_loosen_identity_keys_of_other_channels() {
        let spec = task_spec(
            "content_detail",
            json!({ "contentExternalId": "6aa1670c0000000029017b8f" }),
        );
        assert!(!task_package_binding_valid(
            &spec,
            &package(
                "content_detail",
                json!({ "basis": "known_set", "contentExternalId": "6a8e86de00000000240043b0" })
            )
        ));
    }

    /// 豁免按通道生效，不只按键名：别的通道将来若出现同名字段（例如给创作者作品
    /// 排序也叫 `ranking`），那是它自己的身份口径，必须照常参与比对。
    /// 少了这一条，这次豁免就成了一条按裸键名全局放宽身份校验的暗门。
    #[test]
    fn a_same_named_key_on_another_channel_is_not_exempt() {
        let spec = task_spec(
            "profile_discovery",
            json!({
                "authorExternalId": "69aad16e000000003201b172",
                "ranking": "most_liked",
            }),
        );
        assert!(!task_package_binding_valid(
            &spec,
            &package(
                "profile_discovery",
                json!({
                    "basis": "current_visible_surface",
                    "surface": "target_driven_surface",
                    "authorExternalId": "69aad16e000000003201b172",
                })
            )
        ));
    }

    /// 平台、能力、层唯一性这三道检查不受本次改动影响。
    #[test]
    fn the_other_three_checks_still_hold() {
        let mismatched_capability = task_spec("profile_discovery", json!({ "query": "考研自习" }));
        assert!(!task_package_binding_valid(
            &mismatched_capability,
            &package("discovery_search", keyword_coverage_target())
        ));

        let mut mismatched_platform = task_spec("discovery_search", json!({ "query": "考研自习" }));
        mismatched_platform["platform"] = json!("douyin");
        assert!(!task_package_binding_valid(
            &mismatched_platform,
            &package("discovery_search", keyword_coverage_target())
        ));
    }
}
