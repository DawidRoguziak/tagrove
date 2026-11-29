// The timeline seed (120 plain-colour PNGs in 30 months of three years, five without a date, one
// media group across a month boundary) in the gallery at rest: the month timeline's rail with its
// marker at the top and a tick for each year, beside the position control (the gallery's own bar:
// ADR 0042). The window is active and the pointer is parked between two tile columns (timeline-steps.js).
import { GPUI_TIMELINE_REST } from "../timeline-steps.js";

export default {
  id: "gallery-timeline",
  theme: "dark",
  seed: "timeline",
  gpui: [...GPUI_TIMELINE_REST]
};
