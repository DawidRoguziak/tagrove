//! Animated pictures (GIF, animated WebP, APNG) without a GUI (epic E20, ADR 0058):
//! the rules of their timing, the one clock of every animation of a window and the
//! budget of their decoded frames.
//!
//! The Solid interface hands an animated picture to an `<img>` and WebKitGTK plays it:
//! it reads the file as a stream, decodes frames as it goes, keeps a few and decodes
//! the rest again in the next loop. The GPUI adapter does that itself
//! (`media_tagger_gpui::media::animation`, `media_tagger_gpui::animations`); what it decides
//! without a decoder is here:
//!
//! - [`frame_delay`] and [`Plays`]: WebKitGTK's rules for a frame's delay (one below
//!   11 ms counts as 100 ms) and for the loop count a file declares (`NETSCAPE2.0`,
//!   `acTL`, `ANIM`), read from the bytes by [`gif_plays`], [`apng_plays`] and
//!   [`webp_plays`]; [`is_animated`] tells an animated WebP or PNG by its header.
//! - [`Schedule`]: the clock of every animation of a window (plan decision D4: the
//!   time comes in, the frames to show come out). One deadline wakes the window for
//!   all of them, frames that fall due together are shown in one window frame, and a
//!   frame whose decode came too late is skipped: the clock never slows down.
//! - [`FrameBudget`]: the bytes of decoded frames of every animation together, with
//!   the frames of animations that do not play kept in least-recently-used order
//!   until another animation needs the room; and [`CycleChoice`], whether one
//!   animation keeps its whole cycle or streams it with a few frames ahead.

use std::{collections::HashMap, time::Duration};

/// The delays below this one are not taken as they are (WebKitGTK,
/// `ImageFrame`/`BitmapImageSource`: "many annoying ads specify a 0 duration").
pub const SHORTEST_DELAY: Duration = Duration::from_millis(11);
/// What such a delay counts as.
pub const SHORT_DELAY: Duration = Duration::from_millis(100);

/// The delay of a frame as it is played: `declared` milliseconds, or [`SHORT_DELAY`]
/// when that is below [`SHORTEST_DELAY`].
pub fn frame_delay(declared: Duration) -> Duration {
    if declared < SHORTEST_DELAY {
        SHORT_DELAY
    } else {
        declared
    }
}

/// The delay of a frame from the fraction of milliseconds a decoder gives
/// (`image::Delay::numer_denom_ms`), with [`frame_delay`]'s rule.
pub fn frame_delay_ms(numerator: u32, denominator: u32) -> Duration {
    let declared = if denominator == 0 {
        Duration::ZERO
    } else {
        Duration::from_nanos(u64::from(numerator) * 1_000_000 / u64::from(denominator))
    };
    frame_delay(declared)
}

/// How many times an animation is played through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plays {
    Forever,
    /// This many times in all (at least once); the last frame stays after the last.
    Times(u32),
}

impl Plays {
    fn total(self) -> Option<u64> {
        match self {
            Self::Forever => None,
            Self::Times(times) => Some(u64::from(times.max(1))),
        }
    }
}

fn le16(bytes: &[u8], at: usize) -> Option<u32> {
    let pair = bytes.get(at..at.checked_add(2)?)?;
    Some(u32::from(u16::from_le_bytes([pair[0], pair[1]])))
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    let quad = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([quad[0], quad[1], quad[2], quad[3]]))
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let quad = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([quad[0], quad[1], quad[2], quad[3]]))
}

/// The size of a GIF colour table from the packed byte that announces it.
fn gif_color_table_len(packed: u8) -> usize {
    if packed & 0x80 == 0 {
        0
    } else {
        3 << ((packed & 0x07) + 1)
    }
}

/// The plays of a GIF as WebKitGTK reads them: the loop count of its
/// `NETSCAPE2.0` (or `ANIMEXTS1.0`) extension counts the repetitions after the first
/// play, 0 is forever, and a GIF without one plays once. Only the extensions before
/// the first picture are read, where every encoder writes the loop count.
pub fn gif_plays(bytes: &[u8]) -> Plays {
    gif_loop_count(bytes).map_or(Plays::Times(1), |count| match count {
        0 => Plays::Forever,
        count => Plays::Times(count.saturating_add(1)),
    })
}

fn gif_loop_count(bytes: &[u8]) -> Option<u32> {
    if !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return None;
    }
    let mut at = 13 + gif_color_table_len(*bytes.get(10)?);
    loop {
        match *bytes.get(at)? {
            // An extension: its label and its sub-blocks.
            0x21 => {
                let label = *bytes.get(at + 1)?;
                let mut block = at + 2;
                let first = block;
                loop {
                    let length = usize::from(*bytes.get(block)?);
                    if length == 0 {
                        block += 1;
                        break;
                    }
                    block = block.checked_add(1 + length)?;
                }
                if label == 0xff {
                    let identifier = bytes.get(first + 1..first + 12)?;
                    let netscape = identifier == b"NETSCAPE2.0" || identifier == b"ANIMEXTS1.0";
                    // The data sub-block: its length 3, the id 1 and the count.
                    let data = first + 12;
                    if netscape && *bytes.get(data)? == 3 && *bytes.get(data + 1)? == 1 {
                        return le16(bytes, data + 2);
                    }
                }
                at = block;
            }
            // The first picture or the trailer: no loop count before it.
            _ => return None,
        }
    }
}

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The `acTL` chunk of a PNG before its first `IDAT`: frames and plays.
fn apng_control(bytes: &[u8]) -> Option<(u32, u32)> {
    if !bytes.starts_with(PNG_SIGNATURE) {
        return None;
    }
    let mut at = PNG_SIGNATURE.len();
    loop {
        let length = usize::try_from(be32(bytes, at)?).ok()?;
        let name = bytes.get(at + 4..at + 8)?;
        match name {
            b"acTL" => return Some((be32(bytes, at + 8)?, be32(bytes, at + 12)?)),
            b"IDAT" | b"IEND" => return None,
            _ => at = at.checked_add(12)?.checked_add(length)?,
        }
    }
}

