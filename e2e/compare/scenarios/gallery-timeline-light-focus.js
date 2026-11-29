// gallery-timeline-focus in the light theme: the keyboard focus on the rail, reached with Tab,
// both windows active and the pointer parked between two tile columns (timeline-steps.js).
import { GPUI_TIMELINE_FOCUS, TAURI_TIMELINE_FOCUS } from "../timeline-steps.js";

export default {
  id: "gallery-timeline-light-focus",
  theme: "light",
  seed: "timeline",
  tauri: [...TAURI_TIMELINE_FOCUS],
  gpui: [...GPUI_TIMELINE_FOCUS]
};
