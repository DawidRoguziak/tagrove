// gallery-timeline-hover in the light theme: the pointer resting on the rail at 40% of its
// height, both windows active (timeline-steps.js).
import { GPUI_TIMELINE_HOVER, TAURI_TIMELINE_HOVER } from "../timeline-steps.js";

export default {
  id: "gallery-timeline-light-hover",
  theme: "light",
  seed: "timeline",
  tauri: [...TAURI_TIMELINE_HOVER],
  gpui: [...GPUI_TIMELINE_HOVER]
};
