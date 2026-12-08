-- The first rollout used the wrong metric name. Verify that no recorded value would change meaning.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM linggan_ops_daily_report WHERE return_cards_count IS NOT NULL)
        OR EXISTS (SELECT 1 FROM linggan_ops_daily_report_revision WHERE return_cards_count IS NOT NULL)
    THEN
        RAISE EXCEPTION 'Existing return card counts require reconciliation before enabling push card reporting';
    END IF;
END;
$$;

ALTER TABLE linggan_ops_member RENAME COLUMN return_cards_only TO push_cards_only;

ALTER TABLE linggan_ops_daily_report RENAME COLUMN return_cards_count TO push_cards_count;
ALTER TABLE linggan_ops_daily_report
    RENAME CONSTRAINT linggan_ops_daily_report_return_cards_count_check TO linggan_ops_daily_report_push_cards_count_check;
ALTER TABLE linggan_ops_daily_report
    RENAME CONSTRAINT linggan_ops_daily_return_cards_native TO linggan_ops_daily_push_cards_native;

ALTER TABLE linggan_ops_daily_report_revision RENAME COLUMN return_cards_count TO push_cards_count;
ALTER TABLE linggan_ops_daily_report_revision
    RENAME CONSTRAINT linggan_ops_daily_report_revision_return_cards_count_check TO linggan_ops_daily_report_revision_push_cards_count_check;