/// The plays of an APNG: `num_plays` of its `acTL` chunk, 0 forever. A PNG without the
/// chunk plays once.
pub fn apng_plays(bytes: &[u8]) -> Plays {
    match apng_control(bytes) {
        Some((_, 0)) => Plays::Forever,
        Some((_, plays)) => Plays::Times(plays),
        None => Plays::Times(1),
    }
}

/// The `ANIM` chunk of a WebP: its loop count.
fn webp_anim(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    let mut at = 12;
    loop {
        let name = bytes.get(at..at + 4)?;
        let size = usize::try_from(le32(bytes, at + 4)?).ok()?;
        if name == b"ANIM" {
            // The background colour, then the loop count.
            return le16(bytes, at + 12);
        }
        if name == b"ANMF" {
            return None;
        }
        at = at.checked_add(8 + size + (size & 1))?;
    }
}

/// The plays of an animated WebP: the loop count of its `ANIM` chunk, 0 forever.
pub fn webp_plays(bytes: &[u8]) -> Plays {
    match webp_anim(bytes) {
        Some(0) => Plays::Forever,
        Some(count) => Plays::Times(count),
        None => Plays::Times(1),
    }
}

/// Whether the first bytes of a file (its head) declare an animation: an `ANIM` chunk
/// of a WebP (or its VP8X animation flag), an `acTL` chunk of a PNG with more than one
/// frame. A GIF is not told by its head (its frames come after the first picture);
/// its kind says it may be one, and its decoder finds out.
pub fn is_animated(head: &[u8]) -> bool {
    if head.starts_with(PNG_SIGNATURE) {
        return apng_control(head).is_some_and(|(frames, _)| frames > 1);
    }
    if head.len() >= 21 && &head[0..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        // The VP8X header's flags: bit 1 is the animation.
        return (&head[12..16] == b"VP8X" && head[20] & 0x02 != 0) || webp_anim(head).is_some();
    }
    false
}

/// One animation of the window, as the [`Schedule`] and the [`FrameBudget`] name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AnimationId(pub u64);

/// Frames that fall due this close after the deadline that woke the clock are shown
/// in the same window frame: half a frame of a 60 Hz display.
pub const MERGE_WINDOW: Duration = Duration::from_millis(8);

/// A clock that is this late (a window that drew nothing for a while) does not
/// catch up frame by frame: it goes on from the frame that is due, as an animation
/// that was paused does.
pub const MAX_CATCH_UP: Duration = Duration::from_secs(1);

/// How many frames past the one shown a streamed animation keeps decoded.
pub const FRAMES_AHEAD: u64 = 2;

/// A frame the clock moved an animation to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub id: AnimationId,
    /// The frame within one play, from 0.
    pub frame: usize,
}

/// The clock of one animation. Frames are counted in a sequence over every play
/// (the first frame of the second play of a three-frame animation is 3), which is
/// the order a streaming decoder delivers them in.
#[derive(Debug, Clone)]
struct Track {
    plays: Plays,
    /// The delays of the frames of one play, as far as they were decoded.
    delays: Vec<Duration>,
    /// The frames of one play, once the decoder reached its end.
    count: Option<usize>,
    /// Frames of the sequence that are decoded: `0..available`.
    available: u64,
    /// The frame shown, in the sequence.
    shown: Option<u64>,
    /// The frame the clock waits for and when it is due.
    next: u64,
    next_at: Duration,
    /// Paused: how long the shown frame still had to stay.
    paused: Option<Duration>,
    finished: bool,
}

impl Track {
    fn new(plays: Plays, now: Duration) -> Self {
        Self {
            plays,
            delays: Vec::new(),
            count: None,
            available: 0,
            shown: None,
            next: 0,
            next_at: now,
            paused: None,
            finished: false,
        }
    }

    fn index(&self, sequence: u64) -> usize {
        match self.count {
            Some(count) if count > 0 => (sequence % count as u64) as usize,
            _ => sequence as usize,
        }
    }

    fn delay(&self, sequence: u64) -> Option<Duration> {
        self.delays.get(self.index(sequence)).copied()
    }

    /// The last frame of the last play.
    fn is_last(&self, sequence: u64) -> bool {
        match (self.count, self.plays.total()) {
            (Some(count), Some(total)) => sequence + 1 >= count as u64 * total,
            _ => false,
        }
    }

    fn ready(&self) -> bool {
        !self.finished && self.paused.is_none() && self.next < self.available
    }

