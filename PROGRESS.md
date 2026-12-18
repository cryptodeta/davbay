# davbay — Porting & Capability Progress

**Headline Progress: `76.0%`** (`87.4` / `115` weighted capability points)

- **Verified Tests:** `29` passed, `0` failed (`cargo test --workspace`)
- **Features:** `16` active (`10` done, `0` via_crate, `6` partial, `0` todo) · `0` excluded (`na`)
- **Credit Rules:** `done` = 100%, `via_crate` = 100%, `partial` = 40%, `todo` = 0%, `na` = excluded
- **Last Updated:** 2026-12-18 20:05 UTC+6

## Subsystem Breakdown

| Subsystem | Features | Weight | Done | Via Crate | Partial | Todo | Progress |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `webdav` | 5 | 33 | 3 | 0 | 2 | 0 | **72.7%** |
| `caldav` | 6 | 48 | 4 | 0 | 2 | 0 | **77.5%** |
| `carddav` | 3 | 21 | 3 | 0 | 0 | 0 | **100.0%** |
| `storage` | 1 | 8 | 0 | 0 | 1 | 0 | **40.0%** |
| `auth` | 1 | 5 | 0 | 0 | 1 | 0 | **40.0%** |

## Capability Matrix

| Feature | Subsystem | Wt | Status | RFC | Upstream Reference | Rust File | Tests |
| --- | --- | ---: | --- | --- | --- | --- | --- |
| `webdav_propfind_proppatch` | `webdav` | 8 | `partial` | RFC 4918 | `reference/sogo/SoObjects/SOGo/SOGoGCSFolder.m` | `crates/davbay-server/src/handlers.rs,crates/davbay-xml/src/request.rs` | `propfind_discovery_chain_with_basic_and_bearer_auth,parses_proppatch_set_and_remove,parses_empty_propfind_as_allprop,e2e_discovery_mkcalendar_proppatch_and_auth` |
| `webdav_etag_conditional_headers` | `webdav` | 6 | `done` | RFC 9110,RFC 4918 | `reference/sogo/SoObjects/SOGo/SOGoGCSFolder.m` | `crates/davbay-server/src/handlers.rs,crates/davbay-store/src/memory.rs` | `put_get_delete_with_etag_concurrency_and_reports,etag_concurrency_and_sync_tombstones,e2e_sync_collection_etag_conflicts_and_shared_acl` |
| `webdav_sync_collection` | `webdav` | 8 | `done` | RFC 6578 | `reference/sogo/SoObjects/SOGo/SOGoGCSFolder.m` | `crates/davbay-server/src/handlers.rs,crates/davbay-store/src/postgres.rs` | `parses_sync_collection_report,serializes_multistatus_with_sync_token,e2e_sync_collection_etag_conflicts_and_shared_acl,etag_concurrency_and_sync_tombstones` |
| `webdav_principals_acl` | `webdav` | 7 | `partial` | RFC 3744,RFC 5397 | `reference/sogo/SoObjects/SOGo/SOGoPermissions.h` | `crates/davbay-server/src/props.rs,crates/davbay-server/src/handlers.rs,crates/davbay-store/src/memory.rs` | `acl_owner_and_shared_privileges,e2e_sync_collection_etag_conflicts_and_shared_acl,propfind_discovery_chain_with_basic_and_bearer_auth` |
| `well_known_dav_discovery` | `webdav` | 4 | `done` | RFC 6764 | `reference/sogo/SoObjects/SOGo` | `crates/davbay-server/src/handlers.rs` | `well_known_discovery_and_options,e2e_discovery_mkcalendar_proppatch_and_auth` |
| `icalendar_parser_serializer` | `caldav` | 8 | `done` | RFC 5545 | `reference/sogo/SoObjects/Appointments/iCalEvent+SOGo.m` | `crates/davbay-ical/src/calendar.rs,crates/davbay-ical/src/lines.rs` | `unfolds_and_folds_at_75_octets_with_nested_components` |
| `icalendar_rrule_expansion` | `caldav` | 9 | `partial` | RFC 5545 | `reference/sogo/SoObjects/Appointments/iCalRepeatableEntityObject+SOGo.m` | `crates/davbay-ical/src/rrule.rs,crates/davbay-ical/src/calendar.rs` | `expands_weekly_rrule_with_byday_count_and_exdate,expands_monthly_ordinal_byday_and_negative_bymonthday,expands_yearly_and_rdate_and_recurrence_id_override,timezone_dst_preserves_wall_clock_time` |
| `caldav_mkcalendar_put_get` | `caldav` | 7 | `done` | RFC 4791 | `reference/sogo/SoObjects/Appointments/SOGoAppointmentFolder.m` | `crates/davbay-server/src/handlers.rs` | `e2e_discovery_mkcalendar_proppatch_and_auth,put_get_delete_with_etag_concurrency_and_reports,parses_mkcalendar_and_mkcol` |
| `caldav_query_multiget_reports` | `caldav` | 9 | `done` | RFC 4791 | `reference/sogo/SoObjects/Appointments/SOGoAppointmentFolder.m` | `crates/davbay-server/src/handlers.rs,crates/davbay-ical/src/calendar.rs` | `e2e_rrule_calendar_query_and_free_busy_query,put_get_delete_with_etag_concurrency_and_reports,parses_calendar_query_and_free_busy_query` |
| `caldav_freebusy_query` | `caldav` | 6 | `done` | RFC 4791 | `reference/sogo/SoObjects/Appointments/SOGoAppointmentFolder.m` | `crates/davbay-ical/src/freebusy.rs,crates/davbay-server/src/handlers.rs` | `computes_free_busy_merges_overlapping_and_skips_transparent,e2e_rrule_calendar_query_and_free_busy_query` |
| `caldav_scheduling_itip` | `caldav` | 9 | `partial` | RFC 6638,RFC 5546 | `reference/sogo/SoObjects/Appointments` | `crates/davbay-server/src/handlers.rs,crates/davbay-store/src/postgres.rs` | `e2e_carddav_and_rfc6638_scheduling,serializes_schedule_response` |
| `vcard_3_4_parser_serializer` | `carddav` | 7 | `done` | RFC 6350,RFC 2426 | `reference/sogo/SoObjects/Contacts/SOGoContactGCSEntry.m` | `crates/davbay-vcard/src/card.rs` | `parses_vcard_3_0_shorthand_params,parses_and_roundtrips_vcard_with_apple_item_groups` |
| `carddav_addressbook_crud` | `carddav` | 6 | `done` | RFC 6352 | `reference/sogo/SoObjects/Contacts/SOGoContactGCSFolder.m` | `crates/davbay-server/src/handlers.rs` | `carddav_mkcol_put_and_addressbook_query,e2e_carddav_and_rfc6638_scheduling` |
| `carddav_query_multiget_reports` | `carddav` | 8 | `done` | RFC 6352 | `reference/sogo/SoObjects/Contacts/SOGoContactGCSFolder.m` | `crates/davbay-server/src/handlers.rs,crates/davbay-vcard/src/filter.rs` | `evaluates_rich_carddav_filters,carddav_mkcol_put_and_addressbook_query,parses_rich_addressbook_query` |
| `postgres_dav_store` | `storage` | 8 | `partial` | - | `reference/sogo/SoObjects/SOGo/SOGoGCSFolder.m` | `crates/davbay-store/src/postgres.rs,crates/davbay-store/migrations/0001_initial.sql` | `initial_migration_sql_contains_core_tables` |
| `dav_auth_basic_bearer` | `auth` | 5 | `partial` | RFC 7617,RFC 6750 | `reference/sogo/SoObjects/SOGo` | `crates/davbay-server/src/auth.rs` | `e2e_discovery_mkcalendar_proppatch_and_auth,propfind_discovery_chain_with_basic_and_bearer_auth` |
