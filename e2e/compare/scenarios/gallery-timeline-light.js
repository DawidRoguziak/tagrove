// gallery-timeline in the light theme: the timeline seed in the gallery at rest, both windows
// active and the pointer parked between two tile columns (timeline-steps.js).
import { GPUI_TIMELINE_REST, TAURI_TIMELINE_REST } from "../timeline-steps.js";

export default {
  id: "gallery-timeline-light",
  theme: "light",
  seed: "timeline",
  tauri: [...TAURI_TIMELINE_REST],
  gpui: [...GPUI_TIMELINE_REST]
};