    /// Moves the clock to `now`; frames due up to `horizon` (at most
    /// [`MERGE_WINDOW`] later) show now.
    fn advance(&mut self, now: Duration, horizon: Duration) -> Option<usize> {
        let mut changed = None;
        while self.ready() {
            if self.shown.is_none() {
                // The first frame starts the clock whenever it arrives.
                self.next_at = self.next_at.max(now);
            } else if now.saturating_sub(self.next_at) > MAX_CATCH_UP {
                self.next_at = now;
            }
            if self.next_at > horizon {
                break;
            }
            let Some(delay) = self.delay(self.next) else {
                break;
            };
            let last = self.is_last(self.next);
            // A frame whose time has passed while it was decoded is skipped for the
            // one after it, unless nothing is shown yet, it is the one that stays, or
            // the one after it is not decoded yet: a decode slower than the delays
            // then shows every frame it brings, at its own pace, and never leaves the
            // clock waiting on a frame that has no successor to skip to.
            if self.shown.is_some()
                && !last
                && self.next + 1 < self.available
                && self.next_at + delay <= horizon
            {
                self.next_at += delay;
                self.next += 1;
                continue;
            }
            self.shown = Some(self.next);
            changed = Some(self.index(self.next));
            if last {
                self.finished = true;
                break;
            }
            self.next += 1;
            self.next_at += delay;
        }
        changed
    }
}

/// The clock of every animation of a window.
#[derive(Debug, Clone, Default)]
pub struct Schedule {
    tracks: HashMap<AnimationId, Track>,
    /// Every animation stays on its first frame ([`Schedule::set_still`]).
    still: bool,
}

impl Schedule {
    pub fn new() -> Self {
        Self::default()
    }

    /// Keeps every animation on its first frame (`true`), or lets them play. A
    /// comparison scenario of the E2E profile starts still, so that the window's
    /// pixels come to rest for its capture, as a scripted video pauses on its first
    /// frame.
    pub fn set_still(&mut self, still: bool) {
        self.still = still;
    }

    pub fn is_still(&self) -> bool {
        self.still
    }

    /// Starts `id` at its first frame, which shows as soon as it is decoded.
    pub fn add(&mut self, id: AnimationId, plays: Plays, now: Duration) {
        self.tracks.insert(id, Track::new(plays, now));
    }

    pub fn remove(&mut self, id: AnimationId) {
        self.tracks.remove(&id);
    }

    pub fn contains(&self, id: AnimationId) -> bool {
        self.tracks.contains_key(&id)
    }

    /// How many animations the clock knows.
    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    /// The decoder of `id` delivered the next frame of its first play, with the delay
    /// its file declares (already through [`frame_delay`]).
    pub fn push_frame(&mut self, id: AnimationId, delay: Duration) {
        if let Some(track) = self.tracks.get_mut(&id) {
            if track.count.is_none() {
                track.delays.push(delay);
            }
            track.available += 1;
        }
    }

    /// The decoder of `id` delivered the next frame of a later play (a streamed
    /// animation reads its file again for every play).
    pub fn push_repeat(&mut self, id: AnimationId) {
        if let Some(track) = self.tracks.get_mut(&id) {
            track.available += 1;
        }
    }

    /// The decoder of `id` reached the end of its first play: the frames it
    /// delivered are all there are. Returns their number.
    pub fn end_of_play(&mut self, id: AnimationId) -> usize {
        match self.tracks.get_mut(&id) {
            Some(track) => {
                let count = track.delays.len();
                track.count = Some(count);
                // The clock may already show the last frame of the last play, shown
                // before its number was known: it stays, and no frame of a play past
                // the last follows it.
                if let (Some(total), Some(shown)) = (track.plays.total(), track.shown) {
                    if shown + 1 >= count as u64 * total {
                        track.finished = true;
                    }
                }
                count
            }
            None => 0,
        }
    }

    /// Every frame of `id` is held: each play shows them without a decode.
    pub fn hold_cycle(&mut self, id: AnimationId) {
        if let Some(track) = self.tracks.get_mut(&id) {
            track.available = u64::MAX;
        }
    }

    /// The frames of `id` past those decoded so far were dropped (its cycle was
    /// given back to the budget): it streams them from `from` on.
    pub fn drop_cycle(&mut self, id: AnimationId, available: u64) {
        if let Some(track) = self.tracks.get_mut(&id) {
            track.available = available;
        }
    }

    /// Stops the clock of `id` where it is.
    pub fn pause(&mut self, id: AnimationId, now: Duration) {
        if let Some(track) = self.tracks.get_mut(&id) {
            if track.paused.is_none() {
                track.paused = Some(track.next_at.saturating_sub(now));
            }
        }
    }

    /// Starts the clock of `id` again: the shown frame stays for what it had left.
    pub fn resume(&mut self, id: AnimationId, now: Duration) {
        if let Some(track) = self.tracks.get_mut(&id) {
            if let Some(left) = track.paused.take() {
                track.next_at = now + left;
            }
        }
    }

    pub fn is_paused(&self, id: AnimationId) -> bool {
        self.tracks
            .get(&id)
            .is_some_and(|track| track.paused.is_some())
    }

    /// Moves every animation whose next frame is due at `now` (or within
    /// [`MERGE_WINDOW`] after it) to the frame it should show, skipping those whose
    /// time passed while they were decoded. What changed is what the window draws
    /// anew; nothing changed, nothing to draw.
    pub fn advance(&mut self, now: Duration) -> Vec<Change> {
        let horizon = now + MERGE_WINDOW;
        let still = self.still;
        let mut changes: Vec<Change> = self
            .tracks
            .iter_mut()
            .filter(|(_, track)| !still || track.shown.is_none())
            .filter_map(|(id, track)| {
                track
                    .advance(now, horizon)
                    .map(|frame| Change { id: *id, frame })
            })
            .collect();
        changes.sort_by_key(|change| change.id);
        changes
    }

