WITH existing AS (
 SELECT p.profile_ref,p.evaluation_ref,p.event_at,p.first_qualified_observed_at,
 e.facts AS previous,e.rule_version AS prior_version,e.input_fingerprint
 FROM insights_note_semantic_profile p LEFT JOIN insights_semantic_evaluation e USING(evaluation_ref)
 WHERE p.profile_ref=$1
), changed AS (
 INSERT INTO insights_semantic_evaluation(profile_ref,input_fingerprint,rule_version,facts,
 evaluated_business_date,previous_evaluation_ref,change_reason)
 SELECT profile_ref,$2,$3,$4,($5::timestamptz AT TIME ZONE 'Asia/Shanghai')::date,evaluation_ref,
 CASE WHEN evaluation_ref IS NULL THEN 'initial' WHEN prior_version<>$3 THEN 'rule'
 WHEN previous->'metrics' IS DISTINCT FROM $4::jsonb->'metrics'
 OR previous->'view_ref' IS DISTINCT FROM $4::jsonb->'view_ref'
 OR previous->'ctr_sequence' IS DISTINCT FROM $4::jsonb->'ctr_sequence' THEN 'observation'
 WHEN previous->'comment_version' IS DISTINCT FROM $4::jsonb->'comment_version' THEN 'comments'
 WHEN previous->'maturity_state' IS DISTINCT FROM $4::jsonb->'maturity_state' THEN 'maturity'
 WHEN previous->'nominated' IS DISTINCT FROM $4::jsonb->'nominated' THEN 'nomination' ELSE 'observation' END
 FROM existing WHERE input_fingerprint IS DISTINCT FROM $2
 RETURNING evaluation_ref,change_reason
), event AS (
 SELECT *,coalesce(($4::jsonb->>'featured')::boolean,false) AND
 NOT coalesce((previous->>'featured')::boolean,false) AND change_reason IN ('observation','initial')
 AND ($4::jsonb->>'qualification_at')::timestamptz>event_at AS qualified
 FROM existing CROSS JOIN changed
)
UPDATE insights_note_semantic_profile p SET visible=true,evaluation_ref=c.evaluation_ref,
 event_kind=CASE WHEN ev.qualified THEN CASE WHEN p.first_qualified_observed_at IS NOT NULL
 -- A late, historical high before discovery is not a previously displayed qualification.
 OR (c.change_reason='initial' AND ($4::jsonb->>'first_hit_at')::timestamptz>=p.first_seen_at
 AND ($4::jsonb->>'first_hit_at')::timestamptz<($4::jsonb->>'qualification_at')::timestamptz)
 THEN 'requalified' ELSE 'qualified' END ELSE p.event_kind END,
 event_at=CASE WHEN ev.qualified THEN ($4::jsonb->>'qualification_at')::timestamptz ELSE p.event_at END,
 first_qualified_observed_at=coalesce(p.first_qualified_observed_at,CASE WHEN (ev.qualified OR (c.change_reason='initial' AND ($4::jsonb->>'featured')::boolean)) THEN
 coalesce(($4::jsonb->>'first_hit_at')::timestamptz,($4::jsonb->>'qualification_at')::timestamptz) END),
 last_material_change_at=greatest(p.last_material_change_at,($4::jsonb->>'latest_observed_at')::timestamptz,
 ($4::jsonb->>'sample_as_of')::timestamptz)
 FROM changed c,event ev WHERE p.profile_ref=$1
