ALTER TABLE linggan_comment_research_automation
    ADD COLUMN cadence text NOT NULL DEFAULT 'daily' CHECK (cadence IN ('daily','incremental')),
    ADD COLUMN interval_minutes integer NOT NULL DEFAULT 30 CHECK (interval_minutes BETWEEN 10 AND 720),
    ADD COLUMN held_quota_start timestamptz,
    ADD COLUMN held_quota_end timestamptz,
    ADD CHECK (NOT enabled OR cadence='daily' OR auto_submit),
    ADD CHECK ((held_quota_start IS NULL) = (held_quota_end IS NULL) AND held_quota_start < held_quota_end);

CREATE INDEX linggan_comment_research_selection_quota_day
    ON linggan_comment_research_selection(domain_ref,generated_at);

-- Some zones repeat midnight when clocks fall back. The local day starts at its first occurrence.
CREATE FUNCTION linggan_comment_research_midnight(p_day date, p_zone text)
RETURNS timestamptz LANGUAGE sql STABLE AS $$
    SELECT least(p_day::timestamp AT TIME ZONE p_zone,
                 ((p_day::timestamp-interval '1 second') AT TIME ZONE p_zone)+interval '1 second')
$$;

-- A timezone edit keeps the current quota window until its original boundary.
-- The first window in the new timezone counts only time at or after that boundary.
CREATE FUNCTION linggan_comment_research_quota_window(
    p_now timestamptz, p_zone text, p_held_start timestamptz, p_held_end timestamptz
) RETURNS TABLE (starts_at timestamptz, ends_at timestamptz) LANGUAGE sql STABLE AS $$
    WITH local_day AS (SELECT (p_now AT TIME ZONE p_zone)::date AS day)
    SELECT CASE WHEN p_now < p_held_end THEN p_held_start
                ELSE greatest(linggan_comment_research_midnight(day,p_zone),p_held_end) END,
           CASE WHEN p_now < p_held_end THEN p_held_end
                ELSE linggan_comment_research_midnight(day+1,p_zone) END
    FROM local_day
$$;