    /// When the clock has to look again: the earliest frame that is decoded and not
    /// shown yet. `None`: every animation waits for a decode, is paused or is over.
    pub fn next_wake(&self, now: Duration) -> Option<Duration> {
        self.tracks
            .values()
            .filter(|track| track.ready() && !(self.still && track.shown.is_some()))
            .map(|track| {
                if track.shown.is_none() {
                    now
                } else {
                    track.next_at.max(now)
                }
            })
            .min()
    }

    /// The frame `id` shows, within one play.
    pub fn frame(&self, id: AnimationId) -> Option<usize> {
        let track = self.tracks.get(&id)?;
        track.shown.map(|shown| track.index(shown))
    }

    /// The frame `id` shows, in the sequence over every play.
    pub fn shown(&self, id: AnimationId) -> Option<u64> {
        self.tracks.get(&id)?.shown
    }

    /// Frames of the sequence before this one are not shown any more.
    pub fn keep_from(&self, id: AnimationId) -> u64 {
        self.tracks
            .get(&id)
            .map_or(0, |track| track.shown.unwrap_or(0).min(track.next))
    }

    /// Whether the decoder of `id` is to deliver another frame: the animation goes
    /// on, and fewer than [`FRAMES_AHEAD`] frames past the one it waits for are
    /// decoded. (A whole cycle is decoded by its own rule, [`CycleChoice`].)
    pub fn wants_frame(&self, id: AnimationId) -> bool {
        self.tracks.get(&id).is_some_and(|track| {
            if track.finished || track.available == u64::MAX || (self.still && track.available > 0)
            {
                return false;
            }
            let wanted = track.available < track.next.saturating_add(FRAMES_AHEAD);
            let within = match (track.count, track.plays.total()) {
                (Some(count), Some(total)) => track.available < count as u64 * total,
                _ => true,
            };
            wanted && within
        })
    }

    /// Whether `id` shows its last frame for good.
    pub fn is_finished(&self, id: AnimationId) -> bool {
        self.tracks.get(&id).is_some_and(|track| track.finished)
    }

    /// The frames of one play of `id`, once its decoder has reached the end.
    pub fn frame_count(&self, id: AnimationId) -> Option<usize> {
        self.tracks.get(&id)?.count
    }

    /// How many animations play now: started, not paused and not over.
    pub fn playing(&self) -> usize {
        self.tracks
            .values()
            .filter(|track| track.paused.is_none() && !track.finished)
            .count()
    }
}

/// The bytes of decoded frames all animations of the window may hold together,
/// apart from the thumbnails' cache: the starting value of the plan, which the
/// measurement of 120 animations on the grid confirmed (docs/frontend/gpui-architecture.md).
pub const FRAME_BUDGET: usize = 256 * 1024 * 1024;

/// The bytes the decoders of the tiles' animations may hold together, apart from
/// [`FRAME_BUDGET`]. A decoder holds its canvas at full size between frames (the
/// frames are deltas of it), so without a cap a screen of tiles over large canvases
/// would hold the canvas of every one of them. A tile whose decoder finds no room
/// shows its thumbnail until it comes into view again. The lightbox's one decoder is
/// not counted: the decode budget of a picture caps its canvas.
pub const TILE_DECODER_BUDGET: usize = 128 * 1024 * 1024;

/// The bytes the decoder of an animation on a `canvas` holds: two pictures of it
/// (the canvas the frames are composed on and the frame it hands out).
pub fn decoder_bytes(canvas: (u32, u32)) -> usize {
    (canvas.0 as usize)
        .saturating_mul(canvas.1 as usize)
        .saturating_mul(8)
}

/// How many frames are decoded at once, at most: one thread of the background
/// executor stays free for everything else, and never more than four.
pub fn parallel_decodes(threads: usize) -> usize {
    threads.saturating_sub(1).clamp(1, 4)
}

/// What an animation keeps of its frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CycleChoice {
    /// Every frame of one play, decoded once and drawn from memory in every play.
    Whole,
    /// The frame shown and [`FRAMES_AHEAD`] more; every play decodes them again.
    Stream,
}

