-- G4 (Mog 2026-11-30, root fix for the comment problem catalog limit): local WeMM vectors for
-- Problem definitions only. Comment text is embedded transiently at request time for recall and
-- is never stored, here or anywhere else. Nothing below enables execution, sets a budget or
-- turns a switch on; comment_embedding stays off until a person configures and enables it.

CREATE EXTENSION IF NOT EXISTS vector WITH SCHEMA public;

-- One vector per immutable definition and pinned model revision. The definition text is never
-- copied: text_sha256 only proves which canonical text (text_version) was encoded. A withdrawn
-- definition keeps its row, like the definition itself, and every reader excludes it through
-- linggan_comment_problem_withdrawn_source.
CREATE TABLE linggan_comment_problem_definition_vector (
 definition_ref uuid NOT NULL REFERENCES linggan_comment_problem_definition(definition_ref),
 model_revision text NOT NULL CHECK(model_revision ~ '^[0-9a-f]{40}$'),
 text_version text NOT NULL CHECK(text_version='comment-problem-definition-text.v1'),
 text_sha256 text NOT NULL CHECK(text_sha256 ~ '^[0-9a-f]{64}$'),
 vector public.vector(512) NOT NULL CHECK(abs(public.vector_norm(vector)-1)<=0.001),
 created_at timestamptz NOT NULL DEFAULT scope_001_now(),
 PRIMARY KEY(definition_ref,model_revision)
);
CREATE TRIGGER linggan_comment_problem_definition_vector_immutable
 BEFORE UPDATE OR DELETE ON linggan_comment_problem_definition_vector
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

-- Every local encoding request is admitted and charged before the runtime is called. The ledger
-- holds counts only, never text. A capped comment_embedding budget is counted in encoded
-- characters per budget day, because the local runtime reports no provider token usage.
CREATE TABLE linggan_comment_embedding_call (
 call_ref uuid PRIMARY KEY,
 task_config_ref uuid NOT NULL,
 task_key text NOT NULL DEFAULT 'comment_embedding' CHECK(task_key='comment_embedding'),
 purpose text NOT NULL CHECK(purpose IN ('definition_vector','recall_query')),
 domain_ref uuid NOT NULL REFERENCES observation_domain,
 model_revision text NOT NULL CHECK(model_revision ~ '^[0-9a-f]{40}$'),
 text_count integer NOT NULL CHECK(text_count BETWEEN 1 AND 32),
 char_count bigint NOT NULL CHECK(char_count>0),
 budget_day date NOT NULL,
 created_at timestamptz NOT NULL DEFAULT scope_001_now(),
 FOREIGN KEY(task_config_ref,task_key) REFERENCES linggan_ai_task_config(task_config_ref,task_key)
);
CREATE INDEX linggan_comment_embedding_call_day ON linggan_comment_embedding_call(budget_day);
CREATE TRIGGER linggan_comment_embedding_call_immutable
 BEFORE UPDATE OR DELETE ON linggan_comment_embedding_call
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

-- How each admitted request's runtime call ended. A charge without an outcome means the call
-- was interrupted (for example the process stopped) after being charged; it stays charged and
-- counts neither as success nor as failure. Consecutive runtime failures since the last success
-- back the runtime off (15 minutes, doubling, at most 4 hours) so a broken local runtime is not
-- retried, charged and resubmitted on every scan. A rejection is the runtime answering that one
-- input cannot be encoded; it does not back the runtime off.
CREATE TABLE linggan_comment_embedding_outcome (
 call_ref uuid PRIMARY KEY REFERENCES linggan_comment_embedding_call,
 result text NOT NULL CHECK(result IN ('ok','runtime_failure','rejected')),
 finished_at timestamptz NOT NULL DEFAULT scope_001_now()
);
CREATE INDEX linggan_comment_embedding_outcome_recent ON linggan_comment_embedding_outcome(finished_at DESC);
CREATE TRIGGER linggan_comment_embedding_outcome_immutable
 BEFORE UPDATE OR DELETE ON linggan_comment_embedding_outcome
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
CREATE FUNCTION linggan_comment_embedding_backoff_until() RETURNS timestamptz LANGUAGE sql STABLE AS $$
 WITH last_ok AS (SELECT max(finished_at) AS at FROM linggan_comment_embedding_outcome WHERE result='ok'),
 streak AS (
  SELECT count(*) AS failures,max(o.finished_at) AS last_failure
  FROM linggan_comment_embedding_outcome o,last_ok
  WHERE o.result='runtime_failure' AND (last_ok.at IS NULL OR o.finished_at>last_ok.at))
 SELECT CASE WHEN failures=0 THEN NULL
  ELSE last_failure+interval '15 minutes'*power(2,least(failures,5)-1) END
 FROM streak
$$;

