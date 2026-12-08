-- Preserve the first selection and permit one later automatic selection per stable comment.
ALTER TABLE linggan_comment_research_selection_target
 ADD COLUMN is_retry boolean NOT NULL DEFAULT false,
 DROP CONSTRAINT linggan_comment_research_sele_domain_ref_work_ref_comment_e_key,
 ADD CONSTRAINT comment_research_selection_target_attempt_key
 UNIQUE (domain_ref, work_ref, comment_external_id, is_retry);

-- The original selection must match the target's own settled request and invocation.
-- An accepted sibling, an unclassified send, or an error before dispatch cannot qualify.
CREATE VIEW linggan_comment_research_automatic_retry_source AS
SELECT target.domain_ref,target.work_ref,target.comment_external_id,call.invocation_ref
FROM linggan_comment_research_selection_target target
JOIN linggan_comment_research_request request ON request.batch_ref=target.submitted_batch_ref
 AND request.domain_ref=target.domain_ref AND request.work_ref=target.work_ref
JOIN linggan_material_comment material ON material.material_ref=request.source_ref
 AND material.comment_external_id=target.comment_external_id
JOIN linggan_comment_research_unit_target member USING (request_ref)
JOIN linggan_comment_research_unit unit USING (unit_ref)
JOIN linggan_ai_batch_item_control control ON control.item_ref=unit.item_ref
JOIN linggan_model_invocation call ON call.invocation_ref=control.invocation_ref
JOIN linggan_comment_research_result receipt ON receipt.request_ref=request.request_ref
 AND receipt.invocation_ref=call.invocation_ref
WHERE NOT target.is_retry AND request.method_version='comment-understanding.v1'
  AND control.state='failed' AND control.attempt_count=1 AND control.failure_code='ai_provider_failed'
  AND call.state='failed' AND call.dispatch_state='started' AND call.failure_code='ai_provider_failed'
  AND call.result->>'failureCode' IN ('provider_network_error','provider_stream_interrupted')
  AND receipt.result IS NULL AND receipt.failure_code='ai_provider_failed'
  AND NOT EXISTS (
    SELECT 1
    FROM linggan_comment_research_request other
    JOIN linggan_material_comment other_material ON other_material.material_ref=other.source_ref
    JOIN linggan_comment_research_unit_target other_member USING (request_ref)
    JOIN linggan_comment_research_unit other_unit ON other_unit.unit_ref=other_member.unit_ref
    JOIN linggan_ai_batch_item_control other_control ON other_control.item_ref=other_unit.item_ref
    LEFT JOIN linggan_model_invocation other_call ON other_call.invocation_ref=other_control.invocation_ref
    LEFT JOIN linggan_comment_research_result other_receipt ON other_receipt.request_ref=other.request_ref
    WHERE other.domain_ref=target.domain_ref AND other.work_ref=target.work_ref
      AND other_material.comment_external_id=target.comment_external_id
      AND other.method_version='comment-understanding.v1' AND other.request_ref<>request.request_ref
      AND (other_control.state IN ('pending','running') OR other_control.failure_code='ai_dispatch_unknown'
           OR other_call.dispatch_state IN ('started','unknown') OR other_receipt.result IS NOT NULL)
  );
