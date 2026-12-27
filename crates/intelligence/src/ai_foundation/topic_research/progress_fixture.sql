-- Independent proof schema. Thirty-one observed runs tie on created_at.
CREATE TABLE linggan_topic_research_run (run_ref uuid PRIMARY KEY, domain_ref uuid, work_refs uuid[], created_at timestamptz);
CREATE TABLE linggan_topic_research_window (window_ref uuid PRIMARY KEY, run_ref uuid, work_ref uuid, input_refs jsonb);
CREATE TABLE linggan_topic_research_stage (window_ref uuid, item_ref uuid, stage_number int, PRIMARY KEY(window_ref,stage_number));
CREATE TABLE linggan_ai_research_item_outcome (item_ref uuid PRIMARY KEY, state text, failure_code text, wait_reason text);
CREATE TABLE linggan_topic_assignment_unit_window (window_ref uuid PRIMARY KEY);
CREATE TABLE linggan_topic_research_window_outcome (window_ref uuid PRIMARY KEY, state text, failure_code text);
CREATE TABLE linggan_ai_batch_item (item_ref uuid PRIMARY KEY, batch_ref uuid);
CREATE TABLE linggan_ai_batch (batch_ref uuid PRIMARY KEY, task_key text);
CREATE TABLE linggan_ai_batch_item_control (item_ref uuid PRIMARY KEY, next_attempt_at timestamptz);
CREATE TABLE linggan_topic_research_result (window_ref uuid PRIMARY KEY, core_json jsonb);
CREATE TABLE linggan_topic_work_research_points_request (request_ref uuid PRIMARY KEY, domain_ref uuid, work_ref uuid, item_ref uuid, created_at timestamptz);
CREATE TABLE linggan_topic_work_research_points_result (request_ref uuid PRIMARY KEY, research_points jsonb);
CREATE FUNCTION ref(int) RETURNS uuid LANGUAGE sql AS 'SELECT lpad(to_hex($1),32,''0'')::uuid';
INSERT INTO linggan_topic_research_run
 SELECT ref(n),ref(CASE WHEN n=33 THEN 2 ELSE 1 END),ARRAY[ref(n)],'2026-01-01'
 FROM generate_series(1,33) n;
INSERT INTO linggan_topic_research_window
 SELECT run_ref,run_ref,run_ref,'{"executionMode":"single_pass"}' FROM linggan_topic_research_run;
-- 32 has no observed stage. Windows 30 and 31 share one dispatch.
INSERT INTO linggan_topic_research_stage
 SELECT ref(n),ref(least(n,30)),0 FROM generate_series(1,31) n;
INSERT INTO linggan_topic_research_stage VALUES(ref(33),ref(33),0);
INSERT INTO linggan_ai_research_item_outcome
 SELECT ref(n),CASE n WHEN 1 THEN 'failed' WHEN 2 THEN 'skipped' WHEN 3 THEN 'running' ELSE 'succeeded' END,
        CASE WHEN n=2 THEN 'topic_assignment_not_required' END,NULL
 FROM generate_series(1,33) n;
INSERT INTO linggan_topic_assignment_unit_window VALUES(ref(30)),(ref(31));
INSERT INTO linggan_topic_research_window_outcome VALUES(ref(30),'succeeded',NULL),(ref(31),'failed','topic_assignment_source_missing');
INSERT INTO linggan_topic_research_result VALUES(ref(30),'{"researchFailure":"partial","rejectedUnits":[1,2]}');
INSERT INTO linggan_ai_batch VALUES(ref(1),'topic_research');
INSERT INTO linggan_ai_batch_item SELECT item_ref,ref(1) FROM linggan_ai_research_item_outcome;
INSERT INTO linggan_ai_batch_item_control SELECT item_ref,'2026-01-01' FROM linggan_ai_research_item_outcome;
INSERT INTO linggan_topic_work_research_points_request VALUES
 (ref(1),ref(1),ref(7),ref(4),'2026-01-01'),(ref(2),ref(1),ref(7),ref(3),'2026-01-01');
INSERT INTO linggan_topic_work_research_points_result VALUES(ref(1),'[]');
