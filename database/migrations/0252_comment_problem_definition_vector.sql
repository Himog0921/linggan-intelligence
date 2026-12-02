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
