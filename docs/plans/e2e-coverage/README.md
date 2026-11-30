# E2E coverage after the Tauri removal

Status: implemented 2026-11-29 (WP-1 to WP-10); every T-id below has a final status and every named Rust test and spec step was checked to exist. WP-11 gate 2026-11-30: `bun run test:all` green (49/49 steps of 9 specs in the `core` and `video` tiers), two more `test:e2e:gpui` runs green (three in a row), `scale` tier green (6/6, `MEDIATAGGER_E2E_SCALE=1`). Open: the review of the coverage commit and the limits listed in testing.md "Known limitations". Goal: fix the E2E tooling left stale by the cutover (E22) and bring end-to-end coverage at least to the level of the removed Tauri WDIO suite (26 specs, 121 cases, last present in commit `9129d85` under `e2e/specs/`).

Starting point: `bun run test:e2e-tools` (124/124) and `bun run test:e2e:gpui` (6-step smoke) pass. Nothing is broken; what is missing is coverage, plus dead Tauri guard code and stale comments.

## Decisions (user, 2026-11-29)

1. Remove the dead Tauri guards of the window driver (wdio runner detection, the `app:control` lock, ports 4444/4446/4447) with an ADR. The refusal of the Tauri identifiers and the GPUI lock stay.
2. The E2E build may answer file dialogs through a control request, restricted to the session scratch; part of the control-surface ADR. Until it lands, IMPEX-1 and RESTORE-1 stay covered at the client layer.
3. `test:all` runs the `core` tier plus the `video` tier when libmpv is present; `scale` is opt-in.
4. Perf: observational artifacts by default; the PERF-1 200 ms gate only under `MEDIATAGGER_E2E_PERF_STRICT=1`.
5. Port the small skill tooling now (review-changes `collect_scope.py`, gpui-port script fixtures); moving the /audit QA stages to `gpui:control` is a separate effort.

ADR numbers reserved: **0063** control-surface extensions (probe facts, `locate`, file-dialog answers); **0064** removal of the Tauri-era driver guards.

## Mapping of the 121 Tauri cases

Decision: **a** already covered at a lower layer, **b** port to a lower layer, **c** real-window E2E, **d** obsolete. `core/`, `client/`, `gpui/` = `tests/` of `media_tagger_core`, `media_tagger_client`, `media_tagger_gpui`. "spec X" = `e2e/gpui/specs/X.js`.

