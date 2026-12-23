    FROM linggan_topic_assignment_unit u
    JOIN linggan_topic_assignment_unit_window w USING(unit_ref)
    JOIN linggan_topic_research_result r USING(window_ref)
    JOIN linggan_topic_research_window source ON source.window_ref=w.window_ref
    JOIN linggan_topic_research_dispatch d ON d.invocation_ref=r.invocation_ref AND d.item_ref=u.item_ref
    JOIN linggan_model_invocation i ON i.invocation_ref=r.invocation_ref AND i.dispatch_state='started'
    LEFT JOIN linggan_topic_g4_shadow_result shadow
       ON shadow.window_ref=w.window_ref AND shadow.model_revision=$2 AND shadow.encoding_version=$3
    WHERE u.domain_ref=$1 AND u.source_kind IN ('author','comment')
      AND EXISTS(SELECT 1 FROM insights_research_usage scope
                 WHERE scope.domain_ref=u.domain_ref AND scope.content_public_ref=source.work_ref
                   AND scope.role='primary')
      AND r.created_at>=COALESCE($4::text::timestamptz,'-infinity'::timestamptz)