impl CycleChoice {
    /// What an animation keeps once the frames of its first play decoded so far take
    /// `bytes`: its whole cycle while that fits its share of the budget
    /// ([`FrameBudget::share`]), else a stream.
    pub fn of(bytes: usize, share: usize) -> Self {
        if bytes <= share {
            Self::Whole
        } else {
            Self::Stream
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Charge {
    bytes: usize,
    /// It plays: its frames are not given away.
    held: bool,
    used: u64,
}

/// The budget of decoded frames of every animation of a window, in bytes. The
/// frames of an animation that plays are held; those of one that stopped playing
/// (a tile that left the view, a lightbox that closed over a paused one) stay until
/// another animation needs their room, the one that stopped longest ago first.
/// The total never exceeds the limit: a charge that does not fit is refused.
#[derive(Debug, Clone)]
pub struct FrameBudget {
    limit: usize,
    used: usize,
    charges: HashMap<AnimationId, Charge>,
    stamp: u64,
}

impl FrameBudget {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            used: 0,
            charges: HashMap::new(),
            stamp: 0,
        }
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    /// The bytes charged now.
    pub fn used(&self) -> usize {
        self.used
    }

    /// The bytes charged to `id`.
    pub fn of(&self, id: AnimationId) -> usize {
        self.charges.get(&id).map_or(0, |charge| charge.bytes)
    }

    /// The part of the budget one of `playing` animations may keep for its whole
    /// cycle.
    pub fn share(&self, playing: usize) -> usize {
        self.limit / playing.max(1)
    }

    /// Charges `bytes` more to `id`, which plays. Animations that do not play give
    /// their frames back, the least recently used first, until the charge fits;
    /// their ids are returned, and their frames are to be dropped. `None`, and
    /// nothing is given back, when the charge would not fit even then.
    pub fn charge(&mut self, id: AnimationId, bytes: usize) -> Option<Vec<AnimationId>> {
        let free = self.limit.saturating_sub(self.used);
        if bytes > free {
            let idle: usize = self
                .charges
                .iter()
                .filter(|(other, charge)| **other != id && !charge.held)
                .map(|(_, charge)| charge.bytes)
                .sum();
            if bytes > free + idle {
                return None;
            }
        }
        let mut evicted = Vec::new();
        while self.limit.saturating_sub(self.used) < bytes {
            let oldest = self
                .charges
                .iter()
                .filter(|(other, charge)| **other != id && !charge.held)
                .min_by_key(|(other, charge)| (charge.used, **other))
                .map(|(other, _)| *other)?;
            self.forget(oldest);
            evicted.push(oldest);
        }
        self.stamp += 1;
        let stamp = self.stamp;
        let charge = self.charges.entry(id).or_insert(Charge {
            bytes: 0,
            held: true,
            used: stamp,
        });
        charge.bytes += bytes;
        charge.held = true;
        charge.used = stamp;
        self.used += bytes;
        Some(evicted)
    }

    /// Gives `bytes` of `id`'s frames back.
    pub fn refund(&mut self, id: AnimationId, bytes: usize) {
        if let Some(charge) = self.charges.get_mut(&id) {
            let bytes = bytes.min(charge.bytes);
            charge.bytes -= bytes;
            self.used -= bytes;
        }
    }

    /// Gives every frame of `id` back. Returns how many bytes that was.
    pub fn forget(&mut self, id: AnimationId) -> usize {
        let bytes = self.charges.remove(&id).map_or(0, |charge| charge.bytes);
        self.used -= bytes;
        bytes
    }

    /// `id` plays (`true`) or stopped playing: then its frames may go to another
    /// animation, after those of animations that stopped before it.
    pub fn hold(&mut self, id: AnimationId, held: bool) {
        self.stamp += 1;
        let stamp = self.stamp;
        if let Some(charge) = self.charges.get_mut(&id) {
            charge.held = held;
            charge.used = stamp;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;
    const A: AnimationId = AnimationId(1);
    const B: AnimationId = AnimationId(2);

    #[test]
    fn delays_below_eleven_milliseconds_count_as_a_hundred() {
        assert_eq!(frame_delay(MS(0)), MS(100));
        assert_eq!(frame_delay(MS(10)), MS(100));
        assert_eq!(frame_delay(MS(11)), MS(11));
        assert_eq!(frame_delay(MS(20)), MS(20));
        assert_eq!(frame_delay_ms(20, 1), MS(20));
        assert_eq!(
            frame_delay_ms(105, 10),
            Duration::from_micros(10_500).max(MS(100))
        );
        assert_eq!(frame_delay_ms(1, 0), MS(100));
    }

    /// A GIF: header, a screen of 1 x 1 without a colour table, `extensions`, a
    /// picture and the trailer.
    fn gif(extensions: &[u8]) -> Vec<u8> {
        let mut bytes = b"GIF89a\x01\x00\x01\x00\x00\x00\x00".to_vec();
        bytes.extend_from_slice(extensions);
        bytes.extend_from_slice(&[0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 0x01, 0, 0x3b]);
        bytes
    }

    fn netscape(count: u16) -> Vec<u8> {
        let mut extension = vec![0x21, 0xff, 11];
        extension.extend_from_slice(b"NETSCAPE2.0");
        extension.extend_from_slice(&[3, 1]);
        extension.extend_from_slice(&count.to_le_bytes());
        extension.push(0);
        extension
    }

    #[test]
    fn a_gif_loops_as_its_netscape_extension_says() {
        assert_eq!(gif_plays(&gif(&netscape(0))), Plays::Forever);
        assert_eq!(gif_plays(&gif(&netscape(2))), Plays::Times(3));
        assert_eq!(gif_plays(&gif(&[])), Plays::Times(1), "no extension: once");
        // A graphic control extension before it is skipped.
        let mut both = vec![0x21, 0xf9, 4, 0, 10, 0, 0, 0];
        both.extend(netscape(0));
        assert_eq!(gif_plays(&gif(&both)), Plays::Forever);
        assert_eq!(gif_plays(b"not a gif"), Plays::Times(1));
    }

    fn chunk(name: &[u8], data: &[u8]) -> Vec<u8> {
        let mut bytes = (data.len() as u32).to_be_bytes().to_vec();
        bytes.extend_from_slice(name);
        bytes.extend_from_slice(data);
        bytes.extend_from_slice(&[0; 4]);
        bytes
    }

    fn png(actl: Option<(u32, u32)>) -> Vec<u8> {
        let mut bytes = PNG_SIGNATURE.to_vec();
        bytes.extend(chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]));
        if let Some((frames, plays)) = actl {
            let mut data = frames.to_be_bytes().to_vec();
            data.extend_from_slice(&plays.to_be_bytes());
            bytes.extend(chunk(b"acTL", &data));
        }
        bytes.extend(chunk(b"IDAT", &[]));
        bytes
    }

    #[test]
    fn an_apng_loops_as_its_actl_chunk_says() {
        assert_eq!(apng_plays(&png(Some((3, 0)))), Plays::Forever);
        assert_eq!(apng_plays(&png(Some((3, 2)))), Plays::Times(2));
        assert_eq!(apng_plays(&png(None)), Plays::Times(1));
        assert!(is_animated(&png(Some((3, 0)))));
        assert!(
            !is_animated(&png(Some((1, 0)))),
            "one frame is a still picture"
        );
        assert!(!is_animated(&png(None)));
    }

    fn webp(anim: Option<u16>) -> Vec<u8> {
        let mut body = b"WEBP".to_vec();
        let mut vp8x = b"VP8X".to_vec();
        vp8x.extend_from_slice(&10u32.to_le_bytes());
        vp8x.extend_from_slice(&[
            if anim.is_some() { 0x02 } else { 0 },
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ]);
        body.extend(vp8x);
        if let Some(count) = anim {
            body.extend_from_slice(b"ANIM");
            body.extend_from_slice(&6u32.to_le_bytes());
            body.extend_from_slice(&[0, 0, 0, 0]);
            body.extend_from_slice(&count.to_le_bytes());
        }
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend(body);
        bytes
    }

    #[test]
    fn an_animated_webp_loops_as_its_anim_chunk_says() {
        assert_eq!(webp_plays(&webp(Some(0))), Plays::Forever);
        assert_eq!(webp_plays(&webp(Some(4))), Plays::Times(4));
        assert_eq!(webp_plays(&webp(None)), Plays::Times(1));
        assert!(is_animated(&webp(Some(0))));
        assert!(!is_animated(&webp(None)));
        assert!(
            !is_animated(&gif(&netscape(0))),
            "a GIF is told by its decoder"
        );
    }

    /// A schedule with `id` holding `delays` as its whole cycle.
    fn cycle(schedule: &mut Schedule, id: AnimationId, delays: &[u64], plays: Plays) {
        schedule.add(id, plays, Duration::ZERO);
        for delay in delays {
            schedule.push_frame(id, MS(*delay));
        }
        schedule.end_of_play(id);
        schedule.hold_cycle(id);
    }

    #[test]
    fn frames_follow_their_delays_and_an_endless_animation_loops() {
        let mut schedule = Schedule::new();
        cycle(&mut schedule, A, &[100, 50], Plays::Forever);
        assert_eq!(schedule.next_wake(Duration::ZERO), Some(Duration::ZERO));
        assert_eq!(
            schedule.advance(Duration::ZERO),
            [Change { id: A, frame: 0 }]
        );
        assert_eq!(schedule.next_wake(MS(1)), Some(MS(100)));
        assert!(schedule.advance(MS(50)).is_empty(), "frame 0 stays 100 ms");
        assert_eq!(schedule.advance(MS(100)), [Change { id: A, frame: 1 }]);
        assert_eq!(schedule.advance(MS(150)), [Change { id: A, frame: 0 }]);
        assert_eq!(schedule.advance(MS(250)), [Change { id: A, frame: 1 }]);
        assert!(!schedule.is_finished(A));
    }

    #[test]
    fn a_counted_animation_stops_on_its_last_frame() {
        let mut schedule = Schedule::new();
        cycle(&mut schedule, A, &[100, 100], Plays::Times(2));
        let mut shown = Vec::new();
        for step in 0..10 {
            for change in schedule.advance(MS(step * 100)) {
                shown.push(change.frame);
            }
        }
        assert_eq!(shown, [0, 1, 0, 1]);
        assert!(schedule.is_finished(A));
        assert_eq!(schedule.frame(A), Some(1), "the last frame stays");
        assert_eq!(schedule.next_wake(MS(1000)), None, "no more wakes");
    }

    /// A play-once animation whose last frame shows before its decoder found the end
    /// (a decode slower than the delays, a stream whose replay is late) rests on that
    /// frame, not on frame 0 of a play past the last.
    #[test]
    fn a_play_once_animation_whose_end_is_found_late_rests_on_its_last_frame() {
        let mut schedule = Schedule::new();
        schedule.add(A, Plays::Times(1), Duration::ZERO);
        schedule.push_frame(A, MS(100));
        schedule.push_frame(A, MS(100));
        assert_eq!(
            schedule.advance(Duration::ZERO),
            [Change { id: A, frame: 0 }]
        );
        assert_eq!(schedule.advance(MS(100)), [Change { id: A, frame: 1 }]);
        assert!(!schedule.is_finished(A), "the end is not known yet");
        // A whole cycle: the end comes back and the cycle is held.
        assert_eq!(schedule.end_of_play(A), 2);
        assert!(schedule.is_finished(A));
        schedule.hold_cycle(A);
        assert!(schedule.advance(MS(200)).is_empty());
        assert_eq!(schedule.frame(A), Some(1), "the last frame stays");
        assert_eq!(schedule.next_wake(MS(200)), None);

        // A stream: the end comes with the replayed frame 0 of a second play.
        schedule.add(B, Plays::Times(1), Duration::ZERO);
        schedule.push_frame(B, MS(100));
        schedule.push_frame(B, MS(100));
        schedule.advance(Duration::ZERO);
        schedule.advance(MS(100));
        assert_eq!(schedule.end_of_play(B), 2);
        schedule.push_repeat(B);
        assert!(schedule.is_finished(B));
        assert!(!schedule.wants_frame(B));
        assert!(schedule.advance(MS(200)).is_empty());
        assert_eq!(schedule.frame(B), Some(1), "the last frame stays");
        assert_eq!(schedule.keep_from(B), 1);
    }

    #[test]
    fn a_paused_animation_resumes_with_what_its_frame_had_left() {
        let mut schedule = Schedule::new();
        cycle(&mut schedule, A, &[100, 100], Plays::Forever);
        schedule.advance(Duration::ZERO);
        schedule.pause(A, MS(40));
        assert_eq!(schedule.next_wake(MS(40)), None);
        assert!(schedule.advance(MS(500)).is_empty());
        schedule.resume(A, MS(1000));
        assert_eq!(schedule.next_wake(MS(1000)), Some(MS(1060)));
        assert_eq!(schedule.advance(MS(1060)), [Change { id: A, frame: 1 }]);
    }

    /// A→B→A: the animation that comes back is a new one and starts at frame 0.
    #[test]
    fn an_animation_added_again_starts_from_its_first_frame() {
        let mut schedule = Schedule::new();
        cycle(&mut schedule, A, &[100, 100, 100], Plays::Forever);
        schedule.advance(Duration::ZERO);
        schedule.advance(MS(100));
        assert_eq!(schedule.frame(A), Some(1));
        schedule.remove(A);
        assert_eq!(schedule.frame(A), None);
        schedule.add(A, Plays::Forever, MS(150));
        schedule.push_frame(A, MS(100));
        assert_eq!(schedule.advance(MS(160)), [Change { id: A, frame: 0 }]);
    }

    #[test]
    fn frames_that_fall_due_together_come_in_one_advance() {
        let mut schedule = Schedule::new();
        cycle(&mut schedule, A, &[100, 100], Plays::Forever);
        cycle(&mut schedule, B, &[104, 100], Plays::Forever);
        assert_eq!(schedule.advance(Duration::ZERO).len(), 2);
        // B is due 4 ms after A: both move in the frame A woke.
        assert_eq!(schedule.next_wake(MS(1)), Some(MS(100)));
        assert_eq!(
            schedule.advance(MS(100)),
            [Change { id: A, frame: 1 }, Change { id: B, frame: 1 }]
        );
    }

    #[test]
    fn a_frame_decoded_too_late_is_skipped() {
        let mut schedule = Schedule::new();
        schedule.add(A, Plays::Forever, Duration::ZERO);
        schedule.push_frame(A, MS(50));
        assert_eq!(
            schedule.advance(Duration::ZERO),
            [Change { id: A, frame: 0 }]
        );
        // Frame 1 is due at 50 ms; its decode is not there.
        assert_eq!(schedule.next_wake(MS(50)), None, "nothing to wake for");
        assert!(schedule.advance(MS(60)).is_empty());
        // Frames 1 and 2 arrive at 120 ms: frame 1 had 50..100, frame 2 has 100..150.
        schedule.push_frame(A, MS(50));
        schedule.push_frame(A, MS(50));
        assert_eq!(schedule.advance(MS(120)), [Change { id: A, frame: 2 }]);
        assert_eq!(schedule.next_wake(MS(121)), None, "frame 3 is not decoded");
        assert!(schedule.wants_frame(A));
    }

    #[test]
    fn a_decoder_holds_two_pictures_of_its_canvas() {
        assert_eq!(decoder_bytes((4, 4)), 128);
        assert_eq!(decoder_bytes((1920, 1080)), 1920 * 1080 * 8);
        assert_eq!(decoder_bytes((0, 7)), 0);
        // Sixteen decoders of a 1080p canvas do not fit together.
        assert!(16 * decoder_bytes((1920, 1080)) > TILE_DECODER_BUDGET);
    }

    #[test]
    fn a_decode_slower_than_the_delays_shows_every_frame_it_brings() {
        let mut schedule = Schedule::new();
        schedule.add(A, Plays::Forever, Duration::ZERO);
        schedule.push_frame(A, MS(20));
        assert_eq!(
            schedule.advance(Duration::ZERO),
            [Change { id: A, frame: 0 }]
        );
        // Each frame takes 40 ms to decode against a delay of 20 ms, and arrives
        // alone: it shows when it arrives, and the decoder is asked for the next.
        for frame in 1..40u64 {
            let now = MS(40 * frame);
            assert!(schedule.wants_frame(A));
            schedule.push_frame(A, MS(20));
            assert_eq!(schedule.next_wake(now), Some(now), "frame {frame} is due");
            assert_eq!(
                schedule.advance(now),
                [Change {
                    id: A,
                    frame: frame as usize
                }],
                "frame {frame} shows"
            );
            assert_eq!(
                schedule.keep_from(A),
                frame,
                "frame {frame}: older ones go back"
            );
        }
    }

    #[test]
    fn a_streamed_animation_wants_two_frames_ahead() {
        let mut schedule = Schedule::new();
        schedule.add(A, Plays::Forever, Duration::ZERO);
        assert!(schedule.wants_frame(A));
        schedule.push_frame(A, MS(100));
        schedule.push_frame(A, MS(100));
        assert!(
            !schedule.wants_frame(A),
            "frames 0 and 1 wait for the clock"
        );
        schedule.advance(Duration::ZERO);
        assert!(schedule.wants_frame(A), "frame 0 shows: one more");
        schedule.push_frame(A, MS(100));
        assert!(!schedule.wants_frame(A));
        assert_eq!(schedule.end_of_play(A), 3);
        // The second play: frame 0 of it is the fourth of the sequence.
        schedule.advance(MS(100));
        schedule.push_repeat(A);
        schedule.advance(MS(200));
        assert_eq!(schedule.advance(MS(300)), [Change { id: A, frame: 0 }]);
        assert_eq!(schedule.keep_from(A), 3);
    }

    #[test]
    fn a_clock_far_behind_goes_on_from_the_due_frame() {
        let mut schedule = Schedule::new();
        cycle(&mut schedule, A, &[100, 100, 100], Plays::Forever);
        schedule.advance(Duration::ZERO);
        // The window drew nothing for ten seconds.
        assert_eq!(schedule.advance(MS(10_000)), [Change { id: A, frame: 1 }]);
        assert_eq!(schedule.next_wake(MS(10_001)), Some(MS(10_100)));
    }

    #[test]
    fn a_still_schedule_shows_first_frames_only() {
        let mut schedule = Schedule::new();
        schedule.set_still(true);
        cycle(&mut schedule, A, &[100, 100], Plays::Forever);
        assert_eq!(
            schedule.advance(Duration::ZERO),
            [Change { id: A, frame: 0 }]
        );
        assert_eq!(schedule.next_wake(MS(1)), None);
        assert!(schedule.advance(MS(500)).is_empty());
        schedule.set_still(false);
        assert_eq!(schedule.advance(MS(500)), [Change { id: A, frame: 1 }]);
    }

    #[test]
    fn the_budget_never_exceeds_its_limit_and_gives_away_idle_frames_first() {
        let mut budget = FrameBudget::new(100);
        assert_eq!(budget.charge(A, 60), Some(vec![]));
        assert_eq!(budget.charge(B, 50), None, "A plays: no room");
        assert_eq!(budget.used(), 60);
        budget.hold(A, false);
        assert_eq!(
            budget.charge(B, 50),
            Some(vec![A]),
            "A stopped: its frames go"
        );
        assert_eq!(budget.used(), 50);
        assert_eq!(budget.of(A), 0);

        let c = AnimationId(3);
        let d = AnimationId(4);
        assert_eq!(budget.charge(c, 20), Some(vec![]));
        assert_eq!(budget.charge(d, 20), Some(vec![]));
        budget.hold(d, false);
        budget.hold(c, false);
        // d stopped first: it goes first.
        assert_eq!(budget.charge(A, 20), Some(vec![d]));
        assert!(budget.used() <= budget.limit());
        budget.refund(A, 5);
        assert_eq!(budget.of(A), 15);
        assert_eq!(budget.forget(A), 15);
        assert_eq!(budget.used(), 70);
    }

    /// A charge that would not fit even with every idle frame given back is refused,
    /// and nothing is given back for it.
    #[test]
    fn a_charge_that_cannot_fit_gives_nothing_back() {
        let mut budget = FrameBudget::new(100);
        assert_eq!(budget.charge(A, 30), Some(vec![]));
        assert_eq!(budget.charge(B, 40), Some(vec![]));
        budget.hold(A, false);
        let c = AnimationId(3);
        assert_eq!(budget.charge(c, 71), None, "30 free and 30 idle are not 71");
        assert_eq!((budget.of(A), budget.of(B), budget.used()), (30, 40, 70));
        assert_eq!(budget.charge(c, 60), Some(vec![A]));
        assert_eq!(budget.used(), 100);
    }

    /// The older `ANIMEXTS1.0` extension counts the loops as `NETSCAPE2.0` does.
    #[test]
    fn a_gif_loops_as_its_animexts_extension_says() {
        let mut extension = vec![0x21, 0xff, 11];
        extension.extend_from_slice(b"ANIMEXTS1.0");
        extension.extend_from_slice(&[3, 1, 4, 0, 0]);
        assert_eq!(gif_plays(&gif(&extension)), Plays::Times(5));
    }

    /// Two animations of different delays are woken by one deadline each time: the
    /// earliest frame due, and frames due within the merge window come with it.
    #[test]
    fn the_clock_wakes_for_the_earliest_frame_of_all_animations() {
        let mut schedule = Schedule::new();
        cycle(&mut schedule, A, &[100, 100], Plays::Forever);
        cycle(&mut schedule, B, &[30, 30], Plays::Forever);
        assert_eq!(schedule.advance(Duration::ZERO).len(), 2);
        assert_eq!(schedule.next_wake(MS(1)), Some(MS(30)));
        assert_eq!(schedule.advance(MS(30)), [Change { id: B, frame: 1 }]);
        assert_eq!(schedule.next_wake(MS(31)), Some(MS(60)));
        assert_eq!(schedule.advance(MS(60)), [Change { id: B, frame: 0 }]);
        assert_eq!(schedule.advance(MS(90)), [Change { id: B, frame: 1 }]);
        // A at 100, B at 120: 20 ms apart, two wakes.
        assert_eq!(schedule.next_wake(MS(91)), Some(MS(100)));
        assert_eq!(schedule.advance(MS(100)), [Change { id: A, frame: 1 }]);
        assert_eq!(schedule.next_wake(MS(101)), Some(MS(120)));
        assert_eq!(schedule.playing(), 2);
        schedule.pause(A, MS(101));
        assert_eq!(schedule.playing(), 1);
    }

    #[test]
    fn an_animation_keeps_its_cycle_while_it_fits_its_share() {
        let budget = FrameBudget::new(1200);
        assert_eq!(budget.share(0), 1200);
        assert_eq!(budget.share(120), 10);
        assert_eq!(CycleChoice::of(10, budget.share(120)), CycleChoice::Whole);
        assert_eq!(CycleChoice::of(11, budget.share(120)), CycleChoice::Stream);
        assert_eq!(parallel_decodes(1), 1);
        assert_eq!(parallel_decodes(4), 3);
        assert_eq!(parallel_decodes(32), 4);
    }
}
