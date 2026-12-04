-- The parser version the download expected; NULL when none was known.
ALTER TABLE sitemaps_raw ADD COLUMN expected_version BIGINT CHECK (expected_version >= 0);
ALTER TABLE offer_details_raw ADD COLUMN expected_version BIGINT CHECK (expected_version >= 0);
