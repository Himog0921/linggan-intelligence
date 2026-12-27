WITH restricted AS (
           UPDATE insights_research_need SET state='blocked',reason='scope_unavailable',
             last_change=$2,updated_at=scope_001_now()
           WHERE profile_ref=$1 AND ($3::text IS NULL OR lane=$3)
             AND state NOT IN ('superseded','cancelled','blocked') RETURNING need_ref
         )
         UPDATE insights_research_demand SET state='ended',ended_at=scope_001_now()
          WHERE state='active' AND need_ref IN(SELECT need_ref FROM restricted)
