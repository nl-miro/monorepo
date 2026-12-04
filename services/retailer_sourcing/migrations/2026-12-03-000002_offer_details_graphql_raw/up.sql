-- One row per GraphQL offer download, pointing at its artifact in object storage.
CREATE TABLE offer_details_graphql_raw (
    id UUID PRIMARY KEY,
    offer_id UUID NOT NULL UNIQUE,
    product_id TEXT NOT NULL,
    retailer_code TEXT NOT NULL,
    acquired_at TIMESTAMPTZ NOT NULL,
    storage JSONB NOT NULL,
    requested_context JSONB,
    context JSONB,
    -- The parser version the download expected; NULL when none was known.
    expected_version BIGINT CHECK (expected_version >= 0)
);
