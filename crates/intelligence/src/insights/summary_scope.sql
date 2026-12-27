, scoped AS (
 SELECT v.*, $5::timestamptz AS as_of, $7::uuid[] AS verified_sources,
 CASE WHEN v.source_kind='own_publication' THEN 'review_only'
      WHEN (v.q->>'domain_ref')::uuid<>v.domain_ref OR v.role='reference' OR policy.purpose='expression'
      THEN 'expression_only' ELSE 'content' END AS allowed_use
 FROM visible_evaluations v
 LEFT JOIN LATERAL (SELECT purpose FROM insights_research_policy_revision pr WHERE pr.domain_ref=v.domain_ref
                    ORDER BY revision DESC LIMIT 1) policy ON v.source_kind='external_material'
)
