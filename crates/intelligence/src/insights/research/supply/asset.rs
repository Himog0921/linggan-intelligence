use super::recipe::Candidate;
use crate::{
    ai_foundation::content_understanding::shared_supply::reusable_expression_text,
    insights::research::source::SourceSpec, research_text::content_hash,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

const EXTRACTOR: &str = "insights-expression.v1";

pub(super) struct Application<'a> {
    original: &'a str,
    pub operation: &'a str,
    steps: Vec<&'a str>,
    when: &'a str,
    replace: &'a str,
    avoid: &'a str,
}

impl<'a> Application<'a> {
    pub fn read(value: &'a Value) -> Option<Self> {
        let application = Self {
            original: expression_field(value, "originalUse")?,
            operation: expression_field(value, "method")?,
            steps: value["steps"]
                .as_array()?
                .iter()
                .map(|step| {
                    step.as_str()
                        .map(str::trim)
                        .filter(|text| reusable_expression_text(text))
                })
                .collect::<Option<_>>()?,
            when: expression_field(value, "whenToUse")?,
            replace: expression_field(value, "adaptation")?,
            avoid: expression_field(value, "avoidWhen")?,
        };
        (!application.steps.is_empty()).then_some(application)
    }
}

fn expression_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value[key]
        .as_str()
        .map(str::trim)
        .filter(|text| reusable_expression_text(text))
}

pub(super) fn method_kind(
    kinds: &BTreeSet<String>,
    method: &Application<'_>,
    statement: &str,
) -> Option<&'static str> {
    let mentions = |words: &[&str]| {
        words.iter().any(|word| {
            method.original.contains(word)
                || method.operation.contains(word)
                || statement.contains(word)
        })
    };
    if mentions(&[
        "图题",
        "图文配合",
        "标题与封面",
        "封面和标题",
        "标题和封面",
        "封面与标题",
    ]) {
        return (kinds.contains("title")
            && kinds.contains("cover")
            && [statement, method.original]
                .into_iter()
                .any(states_cover_title_relation))
        .then_some("cover_title");
    }
    if mentions(&["标题", "题面"]) || kinds.len() == 1 && kinds.contains("title") {
        return kinds.contains("title").then_some("title");
    }
    if mentions(&["封面"]) || kinds.len() == 1 && kinds.contains("cover") {
        return kinds.contains("cover").then_some("cover");
    }
    if !kinds.contains("body") && !kinds.contains("transcript") {
        return None;
    }
    if mentions(&["开头", "起笔", "起句"]) {
        Some("opening")
    } else if mentions(&["结尾", "收尾", "末段"]) {
        Some("ending")
    } else if mentions(&["结构", "分组", "顺序", "先后", "步骤"]) {
        Some("structure")
    } else {
        Some("wording")
    }
}

pub(super) fn states_cover_title_relation(statement: &str) -> bool {
    [
        "互补",
        "分工",
        "重复",
        "矛盾",
        "分别承担",
        "补充了标题",
        "补充了封面",
    ]
    .iter()
    .any(|relation| statement.contains(relation))
}

pub(super) fn from_deep(
    kind: &str,
    observation: &str,
    application: Option<&Application<'_>>,
    producer: Uuid,
    basis: Uuid,
    finding: &str,
    basis_ids: &[String],
) -> Value {
    let mut asset = common(kind, observation, "reuse_deep");
    asset["producer_ref"] = json!(producer);
    asset["basis_ref"] = json!(basis);
    asset["finding_ref"] = json!(finding);
    asset["basis_findings"] = json!(basis_ids);
    if let Some(application) = application {
        let preserve = application.steps.join("，");
        add_application(&mut asset, kind, application, &preserve);
    }
    asset
}

fn common(kind: &str, observation: &str, origin: &str) -> Value {
    let slot = match kind {
        "cover" => "visual",
        "cover_title" => "contrast",
        "structure" | "wording" => "body",
        "opening" | "ending" | "title" => kind,
        _ => "reference",
    };
    json!({
        "asset_kind":kind, "observation":observation,
        "operation":null, "steps":[], "preserve":null, "replace":null, "avoid_when":null,
        "when_to_use":null, "method_ref":null, "origin_kind":origin,
        "producer_ref":null, "basis_ref":null, "finding_ref":null, "basis_findings":[],
        "extractor_version":EXTRACTOR, "slot_candidates":[slot], "use_scope":"expression",
        "limitations":[]
    })
}

fn add_application(asset: &mut Value, kind: &str, application: &Application<'_>, preserve: &str) {
    asset["operation"] = json!(application.operation);
    asset["steps"] = json!(application.steps);
    asset["preserve"] = json!(preserve);
    asset["replace"] = json!(application.replace);
    asset["avoid_when"] = json!(application.avoid);
    asset["when_to_use"] = json!(application.when);
    asset["method_ref"] = json!(method_ref(kind, application, preserve));
}

