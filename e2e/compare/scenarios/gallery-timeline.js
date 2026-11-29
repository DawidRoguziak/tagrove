// The timeline seed (120 plain-colour PNGs in 30 months of three years, five without a date, one
// media group across a month boundary) in the gallery at rest: the month timeline's rail with its
// marker at the top and a tick for each year, beside the position control (WebKit's overlay
// scrollbar in the Tauri window, the gallery's own bar in the GPUI window: ADR 0042). Both windows
// are active and the pointer is parked between two tile columns (timeline-steps.js).
import { GPUI_TIMELINE_REST, TAURI_TIMELINE_REST } from "../timeline-steps.js";

export default {
  id: "gallery-timeline",
  theme: "dark",
  seed: "timeline",
  tauri: [...TAURI_TIMELINE_REST],
  gpui: [...GPUI_TIMELINE_REST]
};
