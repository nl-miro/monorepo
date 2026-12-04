// @generated automatically by Diesel CLI.

use diesel::table;

table! {
    offer_details_raw (id) {
        id -> Uuid,
        offer_id -> Uuid,
        url -> Text,
        acquired_at -> Timestamptz,
        retailer_code -> Text,
        storage -> Jsonb,
        requested_context -> Nullable<Jsonb>,
        context -> Nullable<Jsonb>,
        expected_version -> Nullable<Int8>,
    }
}