-- A definition the runtime explicitly refused to encode on its own (`invalid_request`, after
-- its batch was split). While the rejection is active the definition is not retried for that
-- model revision and no longer counts as missing; it simply takes no part in vector pairing or
-- recall. An operator retry appends a retry record; a rejection is active only if it is newer
-- than the latest retry. Neither table is ever updated or deleted. The definition text is not
-- copied, only its hash.
--
-- Vector, rejection and retry keys do not include `text_version`: there is one canonical
-- definition text today. Introducing another text version must migrate these keys first.
CREATE TABLE linggan_comment_problem_definition_vector_rejection (
 rejection_ref uuid PRIMARY KEY,
 definition_ref uuid NOT NULL REFERENCES linggan_comment_problem_definition(definition_ref),
 model_revision text NOT NULL CHECK(model_revision ~ '^[0-9a-f]{40}$'),
 text_sha256 text NOT NULL CHECK(text_sha256 ~ '^[0-9a-f]{64}$'),
 rejected_at timestamptz NOT NULL DEFAULT scope_001_now()
);
CREATE INDEX linggan_comment_problem_definition_vector_rejection_key
 ON linggan_comment_problem_definition_vector_rejection(definition_ref,model_revision,rejected_at);
CREATE TRIGGER linggan_comment_problem_definition_vector_rejection_immutable
 BEFORE UPDATE OR DELETE ON linggan_comment_problem_definition_vector_rejection
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
CREATE TABLE linggan_comment_problem_definition_vector_retry (
 retry_ref uuid PRIMARY KEY,
 definition_ref uuid NOT NULL REFERENCES linggan_comment_problem_definition(definition_ref),
 model_revision text NOT NULL CHECK(model_revision ~ '^[0-9a-f]{40}$'),
 reason text NOT NULL CHECK(char_length(btrim(reason)) BETWEEN 1 AND 300),
 requested_at timestamptz NOT NULL DEFAULT scope_001_now()
);
CREATE INDEX linggan_comment_problem_definition_vector_retry_key
 ON linggan_comment_problem_definition_vector_retry(definition_ref,model_revision,requested_at);
CREATE TRIGGER linggan_comment_problem_definition_vector_retry_immutable
 BEFORE UPDATE OR DELETE ON linggan_comment_problem_definition_vector_retry
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
CREATE VIEW linggan_comment_problem_definition_vector_active_rejection AS
 SELECT rejection.definition_ref,rejection.model_revision,max(rejection.rejected_at) AS rejected_at
 FROM linggan_comment_problem_definition_vector_rejection rejection
 GROUP BY rejection.definition_ref,rejection.model_revision
 HAVING max(rejection.rejected_at)>COALESCE((
  SELECT max(retry.requested_at) FROM linggan_comment_problem_definition_vector_retry retry
  WHERE retry.definition_ref=rejection.definition_ref AND retry.model_revision=rejection.model_revision
 ),'-infinity'::timestamptz);

-- Which catalog a research unit's call actually saw: the whole live catalog, or the recall
-- selection computed with a stated model revision. Existing dispatches were all full.
ALTER TABLE linggan_comment_research_unit_dispatch
 ADD COLUMN catalog_mode text NOT NULL DEFAULT 'full' CHECK(catalog_mode IN ('full','recall')),
 ADD COLUMN recall_model_revision text CHECK(recall_model_revision ~ '^[0-9a-f]{40}$'),
 ADD CONSTRAINT linggan_comment_research_unit_dispatch_recall_revision
  CHECK((catalog_mode='recall')=(recall_model_revision IS NOT NULL));

-- How a consolidation call's pairs were proposed: every candidate pair of a small catalog, or
-- vector-ranked neighbours of the run's new candidates.
ALTER TABLE linggan_comment_problem_consolidation_dispatch
 ADD COLUMN pairing_mode text NOT NULL DEFAULT 'full' CHECK(pairing_mode IN ('full','vector')),
 ADD COLUMN pairing_model_revision text CHECK(pairing_model_revision ~ '^[0-9a-f]{40}$'),
 ADD CONSTRAINT linggan_comment_problem_consolidation_dispatch_vector_revision
  CHECK((pairing_mode='vector')=(pairing_model_revision IS NOT NULL));

-- comment_embedding becomes a connected local task. It keeps its switch off and its budget
-- unconfigured; the seed configuration below only states the handler contract it runs.
UPDATE linggan_ai_task
SET lifecycle='active',handler_contract='comment-embedding.local-wemm.v1',label='需求定义向量（本机）'
WHERE task_key='comment_embedding' AND lifecycle='frozen';
WITH config AS (
 INSERT INTO linggan_ai_task_config(task_config_ref,task_key,execution_contract,material_columns,budget_mode,origin)
 SELECT gen_random_uuid(),'comment_embedding','comment-embedding.local-wemm.v1','[]','unconfigured','seed'
 WHERE EXISTS(SELECT 1 FROM linggan_ai_task WHERE task_key='comment_embedding' AND handler_contract='comment-embedding.local-wemm.v1')
 RETURNING task_config_ref
)
UPDATE linggan_ai_task_setting setting
SET current_config_ref=config.task_config_ref,revision=setting.revision+1,updated_at=scope_001_now()
FROM config WHERE setting.task_key='comment_embedding';
