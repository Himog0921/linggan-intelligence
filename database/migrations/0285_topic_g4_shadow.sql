-- Topic G4 ranks the complete directory outside assignment execution. Only definition
-- vectors and derived rank receipts are stored. There is no automatic enablement.
CREATE EXTENSION IF NOT EXISTS vector WITH SCHEMA public;

CREATE TABLE linggan_topic_g4_definition_vector (
 definition_ref uuid NOT NULL REFERENCES linggan_topic_definition(definition_ref),
 model_revision text NOT NULL CHECK (model_revision ~ '^[0-9a-f]{40}$'),
 encoding_version text NOT NULL CHECK (encoding_version <> ''),
 text_sha256 text NOT NULL CHECK (text_sha256 ~ '^[0-9a-f]{64}$'),
 embedding public.vector(512) NOT NULL CHECK (abs(public.vector_norm(embedding)-1)<=0.001),
 created_at timestamptz NOT NULL DEFAULT scope_001_now(),
 PRIMARY KEY (definition_ref,model_revision,encoding_version,text_sha256)
);
CREATE TRIGGER topic_g4_definition_vector_immutable
 BEFORE UPDATE OR DELETE ON linggan_topic_g4_definition_vector
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

CREATE TABLE linggan_topic_g4_shadow_result (
 window_ref uuid NOT NULL REFERENCES linggan_topic_research_result(window_ref),
 invocation_ref uuid NOT NULL REFERENCES linggan_model_invocation(invocation_ref),
 model_revision text NOT NULL CHECK (model_revision ~ '^[0-9a-f]{40}$'),
 encoding_version text NOT NULL CHECK (encoding_version <> ''),
 catalog_sha256 text NOT NULL CHECK (catalog_sha256 ~ '^[0-9a-f]{64}$'),
 catalog_size integer NOT NULL CHECK (catalog_size>=0),
 outcome text NOT NULL CHECK (outcome IN ('ranked','catalog_changed','source_unavailable','source_changed','input_rejected')),
 rankings jsonb CHECK (rankings IS NULL OR (jsonb_typeof(rankings)='array' AND jsonb_array_length(rankings)>0)),
 created_at timestamptz NOT NULL DEFAULT scope_001_now(),
 CHECK ((outcome='ranked')=(rankings IS NOT NULL)),
 CHECK (outcome<>'ranked' OR catalog_size>0),
 PRIMARY KEY (window_ref,model_revision,encoding_version)
);
CREATE TRIGGER topic_g4_shadow_result_immutable
 BEFORE UPDATE OR DELETE ON linggan_topic_g4_shadow_result
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
