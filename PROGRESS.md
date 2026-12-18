# davbay — Porting & Capability Progress

**Headline Progress: `95.8%`** (`110.2` / `115` weighted capability points)

- **Verified Tests:** `46` passed, `0` failed (`cargo test --workspace`)
- **Features:** `16` active (`15` done, `0` via_crate, `1` partial, `0` todo) · `0` excluded (`na`)
- **Credit Rules:** `done` = 100%, `via_crate` = 100%, `partial` = 40%, `todo` = 0%, `na` = excluded
- **Last Updated:** 2026-12-18 22:59 UTC+6

## Subsystem Breakdown

| Subsystem | Features | Weight | Done | Via Crate | Partial | Todo | Progress |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `webdav` | 5 | 33 | 5 | 0 | 0 | 0 | **100.0%** |
| `caldav` | 6 | 48 | 6 | 0 | 0 | 0 | **100.0%** |
| `carddav` | 3 | 21 | 3 | 0 | 0 | 0 | **100.0%** |
| `storage` | 1 | 8 | 0 | 0 | 1 | 0 | **40.0%** |
| `auth` | 1 | 5 | 1 | 0 | 0 | 0 | **100.0%** |

## Capability Matrix

| Feature | Subsystem | Wt | Status | RFC | Upstream Reference | Rust File | Tests |
| --- | --- | ---: | --- | --- | --- | --- | --- |
| `webdav_propfind_proppatch` | `webdav` | 8 | `done` | RFC 4918 | `reference/sogo/SoObjects/SOGo/SOGoGCSFolder.m` | `crates/davbay-server/src/handlers.rs,crates/davbay-xml/src/request.rs` | `propfind_discovery_chain_with_basic_and_bearer_auth,parses_proppatch_set_and_remove,parses_empty_propfind_as_allprop,e2e_discovery_mkcalendar_proppatch_and_auth,e2e_webdav_copy_move_lock_unlock,copy_move_locks_replace_acls_and_principal_search,rejects_xxe_billion_laughs_deep_nesting_and_oversized_xml,interop_xml_xxe_security_and_prometheus_metrics` |
| `webdav_etag_conditional_headers` | `webdav` | 6 | `done` | RFC 9110,RFC 4918 | `reference/sogo/SoObjects/SOGo/SOGoGCSFolder.m` | `crates/davbay-server/src/handlers.rs,crates/davbay-store/src/memory.rs` | `put_get_delete_with_etag_concurrency_and_reports,etag_concurrency_and_sync_tombstones,e2e_sync_collection_etag_conflicts_and_shared_acl` |
| `webdav_sync_collection` | `webdav` | 8 | `done` | RFC 6578 | `reference/sogo/SoObjects/SOGo/SOGoGCSFolder.m` | `crates/davbay-server/src/handlers.rs,crates/davbay-store/src/postgres.rs` | `parses_sync_collection_report,serializes_multistatus_with_sync_token,e2e_sync_collection_etag_conflicts_and_shared_acl,etag_concurrency_and_sync_tombstones` |
| `webdav_principals_acl` | `webdav` | 7 | `done` | RFC 3744,RFC 5397 | `reference/sogo/SoObjects/SOGo/SOGoPermissions.h` | `crates/davbay-server/src/props.rs,crates/davbay-server/src/handlers.rs,crates/davbay-store/src/memory.rs` | `acl_owner_and_shared_privileges,e2e_sync_collection_etag_conflicts_and_shared_acl,e2e_rfc3744_acl_principal_search_and_delegation,propfind_discovery_chain_with_basic_and_bearer_auth` |
| `well_known_dav_discovery` | `webdav` | 4 | `done` | RFC 6764 | `reference/sogo/SoObjects/SOGo` | `crates/davbay-server/src/handlers.rs` | `well_known_discovery_and_options,e2e_discovery_mkcalendar_proppatch_and_auth,interop_apple_macos_ios_calendar_and_contacts` |
| `icalendar_parser_serializer` | `caldav` | 8 | `done` | RFC 5545 | `reference/sogo/SoObjects/Appointments/iCalEvent+SOGo.m` | `crates/davbay-ical/src/calendar.rs,crates/davbay-ical/src/lines.rs` | `unfolds_and_folds_at_75_octets_with_nested_components` |
| `icalendar_rrule_expansion` | `caldav` | 9 | `done` | RFC 5545 | `reference/sogo/SoObjects/Appointments/iCalRepeatableEntityObject+SOGo.m` | `crates/davbay-ical/src/rrule.rs,crates/davbay-ical/src/calendar.rs` | `expands_weekly_rrule_with_byday_count_and_exdate,expands_monthly_ordinal_byday_and_negative_bymonthday,expands_yearly_and_rdate_and_recurrence_id_override,timezone_dst_preserves_wall_clock_time,expands_byhour_byminute_bysecond_byyearday_byweekno_and_bysetpos,expands_calendar_data_for_range_and_filters_vtodo_vjournal,custom_vtimezone_dst_and_exdate_rdate_recurrence_id_expand_and_limit,adversarial_malformed_ical_corpus_never_panics` |
| `caldav_mkcalendar_put_get` | `caldav` | 7 | `done` | RFC 4791 | `reference/sogo/SoObjects/Appointments/SOGoAppointmentFolder.m` | `crates/davbay-server/src/handlers.rs` | `e2e_discovery_mkcalendar_proppatch_and_auth,put_get_delete_with_etag_concurrency_and_reports,parses_mkcalendar_and_mkcol` |
| `caldav_query_multiget_reports` | `caldav` | 9 | `done` | RFC 4791 | `reference/sogo/SoObjects/Appointments/SOGoAppointmentFolder.m` | `crates/davbay-server/src/handlers.rs,crates/davbay-ical/src/calendar.rs` | `e2e_rrule_calendar_query_and_free_busy_query,put_get_delete_with_etag_concurrency_and_reports,parses_calendar_query_and_free_busy_query,interop_thunderbird_lightning_concurrency_and_reports,interop_davx5_android_mkcalendar_vtodo_and_vcard_3_4` |
| `caldav_freebusy_query` | `caldav` | 6 | `done` | RFC 4791 | `reference/sogo/SoObjects/Appointments/SOGoAppointmentFolder.m` | `crates/davbay-ical/src/freebusy.rs,crates/davbay-server/src/handlers.rs` | `computes_free_busy_merges_overlapping_and_skips_transparent,e2e_rrule_calendar_query_and_free_busy_query` |
| `caldav_scheduling_itip` | `caldav` | 9 | `done` | RFC 6638,RFC 5546 | `reference/sogo/SoObjects/Appointments` | `crates/davbay-server/src/handlers.rs,crates/davbay-server/src/imip.rs,crates/davbay-store/src/postgres.rs` | `e2e_carddav_and_rfc6638_scheduling,e2e_rfc6638_implicit_scheduling_imip_and_calendar_expand,builds_rfc6047_imip_mime_and_records_delivery,serializes_schedule_response` |
| `vcard_3_4_parser_serializer` | `carddav` | 7 | `done` | RFC 6350,RFC 2426 | `reference/sogo/SoObjects/Contacts/SOGoContactGCSEntry.m` | `crates/davbay-vcard/src/card.rs` | `parses_vcard_3_0_shorthand_params,parses_and_roundtrips_vcard_with_apple_item_groups,adversarial_malformed_vcard_corpus_never_panics` |
| `carddav_addressbook_crud` | `carddav` | 6 | `done` | RFC 6352 | `reference/sogo/SoObjects/Contacts/SOGoContactGCSFolder.m` | `crates/davbay-server/src/handlers.rs` | `carddav_mkcol_put_and_addressbook_query,e2e_carddav_and_rfc6638_scheduling` |
| `carddav_query_multiget_reports` | `carddav` | 8 | `done` | RFC 6352 | `reference/sogo/SoObjects/Contacts/SOGoContactGCSFolder.m` | `crates/davbay-server/src/handlers.rs,crates/davbay-vcard/src/filter.rs` | `evaluates_rich_carddav_filters,carddav_mkcol_put_and_addressbook_query,parses_rich_addressbook_query` |
| `postgres_dav_store` | `storage` | 8 | `partial` | - | `reference/sogo/SoObjects/SOGo/SOGoGCSFolder.m` | `crates/davbay-store/src/postgres.rs,crates/davbay-store/migrations/0001_initial.sql,crates/davbay-store/migrations/0002_locks_auth_and_scheduling.sql` | `initial_migration_sql_contains_core_tables,copy_move_locks_replace_acls_and_principal_search` |
| `dav_auth_basic_bearer` | `auth` | 5 | `done` | RFC 7617,RFC 6750 | `reference/sogo/SoObjects/SOGo` | `crates/davbay-server/src/auth.rs` | `argon2id_and_bearer_token_hashing_work,e2e_discovery_mkcalendar_proppatch_and_auth,propfind_discovery_chain_with_basic_and_bearer_auth` |
