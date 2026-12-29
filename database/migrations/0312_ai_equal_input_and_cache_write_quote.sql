-- Frozen token rates are in micro-USD per million tokens. A computed
-- quote in pico-USD is independent of cache-write volume only when the
-- cache-write and ordinary input rates are both known and equal.
CREATE FUNCTION linggan_ai_usage_quote_pico_usd(
 input_tokens bigint, output_tokens bigint, cache_read_tokens bigint, cache_write_tokens bigint,
 price linggan_model_price
) RETURNS numeric LANGUAGE sql IMMUTABLE AS $$
 SELECT CASE
   WHEN input_tokens IS NULL OR output_tokens IS NULL OR cache_read_tokens IS NULL THEN NULL
   WHEN cache_write_tokens IS NULL THEN CASE
     WHEN price.input_micro_usd_per_million=price.cached_write_micro_usd_per_million
      AND price.output_micro_usd_per_million IS NOT NULL
      AND price.cached_read_micro_usd_per_million IS NOT NULL
     THEN (input_tokens::numeric-cache_read_tokens)*price.input_micro_usd_per_million
       +output_tokens::numeric*price.output_micro_usd_per_million
       +cache_read_tokens::numeric*price.cached_read_micro_usd_per_million END
   ELSE CASE WHEN input_tokens-cache_read_tokens-cache_write_tokens=0 THEN 0
         ELSE (input_tokens::numeric-cache_read_tokens-cache_write_tokens)*price.input_micro_usd_per_million END
       +CASE WHEN output_tokens=0 THEN 0 ELSE output_tokens::numeric*price.output_micro_usd_per_million END
       +CASE WHEN cache_read_tokens=0 THEN 0 ELSE cache_read_tokens::numeric*price.cached_read_micro_usd_per_million END
       +CASE WHEN cache_write_tokens=0 THEN 0 ELSE cache_write_tokens::numeric*price.cached_write_micro_usd_per_million END
 END;
$$;

