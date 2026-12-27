WITH superseded AS (
           UPDATE insights_research_need SET state='superseded',reason='basis_changed',
             updated_at=scope_001_now(),last_change=$6
           WHERE profile_ref=$1 AND lane=$2 AND target_key=$3 AND question_key=$4
             AND need_ref<>$5 AND state NOT IN ('superseded','cancelled')
           RETURNING need_ref
         )
         UPDATE insights_research_demand SET state='ended',ended_at=scope_001_now()
         WHERE need_ref IN (SELECT need_ref FROM superseded) AND state='active'
