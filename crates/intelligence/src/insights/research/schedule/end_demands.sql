UPDATE insights_research_demand d SET state='ended',ended_at=scope_001_now()
         FROM insights_research_need n WHERE n.need_ref=d.need_ref AND n.profile_ref=$1 AND n.lane='A'
           AND d.state='active' AND (
            (d.source_kind='member' AND NOT (d.request_ref=ANY($2)))
            OR (d.source_kind='auto' AND (NOT $3 OR NOT (d.component_key=ANY($4))))
            OR (d.source_kind='existing' AND d.source_ref IS DISTINCT FROM $5))