CREATE OR REPLACE FUNCTION linggan_ai_invocation_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE known_input bigint; known_output bigint; price linggan_model_price%ROWTYPE;
BEGIN
 IF TG_OP='DELETE' THEN RAISE EXCEPTION 'ai_invocation_delete_forbidden'; END IF;
 IF TG_OP='UPDATE' THEN
   IF OLD.state<>'running' THEN RAISE EXCEPTION 'ai_invocation_terminal_immutable'; END IF;
   IF ROW(NEW.invocation_ref,NEW.connection_version_ref,NEW.model_ref,NEW.config_ref,
      NEW.operation,NEW.request_hash,NEW.reserved_tokens,NEW.created_at,NEW.task_key,NEW.task_config_ref,
      NEW.batch_ref,NEW.round_no,NEW.quota_bucket,NEW.budget_domain_ref,NEW.budget_run_ref,NEW.budget_day,NEW.classification_source,NEW.legacy_charged_tokens)
     IS DISTINCT FROM
      ROW(OLD.invocation_ref,OLD.connection_version_ref,OLD.model_ref,OLD.config_ref,
      OLD.operation,OLD.request_hash,OLD.reserved_tokens,OLD.created_at,OLD.task_key,OLD.task_config_ref,
      OLD.batch_ref,OLD.round_no,OLD.quota_bucket,OLD.budget_domain_ref,OLD.budget_run_ref,OLD.budget_day,OLD.classification_source,OLD.legacy_charged_tokens)
   THEN RAISE EXCEPTION 'ai_invocation_identity_immutable'; END IF;
   IF (OLD.dispatch_state='started' AND NEW.dispatch_state<>'started')
     OR (OLD.price_ref IS NOT NULL AND NEW.price_ref IS DISTINCT FROM OLD.price_ref)
     OR (OLD.egress_event_ref IS NOT NULL AND NEW.egress_event_ref IS DISTINCT FROM OLD.egress_event_ref)
     OR (OLD.dispatch_admitted_at IS NOT NULL AND NEW.dispatch_admitted_at IS DISTINCT FROM OLD.dispatch_admitted_at)
     OR (OLD.deadline_at IS NOT NULL AND NEW.deadline_at IS DISTINCT FROM OLD.deadline_at)
     OR (OLD.input_tokens IS NOT NULL AND NEW.input_tokens IS DISTINCT FROM OLD.input_tokens)
     OR (OLD.output_tokens IS NOT NULL AND NEW.output_tokens IS DISTINCT FROM OLD.output_tokens)
     OR (OLD.cached_input_tokens IS NOT NULL AND NEW.cached_input_tokens IS DISTINCT FROM OLD.cached_input_tokens)
     OR (OLD.cached_write_tokens IS NOT NULL AND NEW.cached_write_tokens IS DISTINCT FROM OLD.cached_write_tokens)
     OR (OLD.reasoning_tokens IS NOT NULL AND NEW.reasoning_tokens IS DISTINCT FROM OLD.reasoning_tokens)
   THEN RAISE EXCEPTION 'ai_invocation_evidence_conflict'; END IF;
 ELSE
   NEW.budget_day=linggan_ai_budget_day(NEW.created_at);
 END IF;
 -- Frozen legacy consumers still supply explicit markers. New executor writes the typed
 -- dispatch column at its fence; absence and charged_tokens=0 never prove no dispatch.
 IF NEW.result->>'callStarted'='true' OR NEW.result->>'dispatchStarted'='true' THEN
   NEW.dispatch_state='started';
 ELSIF NEW.state<>'running' AND NEW.dispatch_state='unknown'
   AND (NEW.result->>'callStarted'='false' OR NEW.result->>'dispatchStarted'='false') THEN
   NEW.dispatch_state='not_dispatched';
 END IF;
 known_input=COALESCE(NEW.input_tokens,COALESCE(NEW.cached_input_tokens,0)+COALESCE(NEW.cached_write_tokens,0));
 known_output=COALESCE(NEW.output_tokens,NEW.reasoning_tokens,0);
 IF NEW.dispatch_state='not_dispatched' THEN
   IF known_input>0 OR known_output>0 THEN RAISE EXCEPTION 'ai_not_dispatched_positive_usage'; END IF;
   NEW.usage_state='not_dispatched'; NEW.measured_tokens=0; NEW.charged_tokens=0;
 ELSIF NEW.input_tokens IS NOT NULL AND NEW.output_tokens IS NOT NULL THEN
   NEW.usage_state='measured'; NEW.measured_tokens=NEW.input_tokens+NEW.output_tokens;
   NEW.charged_tokens=NEW.measured_tokens;
 ELSE
   NEW.usage_state='unknown_reserved'; NEW.measured_tokens=NULL;
   NEW.charged_tokens=GREATEST(NEW.reserved_tokens,NEW.charged_tokens,known_input+known_output);
 END IF;
 -- The quote is derived from the frozen price receipt, never an SDK default zero.
 NEW.cost_pico_usd=NULL;
 IF NEW.price_ref IS NOT NULL THEN
   SELECT p.* INTO price FROM linggan_model_price p
    JOIN linggan_ai_model_identity identity USING(identity_ref)
    JOIN linggan_model_entry model ON model.model_ref=NEW.model_ref AND model.model_id=identity.model_id
    JOIN linggan_model_connection_version model_version ON model_version.version_ref=model.connection_version_ref
      AND model_version.connection_ref=identity.connection_ref
    JOIN linggan_ai_connection_endpoint endpoint ON endpoint.version_ref=NEW.connection_version_ref
      AND endpoint.connection_ref=identity.connection_ref AND endpoint.endpoint_ref=p.endpoint_ref
    WHERE p.price_ref=NEW.price_ref;
   IF NOT FOUND THEN RAISE EXCEPTION 'ai_invocation_price_mismatch'; END IF;
   IF NEW.usage_state='measured' THEN
     NEW.cost_pico_usd=linggan_ai_usage_quote_pico_usd(
       NEW.input_tokens,NEW.output_tokens,NEW.cached_input_tokens,NEW.cached_write_tokens,price);
   END IF;
 END IF;
 IF NEW.dispatch_state='not_dispatched' THEN NEW.cost_pico_usd=0; END IF;
 IF NEW.task_config_ref IS NOT NULL AND NOT EXISTS(SELECT 1 FROM linggan_ai_task_config c
   WHERE c.task_config_ref=NEW.task_config_ref AND c.task_key=NEW.task_key AND c.model_config_ref IS NOT DISTINCT FROM NEW.config_ref)
 THEN RAISE EXCEPTION 'ai_invocation_config_mismatch'; END IF;
 IF NEW.batch_ref IS NOT NULL AND NOT EXISTS(SELECT 1 FROM linggan_ai_batch b
   WHERE b.batch_ref=NEW.batch_ref AND b.task_key=NEW.task_key AND b.task_config_ref=NEW.task_config_ref)
 THEN RAISE EXCEPTION 'ai_invocation_batch_mismatch'; END IF;
 IF NEW.egress_event_ref IS NOT NULL AND NOT EXISTS(SELECT 1 FROM linggan_model_egress_event e
   JOIN linggan_ai_connection_endpoint route ON route.endpoint_ref=e.endpoint_ref
   WHERE e.event_ref=NEW.egress_event_ref AND e.allowed AND e.task_key=NEW.task_key AND route.version_ref=NEW.connection_version_ref)
 THEN RAISE EXCEPTION 'ai_invocation_egress_mismatch'; END IF;
 IF NEW.failure_code IS NOT NULL THEN
   INSERT INTO linggan_ai_failure_code VALUES
    (NEW.failure_code,NULL,NULL,'既有消费者失败码；重试与刹车语义未核实','runtime_unclassified') ON CONFLICT DO NOTHING;
 END IF;
 RETURN NEW;
END $$;

-- Keep the original quote and apply the same pricing rule to late usage only
-- after the existing returned-response quota reconciliation has qualified it.
CREATE OR REPLACE VIEW insights_research_dispatch_cost AS
 SELECT j.approval_ref,j.domain_ref,j.job_ref,r.invocation_ref,r.reserved_pico_usd,i.state,
   COALESCE(i.cost_pico_usd,CASE WHEN u.quota_reconciled THEN
     linggan_ai_usage_quote_pico_usd(
       u.input_tokens,u.output_tokens,u.cached_input_tokens,u.cached_write_tokens,p)
   END) AS quote_pico_usd
 FROM insights_research_dispatch_reservation r
 JOIN insights_research_dispatch_job j USING(job_ref)
 JOIN linggan_model_invocation i USING(invocation_ref)
 JOIN linggan_ai_budget_usage u USING(invocation_ref)
 JOIN linggan_model_price p ON p.price_ref=i.price_ref;
