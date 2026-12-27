SELECT t.slot_key,t.source_version,t.current_materialization_ref,
       b.block->>'text' AS raw_text,b.position AS block_position,b.block->'time' AS block_time,
       to_char(t.observed_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS observed_at,
       NULL::text AS occurred_at
FROM insights_transcript t
CROSS JOIN LATERAL jsonb_array_elements(t.blocks) WITH ORDINALITY AS b(block,position)
WHERE t.content_public_ref=$1 AND t.reading_ref=$2 AND b.block->>'ref'=$3
  AND b.block->>'kind'<>'gap'
  AND b.block->>'contentType' IS DISTINCT FROM 'visual_description'
  AND jsonb_typeof(b.block->'text')='string'
