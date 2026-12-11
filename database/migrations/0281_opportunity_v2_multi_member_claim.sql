-- Allow multiple distinct ops members to claim the same opportunity pick, each receiving
-- their own editable creation draft linked to the pick's shared creation_idea_ref.
-- Existing append-only immutability on linggan_opportunity_v2_decision is preserved.
ALTER TABLE linggan_opportunity_v2_decision
    ADD COLUMN creation_work_ref uuid REFERENCES linggan_creation_work(work_ref);

ALTER TABLE linggan_opportunity_v2_decision
    ADD CONSTRAINT opportunity_v2_decision_claim_work
        CHECK (creation_work_ref IS NULL OR result = 'claimed');

CREATE UNIQUE INDEX opportunity_v2_decision_claim_member_unique
    ON linggan_opportunity_v2_decision (pick_ref, actor_member_ref)
    WHERE result = 'claimed' AND pick_ref IS NOT NULL;

CREATE UNIQUE INDEX opportunity_v2_decision_claim_work_unique
    ON linggan_opportunity_v2_decision (creation_work_ref)
    WHERE creation_work_ref IS NOT NULL;

-- Extend the 0257 domain/ownership guard to validate creation_work_ref on claim decisions.
CREATE OR REPLACE FUNCTION linggan_opportunity_v2_check_domain_refs() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM linggan_comment_problem_definition p
        WHERE p.problem_ref = NEW.problem_ref AND p.domain_ref <> NEW.domain_ref
    ) THEN
        RAISE EXCEPTION 'opportunity problem belongs to a different domain' USING ERRCODE = '23514';
    END IF;
    IF TG_TABLE_NAME = 'linggan_opportunity_v2_decision' THEN
        IF EXISTS (
            SELECT 1 FROM linggan_creation_idea_box i
            WHERE i.idea_ref = NEW.creation_idea_ref AND i.domain_ref <> NEW.domain_ref
        ) THEN
            RAISE EXCEPTION 'opportunity creation idea belongs to a different domain' USING ERRCODE = '23514';
        END IF;
        IF NEW.creation_work_ref IS NOT NULL AND EXISTS (
            SELECT 1 FROM linggan_creation_work w
            WHERE w.work_ref = NEW.creation_work_ref
              AND (w.domain_ref <> NEW.domain_ref
                   OR w.created_by_member_ref IS DISTINCT FROM NEW.actor_member_ref)
        ) THEN
            RAISE EXCEPTION 'opportunity creation work belongs to a different domain or member' USING ERRCODE = '23514';
        END IF;
    END IF;
    RETURN NEW;
END
$$;