fn method_ref(kind: &str, application: &Application<'_>, preserve: &str) -> String {
    let normalized = |text: &str| {
        text.trim()
            .trim_end_matches(['。', '，', '；', '.', ';'])
            .trim_end()
            .nfkc()
            .collect::<String>()
    };
    let key = json!([
        EXTRACTOR,
        kind,
        normalized(application.operation),
        application
            .steps
            .iter()
            .map(|step| normalized(step))
            .collect::<Vec<_>>(),
        normalized(preserve),
        normalized(application.when),
        normalized(application.avoid),
    ]);
    format!("expression:{}", content_hash(&key.to_string()))
}

pub(super) fn instance_key(
    namespace: &str,
    action: &str,
    sources: &[SourceSpec],
    asset: Option<&Value>,
) -> String {
    let locations: BTreeSet<_> = sources
        .iter()
        .map(|source| {
            json!([
                source.kind,
                source.stable_key,
                source.raw_digest,
                source.locator
            ])
            .to_string()
        })
        .collect();
    let action = asset
        .and_then(|asset| asset["method_ref"].as_str())
        .unwrap_or(action);
    let identity = json!([action, locations]);
    format!("{namespace}:{}", content_hash(&identity.to_string()))
}

pub(super) struct CountMention<'a> {
    pub count: usize,
    pub start: usize,
    pub excerpt: &'a str,
}

/// Observe quantities in a title when the unit or following delivery noun
/// names possible items. A bare classifier can also refer to a person or age.
pub(super) fn title_quantities(title: &str) -> Vec<CountMention<'_>> {
    title
        .char_indices()
        .enumerate()
        .filter_map(|(start, (byte, _))| {
            let before = title[..byte].trim_end();
            if !before.is_empty()
                && !before.ends_with(['：', ':', '！', '!', '？', '?', '，', ',', '。', '；'])
                && ![
                    "分享", "整理", "提供", "找到", "对应", "给你", "总结", "列出",
                ]
                .iter()
                .any(|prefix| before.ends_with(prefix))
            {
                return None;
            }
            let (count, excerpt) = quantity_phrase(&title[byte..])?;
            Some(CountMention {
                count,
                start,
                excerpt,
            })
        })
        .collect()
}

fn quantity_phrase(text: &str) -> Option<(usize, &str)> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let (count, rest) = if digits > 0 {
        (text[..digits].parse::<usize>().ok()?, &text[digits..])
    } else {
        let number = text.chars().next()?;
        (
            "零一二三四五六七八九"
                .chars()
                .position(|digit| digit == number)?,
            &text[number.len_utf8()..],
        )
    };
    let unit = rest.chars().next()?;
    let delivery = &rest[unit.len_utf8()..];
    if !(1..=9).contains(&count) || delivery.trim().is_empty() {
        return None;
    }
    let noun = match unit {
        '项' | '条' | '种' | '步' => "",
        '个' => [
            "解决办法",
            "解决方法",
            "检查项",
            "注意事项",
            "方法",
            "步骤",
            "建议",
            "做法",
            "办法",
            "要点",
            "示例",
            "技巧",
            "策略",
            "规则",
            "模板",
            "材料",
            "原因",
            "误区",
            "工具",
            "练习",
            "问题",
            "清单",
        ]
        .into_iter()
        .find(|noun| delivery.starts_with(noun))?,
        _ => return None,
    };
    Some((count, &text[..text.len() - delivery.len() + noun.len()]))
}

/// Use explicit numbered headings only. Exact ordinals from the original body
/// show parallel sections, even when the body also has an unnumbered preface.
pub(super) fn numbered_groups(body: &str, count: usize) -> Vec<(usize, usize, &str)> {
    let mut groups = Vec::new();
    let mut offset = 0;
    for line in body.split_inclusive('\n') {
        let heading = line.trim();
        if let Some(mark) = heading.find(['.', '、', '．'])
            && let (number, punctuation_and_label) = heading.split_at(mark)
            && let Some(punctuation) = punctuation_and_label.chars().next()
            && let Some(label) = punctuation_and_label.get(punctuation.len_utf8()..)
            && (punctuation == '、' || label.starts_with(char::is_whitespace))
            && !number.is_empty()
            && number.bytes().all(|digit| digit.is_ascii_digit())
            && let Ok(number) = number.parse::<usize>()
            && !label.trim().is_empty()
        {
            if number != groups.len() + 1 {
                return Vec::new();
            }
            let leading = line
                .chars()
                .take_while(|character| character.is_whitespace())
                .count();
            let start = offset + leading;
            groups.push((start, start + heading.chars().count(), heading));
        }
        offset += line.chars().count();
    }
    if groups.len() == count && count >= 2 {
        groups
    } else {
        Vec::new()
    }
}

