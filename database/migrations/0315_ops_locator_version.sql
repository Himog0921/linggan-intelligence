-- Correcting a publication's account can leave the signed URL unchanged.
-- Preserve each version's exact author/locator binding and all historical references.
ALTER TABLE linggan_ops_publication_execution_locator
    DROP CONSTRAINT linggan_ops_publication_execu_publication_ref_locator_sha25_key,
    ADD CONSTRAINT ops_locator_version_url_unique
        UNIQUE (publication_ref, publication_version, locator_sha256);