| T-id | Dec | Target |
|---|---|---|
| SHELL-1 | a | gpui/shell_ported::escape_from_back_returns_the_focus_to_the_settings_button (+ smoke) |
| SHELL-2 | d | no WebView remount; gpui/shell_ported::the_window_is_drawn_and_usable_before_the_startup_scan_answers, client/app_runtime::a_second_runtime_of_the_same_launch_replays_the_startup_scan_on_the_real_core |
| SHELL-3 | c | done: spec startup, step "a restart scans the marked root only and indexes a new video with ffprobe" (rows shown during the scan stay covered by gpui/shell_ported::the_window_is_drawn_and_usable_before_the_startup_scan_answers; the window answers only once the scan is done) |
| GAL-1 | a | gpui/gallery_grid::the_picture_cache_stays_within_its_budget_however_far_the_grid_scrolls, ::a_slot_waits_for_its_page_and_an_evicted_page_is_asked_for_again; gpui/shell_window::models_survive_a_view_switch_and_views_are_made_anew |
| GAL-2 | b | gpui/shell_window::the_gallery_header_and_tiles_fit_every_width_language_and_theme (new: 1440/600/320 × en/pl) |
| GAL-3 | a | client/gallery_selection::keeps_quick_repeated_clicks_immediate_despite_accidental_movement, ::requires_both_a_150_ms_hold_and_five_pixels_of_movement |
| GAL-4, GAL-5 | a | client/gallery_selection::handles_the_first_new_click_after_a_rectangle_without_a_trailing_click |
| GAL-6 | c | spec selection: rectangle, Ctrl-click, Ctrl-drag and Escape mid-drag with the real pointer. **Done**: selection.js, steps 2-6 |
| GAL-7 | d | theme repeat of GAL-6; gpui/scenario_window::the_light_scenario_lays_out_like_the_dark_one |
| GAL-8 | a | gpui/gallery_selection::dragging_near_the_bottom_edge_scrolls_the_gallery_and_the_rectangle_grows_with_it; client/gallery_selection::selects_through_unloaded_rows_during_edge_scrolling; client/selection_core::a_shift_range_is_resolved_to_the_ids_of_the_real_session |
| GAL-9 | a | gpui/gallery_selection::a_click_in_a_gap_keeps_the_selection_and_the_anchor, ::a_rectangle_started_in_the_gap_selects_and_a_press_outside_selection_mode_draws_none |
| GAL-10 | c | spec timeline: End/ArrowUp/Home/PageDown land on real-mtime months (scenario gallery-timeline). **Done**: timeline.js, steps 3-7 |
| GAL-11 | a | gpui/gallery_position::a_timeline_drag_jumps_once_per_frame_and_holds_demand_until_release |
| GAL-12 | a | gpui/gallery_position::keys_after_a_click_move_the_timeline |
| GAL-13 | c | done: spec library-edits, steps "the lightbox favorites and tags a picture", "the lightbox and dock writes survive a restart and are in media.db", "favorites only drops a picture the lightbox un-favorites" |
| GAL-14 | a | gpui/gallery_selection::retry_repeats_a_range_that_could_not_be_read; gpui/gallery_grid::the_error_banner_moves_the_grid_down_by_its_height_and_retry_moves_it_back |
| GAL-15 | a | client/gallery_selection::a_failed_rectangle_read_keeps_the_selection_from_before |
| GAL-16 | a | gpui/gallery_grid::a_short_result_keeps_the_footer_at_the_bottom_of_the_viewport; client/gallery_ported::the_end_state_shows_the_formatted_count, ::the_polish_footer_uses_polish_plurals_and_digit_grouping |
| SRCH-1 | c | done: spec library-edits, step "tags, media kind and favorites filter the real library" |
| SRCH-2 | a | core src/db.rs tests::session_order_filters_exact_tag_count_metatags; client/search_ported::parses_tags_metatags_as_exact_tag_counts |
| SRCH-3 | a | core src/db.rs tests::session_order_filters_group_name_as_exact_case_insensitive_match |
| SRCH-4 | a | gpui/search_ported::suggestions_recover_after_a_failure_by_pointer |
| SRCH-5 | a | gpui/search_ported::suggestions_recover_after_a_failure_by_keyboard |
| SRCH-6, SRCH-7 | b | gpui/lightbox_ported::lightbox_suggestions_recover_after_a_failure_by_pointer / _by_keyboard (new) |
| SRCH-8, SRCH-9 | b | gpui/bulk_dock_ported::dock_suggestions_recover_after_a_failure_by_pointer / _by_keyboard (new) |
| SRCH-10 | a | client/gallery_ported::the_end_state_shows_the_formatted_count; gpui/gallery_grid::an_empty_result_shows_the_empty_state_and_the_next_result_the_grid |
| SRCH-11 | a | gpui/search_ported::ctrl_or_meta_k_focuses_the_field_unless_modified_or_under_a_modal |
| TAG-1 | b | client/tag_list_core::literal_operator_like_tag_names_round_trip_through_the_list_and_search_on_the_real_core (new; tags, tags:3, gn:trip, -holiday, say"hello, path\\photo) |
| TAG-2 | a | gpui/tag_list_window::clicks_choose_tags_and_apply_searches_closes_and_restores_the_focus |
| TAG-3 | a | gpui/tag_list_window::shift_enter_excludes_literal_names_and_apply_searches_for_them |
| TAG-4 | a | gpui/tag_list_window::shift_enter_on_a_tag_excludes_it_and_keeps_its_focus |
| TAG-5..7 | d | JS `__proto__` hazard, no Rust equivalent; paths covered by TAG-2..4 |
| TAG-8 | b | gpui/lightbox_window::a_side_panel_editor_with_many_chips_keeps_its_focused_field_in_view_at_1100_and_600 (new) |
| TAG-9, TAG-11 | d | theme repeats of TAG-8 / TAG-10 |
| TAG-10 | b | gpui/bulk_dock_window::a_dock_editor_with_many_chips_keeps_its_focused_field_in_view_at_1100_and_600 (new) |
| TAG-12 | c | done: spec library-edits, step "the lightbox and dock writes survive a restart and are in media.db" |
| TAG-13 | a | client/bulk_core::the_dock_writes_tags_favorites_and_groups_on_the_real_core |
| BULK-1 | c | done: spec library-edits, step "the dock tags two Ctrl-clicked tiles and a search finds exactly them" |
| BULK-2 | c | spec groups: group key, inline keyboard reorder, apply, order persisted; clearing the key removes the group. **Done**: groups.js, steps 2-5 |
| BULK-3 | a | core/backend_integration::one_million_select_all_tag_and_favorite, ::spec_resolves_ranges_exclusions_and_inclusions_for_every_mutation; client/bulk_ported::adds_a_tag_and_toggles_favorites_through_one_spec_write_each_without_loading_summaries |
| BULK-4 | a | client src/backend/core_tests.rs::get_asset_summaries_by_ids_skips_unknown_ids_and_limits_the_batch; client/bulk_ported::preserves_a_typed_group_key_while_offscreen_metadata_arrives |
| BULK-5 | a | gpui/bulk_dock_ported::a_tile_moved_by_a_key_in_the_larger_view_stays_drawn_and_in_view; client/bulk_ported::keeps_modal_changes_local_and_discards_them_on_cancel, ::saves_the_exact_modal_draft_and_blocks_duplicates_and_dismissal_while_saving |
| BULK-6 | a | client/bulk_ported::sorts_inline_and_applies_the_changed_order_with_the_group; gpui/bulk_dock_window::a_group_key_shows_the_inline_board_and_a_grip_moves_its_tile_with_the_arrow_keys |
| LB-1, LB-8 | b | gpui/lightbox_window::the_panels_stay_inside_the_window_for_every_size_language_and_odd_picture (new; 1440/1000/600/320, tall/wide pictures, long tags, en/pl) |
| LB-2 | a | gpui/lightbox_window::a_narrow_window_has_a_drawer_that_escape_closes_before_the_lightbox; gpui/lightbox_ported::uses_a_closed_narrow_drawer_consumes_escape_and_restores_keyboard_focus |
| LB-3 | c | done: spec library-edits, step "a favorited, tagged and grouped picture is deleted with the typed word" (scratch only) |
| LB-4 | a | gpui/gallery_selection::a_long_press_opens_the_tile_and_leaves_the_selection_alone |
| LB-5 | a | gpui/gallery_position::a_press_under_the_rail_s_layer_reaches_the_tile |
| LB-6 | b | gpui/lightbox_ported::a_pointer_resting_on_the_action_row_keeps_it_shown_and_leaving_lets_it_fade (new) |
| LB-7 | a | client/lightbox_ported::hides_after_three_seconds_and_only_movement_restarts_the_timer, ::does_not_hold_controls_visible_for_focus_alone; gpui/lightbox_window::a_touch_keeps_the_controls_shown_and_a_mouse_press_lets_them_fade |
| LB-9 | a | gpui/lightbox_ported::keeps_input_arrows_and_suggestion_escape_inside_the_editor; gpui/overlays::a_dialog_takes_the_focus_traps_tab_and_restores_its_trigger |
| LB-10 | a | client/lightbox_ported::explicitly_retries_a_page_poisoned_by_adjacent_prefetch_and_keeps_cached_previous_usable, ::wraps_and_rolls_back_failed_navigation_so_the_next_key_retries |
| LB-11 | a | gpui/lightbox_ported::ignores_the_decode_of_a_detached_source; client/lightbox_viewer_ported::ignores_a_detached_image_load_of_another_asset |
| LB-12 | a | client/lightbox_ported::resolves_a_selected_item_beyond_page_one_after_query_reorder |
| LB-13 | a | gpui/gallery_grid::a_tile_shows_its_picture_once_decoded_and_videos_and_gifs_a_chip; gpui/lightbox_ported::renders_the_reference_hierarchy_and_keeps_info_collapsed_initially |
| LB-14 | b | gpui/lightbox_window::a_narrow_drawer_with_the_delete_confirmation_closes_layer_by_layer_at_600_and_320 (new) |
| LB-15 | d | theme repeat of LB-14 |
| VID-1 | d | no native overlay (ADR 0057); gpui/video_window::fullscreen_hides_the_panels_and_ends_with_escape_navigation_and_close |
| VID-2 | c | done: spec video, step "VID-2: pause, seek, mute, volume, speed and fullscreen keep the session; the next video keeps the settings" |
| VID-3 | c | done: spec video, step "VID-3: probes and inputs stay answered while a sixty-second video with audio plays" |
| VID-4 | c | done: spec video, step "VID-4: rapid previous and next between the MP4s settle on the last target" (the GIF decode in "ANIM-1") |
| VID-5..7 | d | no WebView/GTK focus split or widgets; gpui/video_ported::escape_closes_the_speed_menu_then_fullscreen_then_the_lightbox, gpui/video_window::the_bar_s_buttons_send_their_controls |
| VID-8, 14, 15 | a | gpui/video_window::the_speed_menu_closes_with_escape_or_a_press_beside_it_and_sets_the_rate |
| VID-9 | a | gpui/video_ported::escape_closes_the_speed_menu_then_fullscreen_then_the_lightbox |
| VID-10, 11 | a | gpui/video_ported::routes_escape_through_confirmation_drawer_and_lightbox_in_a_narrow_window; client/lightbox_video_ported::keeps_a_pending_deletion_locked_against_escape |
| VID-12 | a | gpui/lightbox_ported::a_press_on_a_faded_floating_button_shows_it_without_clicking_it |
| VID-13 | a | gpui/video_window::fullscreen_hides_the_panels_and_ends_with_escape_navigation_and_close |
| VID-16 | d | no native bounds; client/lightbox_video_ported::stale_sessions_do_not_change_the_current_one |
| VID-17 | c | done: spec video, step "VID-17: a corrupt MP4 shows the error, and once restored Retry plays it" |
| VID-18 | c | done: spec scale, step "VID-18: thirty rate changes and reopenings keep the video's frames advancing" (results vid-18.json) |
| VID-19 | a | gpui/video_ported::restores_the_window_when_navigating_from_a_fullscreen_video_to_an_image |
| VID-20 | a | gpui/large_pictures::a_truncated_or_corrupt_file_gives_no_picture; gpui/lightbox_ported::resets_media_failure_on_a_b_a; gpui/animation_window::a_gif_that_cannot_play_shows_its_first_frame_or_the_media_error |
| ANIM-1 | c | done: spec video, step "ANIM-1: the GIF tile and the lightbox's GIF advance their frames" |
| ANIM-2, 3, 6 | d | no CSS fades/transitions; gpui/gallery_grid::a_tile_shows_its_picture_once_decoded_and_videos_and_gifs_a_chip |
| ANIM-4 | a | gpui/overlays::a_dialog_fades_its_opacity_in_and_out, ::reduced_motion_opens_and_closes_at_once; gpui/lightbox_ported::closes_immediately_under_reduced_motion |
| ANIM-5 | a | gpui/controls::the_highlight_is_drawn_on_the_next_frame_and_follows_a_key, ::segmented_groups_are_one_tab_stop_each_and_arrows_select |
| SCAN-1 | c | spec settings-ops: removing a root confirms, empties the library, keeps the files. **Done**: settings-ops.js step 1 |
| SCAN-2 | a | gpui/settings_ported::a_running_operation_disables_the_sections_actions; client/settings_core::a_second_operation_is_refused_in_the_same_turn |
| SCAN-3 | c | done: spec startup, steps "both roots are indexed and only root-a scans at start-up", "a restart scans the marked root only …", "Rescan all indexes the root that is not scanned at start-up", "the start-up switch is kept and a root switched off is not scanned on restart", "media.db holds what the scans indexed" |
| THUMB-1 | a | core/thumbnail_clear::rescan_then_clear_all_removes_obsolete_and_current_files_and_regenerates |
| LANG-1 | a | gpui/shell_ported::appearance_changes_are_live_and_survive_escape_and_reopening; client/app_runtime::every_language_is_live_and_stored |
| LANG-2, 3, 5, 6 | b | gpui/settings_window::the_appearance_and_language_cards_fit_1440_and_600_in_english_and_polish, ::the_appearance_and_language_cards_fit_the_minimum_width_in_english_and_polish (new; 320 px is below the 1000 px window minimum) |
| LANG-4 | c | done: spec appearance, steps "the light theme and Polish are chosen in the settings", "the theme and the language survive a restart" |
| LANG-7 | a | gpui/bulk_dock_window::the_dock_is_a_chip_until_something_is_selected_and_its_counter_clears |
| MAINT-1 | a | gpui/settings_window::clear_library_asks_first_and_no_closes_the_question |
| MAINT-2 | c | spec settings-ops: clear library with the typed word empties the library, files stay (the confirmation is Yes/No, no typed word). **Done**: settings-ops.js step 2 |
| IMPEX-1 | a→c | client/settings_data::a_csv_export_imports_back_into_the_library_it_came_from; real window once file-dialog answers land (decision 2). **Done**: settings-ops.js step 3 |
| RESTORE-1 | a→c | client/settings_data::a_backup_restores_the_library_it_was_made_of; real window once file-dialog answers land. **Done**: settings-ops.js step 4 |
| DUP-1 | c | spec settings-ops: duplicates resolver rename and delete; cancel changes nothing, confirm changes the disk. **Done**: settings-ops.js step 5 |
| DUP-2 | d | theme/width repeat; gpui/settings_data_window::a_group_of_many_files_is_drawn_a_few_rows_at_a_time |
| ABOUT-1 | b | client src/settings/about.rs::the_legal_texts_are_the_bundled_license_and_privacy_files (new) |
| ABOUT-2 | a | gpui src/opener.rs::the_system_opener_takes_https_addresses_only; about::the_links_of_the_about_section_are_https_addresses |
| ABOUT-3 | a | gpui/settings_ported::a_link_that_cannot_be_opened_shows_its_address_to_copy |
| ABOUT-4 | c | done: spec appearance, steps "the theme and the language survive a restart", "each settings confirmation opens and Escape closes it" |
| ABOUT-5 | a | gpui/fonts::every_weight_is_drawn_by_a_face_of_its_own_without_system_fonts; gpui/settings_window::the_theme_cards_are_one_tab_stop_driven_by_the_arrows |
| ABOUT-6 | b | client theme tests::every_text_token_meets_4_5_to_1_on_its_surfaces_in_both_themes (new) |
| ABOUT-7 | d | size/theme repeat of ABOUT-4..6 |
| PERF-1 | c | done: spec scale, step "PERF-1: a Shift-click of 10,000 positions deep in the library" (perf-1.json; 200 ms gate under `MEDIATAGGER_E2E_PERF_STRICT=1`) |
| PERF-2 | a | gpui/gallery_selection::ctrl_a_selects_a_million_results_without_reading_their_ids |
| PERF-3 | a | gpui/gallery_grid::a_refresh_keeps_a_deep_viewports_tiles_until_its_pages_are_back |
| PERF-4 | c | done: spec scale, step "PERF-4: previews on the first visit of a route and on the revisit of the same route" (perf-4.json, frame log statistics) |
| PERF-5 | a | core/grid_baseline::mutation_latency_and_rebuilds_during_scan_baseline; core/backend_runtime::user_write_is_not_starved_by_back_to_back_background_transactions |
| PERF-6 | c | done: spec scale, step "PERF-6: flings over warm previews settle, with the frame gaps of the frame log" (perf-6.json; release, --frame-log) |
| PERF-7 | c | done: spec scale, step "PERF-7: the viewport's previews after a start and after deep jumps into an empty cache" (perf-7.json) |

Counts: a 60, b 18, c 25 (+2 after decision 2), d 18.

## Driver, probe and control surface (ADR 0063)

1. **Snapshot facts** (additive, protocol stays v1; each changes `probe.rs`, `a_snapshot_has_the_documented_members` and the State probe table in testing.md together): `lightbox.asset {tags[], favorite, group {key, order}|null}`, `lightbox.panel {open, drawer}`, `lightbox.zoom {factor, panX, panY}`, `lightbox.confirm {open, typedOk}`, `lightbox.video.speedMenu`; `search.kind`, `search.applied`; `dock {tab, tagDraft, groupKey, board [fileName]}`, `selection.rectangle`; `notices [{source, level, key}]` (i18n keys); `operation {name, running, processed, total, summaryKey, errorKey}|null`; `settings.roots [{name, autoScan}]` (names relative to the media folder); `dialogs` extended with missing-source, recovery, order-modal, delete-asset, restore-confirm.
2. **`locate <name>`**: an E2E-only registry `control::hooks::target(name, bounds)` recorded in prepaint for an allowlist (`tile:<index>`, `search-field`, `settings-button`, `bulk-toggle`, `theme-card:<id>`, `language-field`, `settings-nav:<section>`, `button:<i18n-key>`, `timeline-rail`); the driver adds `click @name` and `drag @a @b`. Rejected: GPUI test-support in the E2E binary (changes the shipped path).
3. **File-dialog answers**: an E2E-only request that queues the answer of the next folder/file picker; paths must resolve inside the session scratch.
4. **Disk and DB from Node** (`e2e/gpui/session-files.js`): `readDb(manifest)` opens `media.db` read-only only after `stop` or before `restart`; `mediaPath(manifest, rel)` refuses paths outside the session scratch. Every corruption/copy/mtime change goes through it.

## Suite structure

- `e2e/gpui/specs/<name>.js` export `{name, tier, scenario, steps[]}`: smoke, library-edits, groups, selection, timeline, settings-ops, startup, appearance, video, scale.
- `gpui-e2e.js` is the runner: one controller session, `scenario <id>` between specs, `restart` for persistence; evidence per failed step; continues after a failure but exits non-zero.
- CLI `test:e2e:gpui [--tier core|video|scale|all] [--spec <name>] [--list]`. Default `core` (target under 3 min) plus `video` when libmpv is found (a skip is printed, never silent). `scale` needs `MEDIATAGGER_E2E_SCALE=1` and writes `artifacts/gpui-e2e/scale/<ts>/*.json`.
- Seeds: `startup-roots` (two roots, one auto-scan), `broken` (corrupt PNG, an MP4 to corrupt), a `large:<n>` generator for the scale tier. A new scenario lives in `e2e/gpui/scenarios/<id>.js`, the client `SCENARIOS` and `e2e/gpui/scenarios.json`.

## Work packages

| WP | Content | Model | Depends |
|---|---|---|---|
| WP-1+2 | Stale comments/docs; remove dead Tauri driver guards + ADR 0064 | Sonnet | – |
| WP-3a | Probe facts + file-dialog answers + ADR 0063 | Opus | – |
| WP-3b | `locate` + driver `@name` | Opus | 3a |
| WP-4 | Runner, tiers, specs/, session-files.js, smoke moved | Opus | – |
| WP-5 | Seeds and scenarios | Sonnet (Opus review) | 4 |
| WP-6a | b ports in client: TAG-1, ABOUT-1, ABOUT-6 | Sonnet | – |
| WP-6b | b ports in window tests: GAL-2, LB-1/8/14, LB-6, SRCH-6..9, TAG-8/10, LANG-2/3/5/6 | Sonnet (Opus for LB-6) | – |
| WP-7 | core-tier specs (19 cases + IMPEX/RESTORE) | Sonnet + Opus | 3a, 3b, 4, 5 |
| WP-8 | video tier: VID-2/3/4/17, ANIM-1 | Opus | 3a, 4, 5 |
| WP-9 | scale tier: VID-18, PERF-1/4/6/7 | Opus | 4, 5 |
| WP-10 | testing.md matrix, known limitations, coverage ledger, verify-mediatagger recipes | Sonnet | 6–9 |
| WP-11 | review per WP, final `bun run test:all` | Opus | each |
| WP-12 | review-changes `collect_scope.py`, gpui-port script fixtures | Sonnet | – |

Display-bound runs (`gpui:control`, `test:e2e:gpui`) stay serial on `artifacts/gpui-control/active.lock`. Flake bar for WP-7..9: three green runs in a row.
