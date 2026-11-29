// The control seed with the lightbox open on the GIF (the first tile). Both interfaces animate it
// (the GPUI one since epic E20, ADR 0058); a GPUI scenario holds its animations on their first
// frame so that its window comes to rest, and the Tauri capture shows whatever frame its GIF had,
// so the comparison leaves the media stage out. The pointer is parked on the action rail's
// summary, as in lightbox-image.
export default {
  id: "lightbox-gif",
  theme: "dark",
  seed: "control",
  tauri: [
    ["click", 'button[data-asset-index="0"]'],
    ["wait", '[data-testid="lightbox-image"]'],
    ["wait", "#lightbox-tag-draft-input:not([disabled])"],
    ["click", ".lightbox-media-summary"]
  ]
};
