UPDATE insights_research_need n SET state='cancelled',reason='no_active_consumer',updated_at=scope_001_now()
         WHERE profile_ref=$1 AND lane='A' AND state IN ('pending','waiting')
          AND NOT EXISTS(SELECT FROM insights_research_demand d WHERE d.need_ref=n.need_ref AND d.state='active')
          AND NOT EXISTS(SELECT FROM insights_research_binding b WHERE b.need_ref=n.need_ref AND b.supplier_request_ref IS NOT NULL)
