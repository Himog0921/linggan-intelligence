use super::*;

#[test]
fn comment_dependency_scope_is_actual_matches_or_catalog_for_unmatched() {
    let a = Uuid::new_v4();
    let ad = Uuid::new_v4();
    let b = Uuid::new_v4();
    let bd = Uuid::new_v4();
    let original = json!([{"topicRef":a,"definitionRef":ad}]);
    let expanded = json!([{"topicRef":a,"definitionRef":ad},{"topicRef":b,"definitionRef":bd}]);
    let matched = json!({"status":"matched","assignments":[{"topicRef":a,"definitionRef":ad}]});
    let unmatched = json!({"status":"uncertain","assignments":[]});
    assert!(assignment_current(
        &matched,
        &catalog_versions(&original),
        &expanded
    ));
    assert!(!assignment_current(
        &unmatched,
        &catalog_versions(&original),
        &expanded
    ));
    assert!(assignment_current(
        &unmatched,
        &catalog_versions(&expanded),
        &expanded
    ));
    assert!(!assignment_current(
        &matched,
        &catalog_versions(&original),
        &json!([])
    ));
}
