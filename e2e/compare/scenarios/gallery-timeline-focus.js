// The timeline seed with the keyboard focus on the rail, reached with Tab: the focus ring around
// the rail and the month label at its marker ("December 2023", centred on the rail's top and cut
// at the top of the gallery). Both windows are active, which a focus ring needs, and the pointer
// is parked between two tile columns (timeline-steps.js).
import { GPUI_TIMELINE_FOCUS, TAURI_TIMELINE_FOCUS } from "../timeline-steps.js";

export default {
  id: "gallery-timeline-focus",
  theme: "dark",
  seed: "timeline",
  tauri: [...TAURI_TIMELINE_FOCUS],
  gpui: [...GPUI_TIMELINE_FOCUS]
};
