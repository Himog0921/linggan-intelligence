-- Hiding a private draft changes only list membership. Its saved revision,
-- edit time, source references and existing delivery receipts stay intact.
ALTER TABLE insights_personal_writing_plan
    ADD COLUMN removed boolean NOT NULL DEFAULT false;
