// @generated automatically by Diesel CLI.

use diesel::table;

table! {
    offer_details_graphql_raw (id) {
        id -> Uuid,
        offer_id -> Uuid,
        product_id -> Text,
        retailer_code -> Text,
        acquired_at -> Timestamptz,
        storage -> Jsonb,
        requested_context -> Nullable<Jsonb>,
        context -> Nullable<Jsonb>,
        expected_version -> Nullable<Int8>,
    }
}