pub(super) fn quantity(
    title_source: SourceSpec,
    promise: &str,
    count: usize,
    groups: Vec<SourceSpec>,
) -> Candidate {
    let observed = format!("标题写明「{promise}」。");
    let mut asset = common("title", &observed, "local_projection");
    let mut sources = vec![title_source];
    let (claim_kind, text) = if groups.is_empty() {
        asset["limitations"] = json!(["只核对到标题中的数量"]);
        ("observed_fact", observed)
    } else {
        let observed = format!("{observed}正文按顺序列出 {count} 组。");
        asset["observation"] = json!(observed);
        sources.extend(groups);
        let application = Application {
            original: "标题写出数量，正文逐项展开",
            operation: "在标题写出交付数量，在正文逐项列出",
            steps: vec!["在标题写明交付项数", "在正文按相同数量分组"],
            when: "正文有可逐项核对的分组",
            replace: "所交付的对象、组名和数量",
            avoid: "正文没有清楚分组或组数可能变化",
        };
        add_application(&mut asset, "title", &application, "标题数量与正文组数一致");
        asset["limitations"] = json!(["对应的是标题数量与正文组数"]);
        ("editorial_suggestion", application.operation.to_owned())
    };
    let key = instance_key("local:title_quantity", &text, &sources, Some(&asset));
    Candidate {
        key,
        text,
        claim_kind,
        sources,
        link: None,
        asset: Some(asset),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_follow_complete_numbering_and_unicode_offsets() {
        let body = "🌱说明\n  1、 核对\n2. 复盘\n3． 提交\n";
        assert_eq!(
            numbered_groups(body, 3),
            [
                (6, 11, "1、 核对"),
                (12, 17, "2. 复盘"),
                (18, 23, "3． 提交")
            ]
        );
        assert!(numbered_groups(body, 2).is_empty());
        assert!(numbered_groups("1、核对\n3、提交", 2).is_empty());
        assert_eq!(title_quantities(" 三项材料")[0].excerpt, "三项");
        assert_eq!(title_quantities("3项材料")[0].excerpt, "3项");
        for title in [
            "3个月孩子不写作业",
            "1个孩子一周怎么过",
            "3月核对材料",
            "3分钟收拾桌面",
        ] {
            assert!(title_quantities(title).is_empty());
        }
        let title = "🙂孩子写作业拖延！三个原因！对应3个解决办法";
        let quantities = title_quantities(title);
        assert_eq!(quantities.len(), 2);
        assert_eq!(
            (quantities[0].count, quantities[0].excerpt),
            (3, "三个原因")
        );
        assert_eq!(
            (quantities[1].count, quantities[1].excerpt),
            (3, "3个解决办法")
        );
        assert!(numbered_groups("1.5 公斤\n2.0 公斤", 2).is_empty());
    }

    #[test]
    fn method_identity_requires_the_operation_steps_and_conditions_to_match() {
        let application = json!({
            "originalUse":"正文开头先列待办再写对应条件", "method":"给每项待办附条件",
            "steps":["列出待办","注明条件"], "whenToUse":"条件会影响执行",
            "adaptation":"换待办对象", "avoidWhen":"条件尚未明确"
        });
        let first = Application::read(&application).unwrap();
        let mut equivalent = application.clone();
        equivalent["originalUse"] = json!("另一篇开头的待办表");
        equivalent["adaptation"] = json!("换一组待办");
        assert_eq!(
            method_ref("opening", &first, "待办与条件对应"),
            method_ref(
                "opening",
                &Application::read(&equivalent).unwrap(),
                "待办与条件对应"
            )
        );
        equivalent["avoidWhen"] = json!("没有待办");
        assert_ne!(
            method_ref("opening", &first, "待办与条件对应"),
            method_ref(
                "opening",
                &Application::read(&equivalent).unwrap(),
                "待办与条件对应"
            )
        );
        equivalent["method"] = json!("结构要清晰");
        assert!(Application::read(&equivalent).is_none());
    }

    #[test]
    fn title_cover_method_requires_both_materials() {
        let method = json!({
            "originalUse":"标题和封面互补", "method":"从封面取一项示例配合标题",
            "steps":["标题写主题","封面展示示例"], "whenToUse":"有示例图",
            "adaptation":"根据题目替换示例", "avoidWhen":"无图"
        });
        let method = Application::read(&method).unwrap();
        assert_eq!(
            method_kind(&BTreeSet::from(["title".into()]), &method, method.operation),
            None
        );
        assert_eq!(
            method_kind(
                &BTreeSet::from(["title".into(), "cover".into()]),
                &method,
                method.operation
            ),
            Some("cover_title")
        );
        assert!(!states_cover_title_relation(
            "封面呈现单像素合成图，标题写明底稿验收。"
        ));
        for statement in ["封面与标题分工", "封面与标题重复陈述数量", "封面与标题矛盾"]
        {
            assert!(states_cover_title_relation(statement));
        }
    }
}
