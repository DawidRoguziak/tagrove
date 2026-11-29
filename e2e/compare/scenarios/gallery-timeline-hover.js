// The timeline seed with the pointer resting on the rail at 40% of its height: the rail's hover
// fill, the month label beside the pointer ("August 2022") and the years beside the ticks. Both
// windows are active: real pointer input on both sides (timeline-steps.js).
import { GPUI_TIMELINE_HOVER, TAURI_TIMELINE_HOVER } from "../timeline-steps.js";

export default {
  id: "gallery-timeline-hover",
  theme: "dark",
  seed: "timeline",
  tauri: [...TAURI_TIMELINE_HOVER],
  gpui: [...GPUI_TIMELINE_HOVER]
};
