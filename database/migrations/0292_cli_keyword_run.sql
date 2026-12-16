-- Domain research grants cover one-off keyword samples. Only the submitter
-- can resume a batch through the researcher API.
CREATE TABLE linggan_cli_keyword_run (
    run_ref uuid PRIMARY KEY REFERENCES collection_run(run_ref) ON DELETE CASCADE,
    member_ref uuid NOT NULL REFERENCES linggan_ops_member(member_ref)
);
