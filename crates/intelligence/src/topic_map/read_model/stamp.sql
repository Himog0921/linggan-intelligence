-- Exact committed vector. MAX(xid) would lose a late commit by another writer.
WITH covered AS (
    SELECT c.oid, c.relname, c.relfilenode AS source_file,
           t.oid AS trigger_id, t.xmin AS trigger_version,
           p.xmin AS function_version, m.oid AS marker_id, m.relfilenode
    FROM pg_class c
    JOIN pg_trigger t ON t.tgrelid = c.oid
    JOIN pg_proc p ON p.oid = t.tgfoid
    JOIN pg_class m ON m.oid = 'linggan_topic_page_generation'::regclass
    WHERE c.relnamespace = current_schema()::regnamespace
      AND c.relname::text = ANY($1)
      AND c.relkind = 'r' AND c.relpersistence = 'p'
      AND NOT c.relhassubclass AND NOT c.relispartition
      AND NOT c.relrowsecurity AND has_table_privilege(c.oid, 'SELECT')
      AND m.relkind = 'r' AND NOT m.relrowsecurity
      AND t.tgname = 'lgi_topic_map_mark_v1' AND t.tgenabled = 'A'
      AND t.tgtype = 60 -- AFTER STATEMENT, INSERT | DELETE | UPDATE | TRUNCATE
      AND t.tgqual IS NULL AND t.tgattr = ''::int2vector
      AND p.oid = 'linggan_mark_topic_revision()'::regprocedure
      AND p.prosrc = $2
), writers AS (
    SELECT source, jsonb_agg(jsonb_build_array(writer, generation::text) ORDER BY writer) AS vector
    FROM linggan_topic_page_generation
    GROUP BY source
)
SELECT jsonb_build_array(
    current_setting('TimeZone'), current_setting('DateStyle'),
    current_setting('IntervalStyle'), current_setting('extra_float_digits'),
    current_setting('bytea_output'),
    jsonb_agg(to_jsonb(c) ORDER BY c.oid)
)::text AS coverage,
    jsonb_object_agg(c.relname, coalesce(w.vector, '[]'::jsonb)) AS vectors
FROM covered c LEFT JOIN writers w ON w.source = c.oid
HAVING count(*) = cardinality($1)
