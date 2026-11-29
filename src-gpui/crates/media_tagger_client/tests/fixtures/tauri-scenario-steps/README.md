# Frozen Tauri steps of the comparison scenarios

The scenario files of the comparison harness (`e2e/compare/scenarios/`) as they stood when the
Tauri application was removed (epic E22), with the `app:control` steps that brought the Tauri
application into each state. The live scenario files (`e2e/gpui/scenarios/`) lost those steps;
the tests of `media_tagger_client::scenario` that checked each GPUI start state against the
Tauri steps read these copies instead, so the start states stay pinned to what the Tauri
application did. `scenarios.js.txt` is the harness module of that time, whose `tauriSteps`
added the steps every scenario shared. Do not edit them.
