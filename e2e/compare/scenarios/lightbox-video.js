// The control seed with the lightbox open on the first MP4 (the sixth tile). Both interfaces play
// it: the Tauri interface on its native surface, the GPUI interface as frames of libmpv's software
// renderer drawn in the window (epic E21, ADR 0057), each with its control bar over the bottom of
// the video. The GPUI side waits until a frame of the video is drawn (not the poster); a scripted
// lightbox pauses its video on that frame, so that the window's pixels settle. The picture
// depends on the moment of the capture, and MP4 pixels captured from Xvfb in the Tauri window are
// unreliable, so a difference on the stage is expected; the rail, the panel and the bar are what
// is compared. The pointer is parked on the action rail's summary, as in lightbox-image.
export default {
  id: "lightbox-video",
  theme: "dark",
  seed: "control",
  tauri: [
    ["click", 'button[data-asset-index="5"]'],
    ["wait", '[data-lightbox-media-stage="video"]'],
    ["wait", "#lightbox-tag-draft-input:not([disabled])"],
    ["click", ".lightbox-media-summary"]
  ],
  gpui: [["wait", "lightbox.video.firstFrame", "true"]]
};
