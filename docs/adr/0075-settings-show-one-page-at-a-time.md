# 0075: The settings show one page at a time

- Status: Accepted
- Date: 2026-12-05
- Areas: settings, interface, E2E control surface
- Related: [settings operations](../subsystems/settings-operations.md#the-settings-page), [plan settings-pages](../plans/settings-pages/README.md), [ADR 0056](0056-gpui-focus-ring-follows-a-focus-visible-rule-of-its-own.md), [ADR 0063](0063-gpui-e2e-control-surface-facts-locate-and-dialog-answers.md)

## Context

The settings were one long page carried over from the Tauri interface (`SettingsPanel.tsx`, `SettingsNavigation.tsx`): seven sections in one scroller, and a navigation that scrolled to a section and marked the section the scroll position was in. Marking by position needed its own rules (a line 24 px below the scroll margin, About at the end of the page, a click that scrolled nothing, a moved window that is not resized: `NavigationMark`), and "Add first folder" made the page's one animated scroll (`ScrollAnimator`) to bring the scan section into view. The user asked for real pages: a click on the menu shows only the options of that category.

## Options considered

1. **Keep one page and only change the marking.** Leaves the long page the user asked to split. Rejected.
2. **One page per navigation link, the page shown kept by the runtime for the application's lifetime.** Chosen.
3. **The same, and the page stored in `ui-preferences.json`.** Survives a restart, but changes the preference file's format for little gain. Rejected.
4. **Keep each page's scroll position while the settings are open.** The pages are short; a page shown anew starting at its top is easier to predict. Rejected.
5. **Keep the animated first-folder scroll.** The scan section is the first and only section of its page and lies at its top, so there is nothing to scroll to. Rejected; the scroll and its timing are removed.

## Decision

- The navigation's sections (`settings::navigation::SettingsSection`, ids unchanged) are pages. Only the page shown is drawn (`SettingsView`), and the navigation marks that page. A link activated by pointer or keyboard shows its page from its top and moves the focus to the page (focusable, no tab stop); the link of the page shown leaves the page where it is; another page closes an open language list.
- `AppRuntime` keeps the page shown (`settings_page`, `RuntimeInput::ShowSettingsPage`): the settings reopen on it while the application runs; the first opening and "Add first folder" show the scan page. Nothing is stored.
- While another page is shown, the link of a page whose operation runs carries a spinner and the name `settings.page.busy` (`OperationSection::page`, `Settings::page_busy`).
- The settings make no animated scroll: `settings::scroll`, `NavigationMark`, `active_section`, `ScrollMetrics` and the view's bounds observer are removed.
- The E2E control surface keeps its names: `settings-nav:<id>` targets a link, and the snapshot's `settings.section` is the id of the page shown. A scenario opens the settings on its page at once (`Runtime::script_settings`), without a scripted click.

## Consequences

- A step of the window driver or a spec that uses a control of another page must click that page's link first; `locate` refuses a target the last frame did not draw.
- The Tab round of the settings covers the header, the seven links and the page shown, not every section.
- Tests: `settings_window.rs`, `settings_ported.rs`, `settings_data_window.rs` and `settings_render.rs` of the adapter; `runtime/tests.rs`, `settings/status.rs` and `tests/client/settings_core.rs` of the client.
- No schema, preference or profile change.
