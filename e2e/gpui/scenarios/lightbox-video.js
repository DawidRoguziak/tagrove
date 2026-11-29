// The control seed with the lightbox open on the first MP4 (the sixth tile). The GPUI interface plays
// it as frames of libmpv's software renderer drawn in the window (epic E21, ADR 0057), each with its control bar over the bottom of
// the video. The scenario waits until a frame of the video is drawn (not the poster); a scripted
// lightbox pauses its video on that frame, so that the window's pixels settle. The picture
// depends on the moment of the capture, so a difference on the stage is expected; the rail, the
// panel and the bar are what is stable. The pointer is parked on the action rail's summary, as in lightbox-image.
export default {
  id: "lightbox-video",
  theme: "dark",
  seed: "control",
  gpui: [["wait", "lightbox.video.firstFrame", "true"]]
};
