-- 0104 made the material source mandatory when it removed cross-industry
-- sessions. Keep 0161's exactly-one-source check and allow its Ops alternative.
ALTER TABLE collection_detail_page_session
    ALTER COLUMN content_public_ref DROP NOT NULL;
