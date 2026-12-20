//! The animations of the window (epic E20, ADR 0058): GIFs, animated WebPs and APNGs
//! in the lightbox and on the gallery's tiles, decoded off the UI thread a frame at a
//! time and played by one clock.
//!
//! [`Animations`] is an entity the [`Runtime`](crate::runtime::Runtime) owns, beside
//! the thumbnails. Its owners ask it to play the file of an asset at a size
//! ([`Animations::play`], [`Animations::sync_tiles`]) and read the frame to draw
//! ([`Animations::frame`]); everything else is here:
//!
//! - **Decoding.** A frame is one short task on GPUI's background executor through
//!   [`guarded`]: the decoder of an animation ([`FrameSource`]) moves to the task and
//!   comes back with the frame, so no thread is held between frames. At most
//!   [`parallel_decodes`] tasks run at once, the lightbox's first, then the tiles' in
//!   the order the grid listed them. A task whose animation was stopped meanwhile is
//!   dropped by its id when it comes back.
//! - **Memory.** Every decoded frame is charged to one [`FrameBudget`] of
//!   the frame budget ([`crate::memory::animation_memory`], at least
//!   [`media_tagger_client::animation::FRAME_BUDGET`]) bytes, apart from the thumbnails' cache. An animation keeps its
//!   whole first play while that fits its share of the budget ([`CycleChoice`]): once
//!   the play is complete its frames stay as they were decoded, each a picture the
//!   atlas took once, and later plays only draw them. Otherwise it streams: the frame
//!   shown and [`FRAMES_AHEAD`] more, each a picture of its own whose texture leaves
//!   the atlas with the next frame of the window, and every play reads its file
//!   again. An animation that stops playing (a tile out of view, the grid under the
//!   lightbox) keeps its frames until another one needs the room.
//! - **Time.** One [`Schedule`] for every animation (time in, frames out). One
//!   timer of the background executor wakes it at the earliest due frame; the window
//!   is asked to draw only when a frame changed. The timer is armed again only after
//!   the window drew what the last wake changed: a window that draws nothing (one that
//!   is minimised) stops the clock with it, and the decodes that wait for the clock.
//!
//! The rules of all three are the client's (`media_tagger_client::animation`).

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use gpui::{App, AppContext as _, Context, RenderImage, Task, Window};
use media_tagger_client::animation::{
    parallel_decodes, AnimationId, CycleChoice, FrameBudget, Schedule, TILE_DECODER_BUDGET,
};

use crate::media::{
    animation::{frame_size, AnimationFrame, Fit, FrameSource, Opened, Step},
    guarded,
    reduce::Bitmap,
};

/// A decoded frame.
pub type Picture = Arc<RenderImage>;

/// How many tiles whose file is still or broken are remembered once out of view
/// ([`Animations::settled_tiles`]).
pub const SETTLED_TILES: usize = 4096;

/// Who shows an animation. One animation per owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Owner {
    /// The lightbox's stage.
    Lightbox,
    /// The tile of this asset.
    Tile(i64),
}

impl Owner {
    /// The lightbox's decodes come before the tiles'.
    fn priority(self) -> u8 {
        match self {
            Self::Lightbox => 0,
            Self::Tile(_) => 1,
        }
    }
}

/// What a tile in view asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileAnimation {
    pub asset_id: i64,
    pub path: PathBuf,
    /// The asset's `thumb_version`: a new one (the file changed at the same path)
    /// starts the tile's animation again from the file, and opens a file that was
    /// still or broken again.
    pub version: String,
    /// The tile's size in device pixels.
    pub area: (u32, u32),
}

/// What a view draws of an animation.
#[derive(Clone)]
pub struct DrawFrame {
    pub picture: Picture,
    /// The frame of `picture` to draw.
    pub index: usize,
    /// The pixels of the frame without its border, and the border.
    pub pixels: (u32, u32),
    pub border: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The file is opened and its first frame decoded.
    Opening,
    Playing,
    /// One frame only: nothing animates; the owner shows its still picture.
    Still,
    /// Nothing could be decoded, or the budget had no room for it.
    Failed,
}

struct Player {
    id: AnimationId,
    path: PathBuf,
    /// The version of the file it plays (a tile's `TileAnimation::version`; empty
    /// for the lightbox).
    version: String,
    area: (u32, u32),
    fit: Fit,
    phase: Phase,
    /// Its decoder, while no task holds it and it has frames to give.
    source: Option<FrameSource>,
    /// A task decodes its next frame.
    busy: bool,
    choice: CycleChoice,
    /// The canvas of its file, once its first frame was decoded.
    canvas: (u32, u32),
    /// The frames decoded of the sequence over every play.
    decoded: u64,
    /// The frames held, each a picture of its own, by their place in the sequence:
    /// those of the first play (all of it once [`Player::cycle`]), or the few of a
    /// stream.
    singles: VecDeque<(u64, Picture)>,
    /// The whole first play is in `singles`: every later play draws it from there.
    cycle: bool,
    pixels: (u32, u32),
    border: u32,
    frame_bytes: usize,
    playing: bool,
    /// When the grid last listed it, for the order of the tiles' decodes.
    order: usize,
    /// A decoded frame the budget had no room for yet: it is charged once frames
    /// that were shown go back, and nothing more is decoded meanwhile.
    pending: Option<Pending>,
    /// A stream without a decoder that opens its file again for its next frame: a
    /// whole cycle given back to the budget ([`Animations::shrink_cycles`]).
    reopen: bool,
    /// A tile's decoder that found room among [`TILE_DECODER_BUDGET`], and the bytes
    /// it holds; a decoder opened anew asks again.
    decoder: bool,
    decoder_bytes: usize,
    /// A tile whose decoder found no room: it shows its thumbnail (`Phase::Failed`)
    /// until the room it needs (`declined_need`) is free or it comes into view
    /// again, and its file is not remembered as settled.
    declined: bool,
    declined_need: usize,
}

/// A decoded frame on its way into the budget.
struct Pending {
    picture: Picture,
    bytes: usize,
    delay: Duration,
    /// The first frame of a later play.
    replayed: bool,
}

/// What a decode task brings back.
enum Outcome {
    Frame {
        source: FrameSource,
        frame: AnimationFrame,
        /// The play ended before this frame: it is the first of the next one.
        replayed: bool,
    },
    /// The first play ended; the source is not read again.
    End,
    /// A tile's decoder would not fit the room left for the tiles' decoders: found
    /// from the canvas before the file was scanned or a frame decoded. `needed`: the
    /// bytes it would hold.
    Declined {
        needed: usize,
    },
    Failed,
}

/// The step a task makes: the next frame, and for a stream at the end of a play, the
/// first frame of the next one, read from the file again.
fn step(mut source: FrameSource, stream: bool) -> Outcome {
    match source.decode_next() {
        Step::Frame(frame) => Outcome::Frame {
            source,
            frame,
            replayed: false,
        },
        // A file that breaks off plays the frames it has, as a browser plays them: a
        // stream reads it again from its first frame, as at its end.
        Step::End | Step::Failed if stream => {
            let Some(mut again) = source.rewind() else {
                return Outcome::End;
            };
            match again.decode_next() {
                Step::Frame(frame) => Outcome::Frame {
                    source: again,
                    frame,
                    replayed: true,
                },
                _ => Outcome::Failed,
            }
        }
        Step::End | Step::Failed => Outcome::End,
    }
}

/// Whether `owner`'s animation is to start again for `area`: a tile whose frames
/// (or the frames it opens) would be larger at the new area, as when the tile size
/// grows or the window moves to a higher scale factor. The lightbox keeps its frames
/// at any size (its area is the window's, and a side panel or a resize does not
/// start it again).
fn outgrown(owner: Owner, player: &Player, area: (u32, u32)) -> bool {
    if !matches!(owner, Owner::Tile(_)) {
        return false;
    }
    match player.phase {
        Phase::Opening => area.0 > player.area.0 || area.1 > player.area.1,
        Phase::Playing => frame_size(player.canvas, area, player.fit)
            .is_some_and(|(width, height)| width > player.pixels.0 || height > player.pixels.1),
        Phase::Still | Phase::Failed => false,
    }
}

/// The texture of one frame.
fn picture_of(bitmap: Bitmap) -> Option<Picture> {
    let buffer = image::RgbaImage::from_raw(bitmap.width, bitmap.height, bitmap.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

pub struct Animations {
    players: HashMap<Owner, Player>,
    schedule: Schedule,
    budget: FrameBudget,
    /// What the tiles' decoders may hold together ([`TILE_DECODER_BUDGET`]).
    decoder_budget: usize,
    next_id: u64,
    /// Decode tasks that run.
    running: usize,
    parallel: usize,
    /// Pictures dropped whose textures are still in the atlas.
    retired: Vec<Picture>,
    started: Instant,
    timer: Option<Task<()>>,
    timer_at: Option<Duration>,
    /// The window drew since the clock last changed a frame.
    drawn: bool,
    /// A frame changed since the window last drew.
    changed: bool,
    /// Bumped whenever any tile animation (`Owner::Tile(_)`) changes frame or state,
    /// so gallery views can ignore lightbox-only animation ticks.
    tile_epoch: u64,
    /// The grid lies under the lightbox: no tile plays.
    covered: bool,
    /// The tiles the grid listed last.
    tiles: Vec<TileAnimation>,
    /// Tiles that left the view whose file has one frame or could not be decoded, by
    /// asset, with the path and version that were tried: their players are dropped,
    /// and the file is not opened again while its path and version are the same. At most [`SETTLED_TILES`];
    /// past that the list starts over.
    settled: HashMap<i64, (PathBuf, String)>,
    /// Animated pictures of the kind `image` (WebP, APNG), known once their original
    /// was read (by the lightbox): their tiles play them too. A GIF's tile plays from
    /// its summary's path.
    animated: HashMap<i64, PathBuf>,
    /// The time decode tasks took on the background threads, in nanoseconds, and the
    /// frames they decoded: what a measurement reads.
    decode_nanos: Arc<AtomicU64>,
    decoded_frames: u64,
}

impl Animations {
    /// Animations within the budgets the start took from the machine's memory
    /// ([`crate::memory::animation_memory`], ADR 0068).
    pub fn new(cx: &mut Context<Self>) -> Self {
        let memory = crate::memory::animation_memory();
        Self::with_budgets(memory.frames, memory.tile_decoders, cx)
    }

    /// Animations whose frames hold at most `budget` bytes together.
    pub fn with_budget(budget: usize, cx: &mut Context<Self>) -> Self {
        Self::with_budgets(budget, TILE_DECODER_BUDGET, cx)
    }

    /// Animations whose frames hold at most `budget` bytes together, and whose tiles'
    /// decoders hold at most `decoders` bytes.
    pub fn with_budgets(budget: usize, decoders: usize, cx: &mut Context<Self>) -> Self {
        Self {
            decoder_budget: decoders,
            players: HashMap::new(),
            schedule: Schedule::new(),
            budget: FrameBudget::new(budget),
            next_id: 0,
            running: 0,
            parallel: parallel_decodes(cx.background_executor().num_cpus()),
            retired: Vec::new(),
            started: cx.background_executor().now(),
            timer: None,
            timer_at: None,
            drawn: true,
            changed: false,
            tile_epoch: 0,
            covered: false,
            tiles: Vec::new(),
            settled: HashMap::new(),
            animated: HashMap::new(),
            decode_nanos: Arc::default(),
            decoded_frames: 0,
        }
    }

    fn now(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.started)
    }

    /// Plays the animation of the file at `path` for `owner`, its frames reduced to
    /// fill `area` device pixels as `fit` says. An owner that plays the same file
    /// goes on where it is (a new size does not start it again) if it kept its whole
    /// cycle, and starts again from its first frame if it streamed (a paused
    /// animation keeps no decoder). A tile is the exception to the size: one whose new
    /// area needs larger frames than it has (a larger tile size, a higher scale
    /// factor) starts again from its first frame at the new size; a smaller area keeps
    /// its frames. Another file starts from its first frame. A file that could not be
    /// decoded, or has one frame only, is not tried again.
    pub fn play(
        &mut self,
        owner: Owner,
        path: &Path,
        area: (u32, u32),
        fit: Fit,
        cx: &mut Context<Self>,
    ) {
        self.play_version(owner, path, "", area, fit, cx);
    }

    /// [`Self::play`] for the file at `path` in its version `version`: another
    /// version of the same path starts from its first frame, read from the file again.
    fn play_version(
        &mut self,
        owner: Owner,
        path: &Path,
        version: &str,
        area: (u32, u32),
        fit: Fit,
        cx: &mut Context<Self>,
    ) {
        let now = self.now(cx);
        if let Some(player) = self.players.get_mut(&owner) {
            let restart = !player.playing
                && player.phase == Phase::Playing
                && !player.cycle
                && player.source.is_none()
                && !player.busy;
            if player.path == path
                && player.version == version
                && player.fit == fit
                && !restart
                && !outgrown(owner, player, area)
            {
                if !player.playing {
                    player.playing = true;
                    self.schedule.resume(player.id, now);
                    self.budget.hold(player.id, true);
                }
                self.pump(cx);
                self.arm(cx);
                return;
            }
            self.stop(owner, cx);
        }
        self.next_id += 1;
        let id = AnimationId(self.next_id);
        self.players.insert(
            owner,
            Player {
                id,
                path: path.to_owned(),
                version: version.to_owned(),
                area,
                fit,
                phase: Phase::Opening,
                source: None,
                busy: false,
                choice: CycleChoice::Whole,
                canvas: (0, 0),
                decoded: 0,
                singles: VecDeque::new(),
                cycle: false,
                pixels: (0, 0),
                border: 0,
                frame_bytes: 0,
                playing: true,
                order: 0,
                pending: None,
                reopen: false,
                decoder: false,
                decoder_bytes: 0,
                declined: false,
                declined_need: 0,
            },
        );
        self.pump(cx);
    }

    /// Stops the clock of `owner`'s animation; it keeps its frames while the budget
    /// has room for them.
    pub fn pause(&mut self, owner: Owner, cx: &mut Context<Self>) {
        let now = self.now(cx);
        if let Some(player) = self.players.get_mut(&owner) {
            if player.playing {
                player.playing = false;
                // A paused animation holds no file and no decoder: one that has its
                // whole cycle needs none, one that streams starts again.
                player.source = None;
                self.schedule.pause(player.id, now);
                self.budget.hold(player.id, false);
                self.arm(cx);
            }
        }
    }

    /// Drops `owner`'s animation and its frames.
    pub fn stop(&mut self, owner: Owner, cx: &mut Context<Self>) {
        if let Some(player) = self.players.remove(&owner) {
            self.drop_player(player);
            self.changed = true;
            if matches!(owner, Owner::Tile(_)) {
                self.tile_epoch = self.tile_epoch.wrapping_add(1);
            }
            cx.notify();
            self.arm(cx);
        }
    }

    fn drop_player(&mut self, player: Player) {
        self.schedule.remove(player.id);
        self.budget.forget(player.id);
        self.retired
            .extend(player.singles.into_iter().map(|(_, picture)| picture));
    }

    /// The tiles in view whose animations play, unless the grid is covered; every
    /// other tile's stops. `tiles` is in the grid's order, which is the order of
    /// their decodes.
    pub fn sync_tiles(&mut self, tiles: Vec<TileAnimation>, cx: &mut Context<Self>) {
        if self.tiles == tiles {
            return;
        }
        self.tiles = tiles;
        self.apply_tiles(cx);
    }

    /// Whether the lightbox covers the grid: no tile plays meanwhile.
    pub fn set_covered(&mut self, covered: bool, cx: &mut Context<Self>) {
        if self.covered != covered {
            self.covered = covered;
            self.apply_tiles(cx);
        }
    }

    fn apply_tiles(&mut self, cx: &mut Context<Self>) {
        let wanted: Vec<TileAnimation> = if self.covered {
            Vec::new()
        } else {
            self.tiles.clone()
        };
        let in_view: HashSet<i64> = wanted.iter().map(|tile| tile.asset_id).collect();
        let owners: Vec<Owner> = self
            .players
            .keys()
            .copied()
            .filter(|owner| matches!(owner, Owner::Tile(asset_id) if !in_view.contains(asset_id)))
            .collect();
        for owner in owners {
            self.pause(owner, cx);
            self.release_idle_tile(owner);
        }
        for (order, tile) in wanted.iter().enumerate() {
            if self
                .settled
                .get(&tile.asset_id)
                .is_some_and(|(path, version)| *path == tile.path && *version == tile.version)
            {
                continue;
            }
            self.settled.remove(&tile.asset_id);
            let owner = Owner::Tile(tile.asset_id);
            self.play_version(owner, &tile.path, &tile.version, tile.area, Fit::Cover, cx);
            if let Some(player) = self.players.get_mut(&owner) {
                player.order = order;
            }
        }
        self.pump(cx);
        self.arm(cx);
    }

    /// Drops the animation of a tile out of view that holds no frame: one whose file
    /// is still or broken leaves its path and version ([`Self::settled`]), so that the
    /// file is not opened again; any other (one that left the view before its first frame was
    /// decoded) starts from nothing when its tile comes back, as it would anyway. One
    /// whose decode runs is looked at again when the decode comes back.
    fn release_idle_tile(&mut self, owner: Owner) {
        let Owner::Tile(asset_id) = owner else {
            return;
        };
        let Some(player) = self.players.get(&owner) else {
            return;
        };
        if player.playing || player.busy {
            return;
        }
        let settled = matches!(player.phase, Phase::Still | Phase::Failed) && !player.declined;
        if !settled && !(player.singles.is_empty() && player.pending.is_none()) {
            return;
        }
        if let Some(player) = self.players.remove(&owner) {
            if settled {
                if self.settled.len() >= SETTLED_TILES {
                    self.settled.clear();
                }
                self.settled
                    .insert(asset_id, (player.path.clone(), player.version.clone()));
            }
            self.drop_player(player);
        }
    }

    /// Keeps every animation on its first frame, or lets them play
    /// ([`Schedule::set_still`]): a comparison scenario starts still.
    pub fn set_still(&mut self, still: bool, cx: &mut Context<Self>) {
        self.schedule.set_still(still);
        self.pump(cx);
        self.arm(cx);
        self.tile_epoch = self.tile_epoch.wrapping_add(1);
        cx.notify();
    }

    /// Monotonic counter bumped only when a tile animation (`Owner::Tile(_)`) changes.
    pub fn tile_epoch(&self) -> u64 {
        self.tile_epoch
    }

    /// Whether animations are held on their first frame (comparison/E2E scenarios).
    pub fn is_still(&self) -> bool {
        self.schedule.is_still()
    }

    /// Notes that the asset `asset_id` (of the kind `image`) at `path` is animated:
    /// its tile plays it from now on.
    pub fn remember_animated(&mut self, asset_id: i64, path: &Path) {
        self.animated.insert(asset_id, path.to_owned());
    }

    /// The path of an asset of the kind `image` that is known to be animated.
    pub fn animated_path(&self, asset_id: i64) -> Option<&Path> {
        self.animated.get(&asset_id).map(PathBuf::as_path)
    }

    /// The frame `owner` draws now; `None` before its first frame, for a still
    /// picture and after a failure: the owner draws what it drew before.
    pub fn frame(&self, owner: Owner) -> Option<DrawFrame> {
        let player = self.players.get(&owner)?;
        if player.phase != Phase::Playing {
            return None;
        }
        let picture = if player.cycle {
            player
                .singles
                .get(self.schedule.frame(player.id)?)?
                .1
                .clone()
        } else {
            let shown = self.schedule.shown(player.id)?;
            player
                .singles
                .iter()
                .find(|(sequence, _)| *sequence == shown)?
                .1
                .clone()
        };
        Some(DrawFrame {
            picture,
            index: 0,
            pixels: player.pixels,
            border: player.border,
        })
    }

    /// The frame within one play that `owner` shows.
    pub fn frame_index(&self, owner: Owner) -> Option<usize> {
        let player = self.players.get(&owner)?;
        (player.phase == Phase::Playing)
            .then(|| self.schedule.frame(player.id))
            .flatten()
    }

    /// Whether `owner`'s animation opens its file and decodes its first frame.
    pub fn is_opening(&self, owner: Owner) -> bool {
        self.players.get(&owner).is_some_and(|player| {
            player.playing
                && (player.phase == Phase::Opening
                    || (player.phase == Phase::Playing && self.schedule.shown(player.id).is_none()))
        })
    }

    /// Animations that play now: their clock runs and they have more than one frame.
    pub fn playing(&self) -> usize {
        self.players
            .values()
            .filter(|player| {
                player.playing
                    && player.phase == Phase::Playing
                    && !self.schedule.is_finished(player.id)
            })
            .count()
    }

    /// The bytes the tiles' decoders hold between frames (or while they decode),
    /// counted against [`TILE_DECODER_BUDGET`].
    pub fn tile_decoder_bytes(&self) -> usize {
        self.players
            .iter()
            .filter(|(owner, player)| {
                matches!(owner, Owner::Tile(_))
                    && player.decoder
                    && (player.source.is_some() || player.busy)
            })
            .map(|(_, player)| player.decoder_bytes)
            .sum()
    }

    /// The bytes of frames held.
    pub fn frame_bytes(&self) -> usize {
        self.budget.used()
    }

    /// The byte budget of all frames.
    pub fn budget(&self) -> usize {
        self.budget.limit()
    }

    /// What the tiles' decoders may hold together.
    pub fn decoder_budget(&self) -> usize {
        self.decoder_budget
    }

    /// Pictures that hold frames now (each a texture once drawn).
    pub fn pictures(&self) -> usize {
        self.players
            .values()
            .map(|player| player.singles.len())
            .sum()
    }

    /// The animations kept now: the lightbox's and the tiles', in view or not.
    pub fn players(&self) -> usize {
        self.players.len()
    }

    /// Tiles out of view whose file is known to be still or broken.
    pub fn settled_tiles(&self) -> usize {
        self.settled.len()
    }

    /// Dropped pictures whose textures wait for [`Self::drawn`].
    pub fn retired_pictures(&self) -> usize {
        self.retired.len()
    }

    /// Decode tasks that run.
    pub fn decoding(&self) -> usize {
        self.running
    }

    /// The time decode tasks have taken so far on the background threads, and the
    /// frames they decoded.
    pub fn decode_work(&self) -> (Duration, u64) {
        (
            Duration::from_nanos(self.decode_nanos.load(Ordering::Relaxed)),
            self.decoded_frames,
        )
    }

    /// How many animations keep their whole cycle and how many stream.
    pub fn modes(&self) -> (usize, usize) {
        self.players
            .values()
            .filter(|player| player.phase == Phase::Playing)
            .fold((0, 0), |(whole, stream), player| match player.choice {
                CycleChoice::Whole => (whole + 1, stream),
                CycleChoice::Stream => (whole, stream + 1),
            })
    }

    /// Whether a wake of the clock is pending.
    pub fn has_timer(&self) -> bool {
        self.timer.is_some()
    }

    /// The window is being drawn: the textures of dropped frames leave its atlas, and
    /// the clock, which waited for this frame, may wake again. Returns whether a frame
    /// of an animation changed since the window last drew: such a frame alone is no
    /// work for the E2E control surface. Call it from a view's render.
    pub fn drawn(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        for picture in self.retired.drain(..) {
            cx.drop_image(picture, Some(window));
        }
        let changed = std::mem::take(&mut self.changed);
        if !self.drawn {
            self.drawn = true;
            self.pump(cx);
            self.arm(cx);
        }
        changed
    }

    /// Arms the one timer of the clock at the earliest due frame, unless a frame the
    /// last wake changed waits to be drawn.
    fn arm(&mut self, cx: &mut Context<Self>) {
        if !self.drawn {
            return;
        }
        let now = self.now(cx);
        let Some(at) = self.schedule.next_wake(now) else {
            self.timer = None;
            self.timer_at = None;
            return;
        };
        if self.timer.is_some() && self.timer_at == Some(at) {
            return;
        }
        self.timer_at = Some(at);
        let delay = at.saturating_sub(now);
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |animations, cx| animations.tick(cx)).ok();
        }));
    }

    /// The clock woke: every animation moves to the frame it should show.
    fn tick(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        self.timer_at = None;
        let now = self.now(cx);
        let changes = self.schedule.advance(now);
        self.trim(cx);
        self.release_finished();
        if !changes.is_empty() {
            if self.players.iter().any(|(owner, player)| {
                matches!(owner, Owner::Tile(_))
                    && changes.iter().any(|change| change.id == player.id)
            }) {
                self.tile_epoch = self.tile_epoch.wrapping_add(1);
            }
            self.changed = true;
            self.drawn = false;
            cx.notify();
        }
        self.pump(cx);
        self.arm(cx);
    }

    /// A stream gives back the frames before the one it shows, and a frame that
    /// waited for their room takes it.
    fn trim(&mut self, cx: &mut Context<Self>) {
        self.give_back();
        let waiting: Vec<Owner> = self
            .players
            .iter()
            .filter(|(_, player)| player.pending.is_some())
            .map(|(owner, _)| *owner)
            .collect();
        for owner in waiting {
            if let Some(pending) = self
                .players
                .get_mut(&owner)
                .and_then(|player| player.pending.take())
            {
                self.take_in(owner, pending, cx);
            }
        }
    }

    fn give_back(&mut self) {
        for player in self.players.values_mut() {
            if player.choice != CycleChoice::Stream {
                continue;
            }
            let keep = self.schedule.keep_from(player.id);
            while player
                .singles
                .front()
                .is_some_and(|(sequence, _)| *sequence < keep)
            {
                if let Some((_, picture)) = player.singles.pop_front() {
                    self.budget.refund(player.id, player.frame_bytes);
                    self.retired.push(picture);
                }
            }
        }
    }

    /// Animations that rest on their last frame keep that frame only: no file, no
    /// decoder (a tile's is no longer counted against [`TILE_DECODER_BUDGET`]), no
    /// frame decoded ahead and no frame waiting for room. A decode that runs keeps
    /// its decoder until it comes back, and gives it up then.
    fn release_finished(&mut self) {
        for player in self.players.values_mut() {
            if player.phase != Phase::Playing || !self.schedule.is_finished(player.id) {
                continue;
            }
            player.source = None;
            player.reopen = false;
            if !player.busy {
                player.decoder = false;
            }
            if let Some(pending) = player.pending.take() {
                self.retired.push(pending.picture);
            }
            if player.cycle {
                continue;
            }
            let Some(shown) = self.schedule.shown(player.id) else {
                continue;
            };
            while player
                .singles
                .back()
                .is_some_and(|(sequence, _)| *sequence > shown)
            {
                if let Some((_, picture)) = player.singles.pop_back() {
                    self.budget.refund(player.id, player.frame_bytes);
                    self.retired.push(picture);
                }
            }
        }
    }

    /// Whether `player` has a frame to decode now.
    fn wants_work(&self, player: &Player) -> bool {
        if player.busy || !player.playing || player.pending.is_some() {
            return false;
        }
        match player.phase {
            Phase::Opening => true,
            // Still: the first frame is all there is to decode.
            Phase::Playing if self.schedule.is_still() => false,
            Phase::Playing if player.source.is_some() || player.reopen => match player.choice {
                CycleChoice::Whole => !player.cycle,
                CycleChoice::Stream => self.schedule.wants_frame(player.id),
            },
            _ => false,
        }
    }

    /// Starts decodes while there is room for them, the lightbox's first.
    fn pump(&mut self, cx: &mut Context<Self>) {
        self.retry_declined();
        while self.running < self.parallel {
            let next = self
                .players
                .iter()
                .filter(|(_, player)| self.wants_work(player))
                .min_by_key(|(owner, player)| (owner.priority(), player.order, player.id))
                .map(|(owner, _)| *owner);
            let Some(owner) = next else {
                break;
            };
            self.start(owner, cx);
        }
    }

    /// Tiles in view whose decoder found no room open again once the room they need
    /// is free: the decoders of animations that keep their whole cycle, or rest on
    /// their last frame, are given back after their first play, so a tile further
    /// down the grid would otherwise show its thumbnail until it left the view.
    fn retry_declined(&mut self) {
        let free = self
            .decoder_budget
            .saturating_sub(self.tile_decoder_bytes());
        for player in self.players.values_mut() {
            if player.declined && player.playing && !player.busy && player.declined_need <= free {
                player.declined = false;
                player.phase = Phase::Opening;
                player.choice = CycleChoice::Whole;
                player.decoded = 0;
                player.cycle = false;
            }
        }
    }

    fn start(&mut self, owner: Owner, cx: &mut Context<Self>) {
        // The room a tile's decoder opened anew may take (`Self::take_frame` asks
        // again once the frame is back, as decodes run side by side); the lightbox's
        // decoder has no cap of its own.
        let room = match owner {
            Owner::Tile(_) => self
                .decoder_budget
                .saturating_sub(self.tile_decoder_bytes()),
            Owner::Lightbox => usize::MAX,
        };
        let Some(player) = self.players.get_mut(&owner) else {
            return;
        };
        player.busy = true;
        player.reopen = false;
        self.running += 1;
        let id = player.id;
        let spent = self.decode_nanos.clone();
        let timed = move |work: Box<dyn FnOnce() -> Option<Outcome> + Send>| {
            let started = Instant::now();
            let outcome = guarded(work).unwrap_or(Outcome::Failed);
            let nanos = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
            spent.fetch_add(nanos, Ordering::Relaxed);
            outcome
        };
        let task = match player.source.take() {
            None => {
                // A decoder opened anew asks for its room again (`Self::take_frame`).
                player.decoder = false;
                let (path, area, fit) = (player.path.clone(), player.area, player.fit);
                cx.background_spawn(async move {
                    timed(Box::new(move || {
                        match FrameSource::open_within(&path, area, fit, room) {
                            Opened::Source(source) => Some(step(source, false)),
                            Opened::NoRoom { needed } => Some(Outcome::Declined { needed }),
                            Opened::Refused => None,
                        }
                    }))
                })
            }
            Some(source) => {
                let stream = player.choice == CycleChoice::Stream;
                cx.background_spawn(
                    async move { timed(Box::new(move || Some(step(source, stream)))) },
                )
            }
        };
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            this.update(cx, |animations, cx| {
                animations.stepped(owner, id, outcome, cx)
            })
            .ok();
        })
        .detach();
    }

    /// A decode task came back.
    fn stepped(&mut self, owner: Owner, id: AnimationId, outcome: Outcome, cx: &mut Context<Self>) {
        self.running = self.running.saturating_sub(1);
        let current = self
            .players
            .get(&owner)
            .is_some_and(|player| player.id == id);
        if current {
            if let Some(player) = self.players.get_mut(&owner) {
                player.busy = false;
            }
            match outcome {
                Outcome::Frame {
                    source,
                    frame,
                    replayed,
                } => {
                    self.decoded_frames += 1;
                    self.take_frame(owner, source, frame, replayed, cx)
                }
                Outcome::End => self.end_of_play(owner, cx),
                Outcome::Declined { needed } => self.decline(owner, needed, cx),
                Outcome::Failed => self.failed(owner, cx),
            }
            self.release_finished();
            self.release_idle_tile(owner);
        }
        self.pump(cx);
        self.arm(cx);
    }

    fn take_frame(
        &mut self,
        owner: Owner,
        source: FrameSource,
        frame: AnimationFrame,
        replayed: bool,
        cx: &mut Context<Self>,
    ) {
        let now = self.now(cx);
        if matches!(owner, Owner::Tile(_)) {
            // A tile keeps its decoder between frames only if it has room.
            let held = self.tile_decoder_bytes();
            let Some(player) = self.players.get_mut(&owner) else {
                return;
            };
            if player.playing && !player.decoder {
                let bytes = source.decoder_bytes();
                if held.saturating_add(bytes) > self.decoder_budget {
                    drop(source);
                    self.decline(owner, bytes, cx);
                    return;
                }
                player.decoder = true;
                player.decoder_bytes = bytes;
            }
        }
        let playing = self.sharing();
        let Some(player) = self.players.get_mut(&owner) else {
            return;
        };
        let id = player.id;
        if player.phase == Phase::Opening {
            player.phase = Phase::Playing;
            player.canvas = source.info().canvas;
            player.pixels = frame.pixels;
            player.border = frame.border;
            player.frame_bytes = frame.bytes();
            self.schedule.add(id, source.info().plays, now);
            if !player.playing {
                // Paused while its first frame was decoded.
                self.schedule.pause(id, now);
            }
        }
        let bytes = frame.bytes();
        let delay = frame.delay;
        let Some(picture) = picture_of(frame.bitmap) else {
            self.failed(owner, cx);
            return;
        };
        if let Some(player) = self.players.get_mut(&owner) {
            // A paused animation keeps no decoder (`Self::pause`).
            player.source = player.playing.then_some(source);
        }
        // A first play that outgrows its share streams from here on: the frames it
        // has shown go back before this one is charged.
        if self
            .players
            .get(&owner)
            .is_some_and(|player| player.choice == CycleChoice::Whole)
            && CycleChoice::of(self.budget.of(id) + bytes, self.budget.share(playing))
                == CycleChoice::Stream
        {
            if let Some(player) = self.players.get_mut(&owner) {
                player.choice = CycleChoice::Stream;
            }
            self.give_back();
        }
        self.take_in(
            owner,
            Pending {
                picture,
                bytes,
                delay,
                replayed,
            },
            cx,
        );
    }

    /// How many animations the budget is shared among: every one that is to play,
    /// also those whose first frame is still on its way, but not a still picture, a
    /// file that could not be decoded or an animation that rests on its last frame,
    /// which hold no frames of the budget (or keep the one they show).
    fn sharing(&self) -> usize {
        self.players
            .values()
            .filter(|player| {
                player.playing
                    && match player.phase {
                        Phase::Opening => true,
                        Phase::Playing => !self.schedule.is_finished(player.id),
                        _ => false,
                    }
            })
            .count()
    }

    /// Charges a decoded frame to the budget and hands it to the clock; one that
    /// finds no room waits ([`Player::pending`]).
    fn take_in(&mut self, owner: Owner, pending: Pending, cx: &mut Context<Self>) {
        let Some((id, playing)) = self
            .players
            .get(&owner)
            .map(|player| (player.id, player.playing))
        else {
            return;
        };
        let mut evicted = self.budget.charge(id, pending.bytes);
        if evicted.is_none() && !playing {
            // An animation that does not play waits for no room: it starts again
            // when it plays again (`Self::play`).
            self.retired.push(pending.picture);
            self.release_idle_tile(owner);
            return;
        }
        if evicted.is_none() {
            let playing = self.sharing();
            if self.shrink_cycles(playing) {
                evicted = self.budget.charge(id, pending.bytes);
            }
        }
        let Some(evicted) = evicted else {
            if let Some(player) = self.players.get_mut(&owner) {
                player.pending = Some(pending);
            }
            return;
        };
        if !playing {
            // A frame decoded for an animation that was paused meanwhile: `charge`
            // holds what it charges, and the frames of one that does not play stay
            // free to give to another (`Self::pause`).
            self.budget.hold(id, false);
        }
        for other in evicted {
            self.evicted(other, cx);
        }
        // A stream reached the end of its first play when its decoder read the file
        // again: a file of one frame is a still picture, as for a whole cycle
        // (`Self::end_of_play`), and is not decoded again on every tick.
        if pending.replayed
            && self.schedule.frame_count(id).is_none()
            && self.schedule.end_of_play(id) <= 1
        {
            self.retired.push(pending.picture);
            self.settle_still(owner, cx);
            return;
        }
        let Some(player) = self.players.get_mut(&owner) else {
            return;
        };
        if self.schedule.frame_count(id).is_some() {
            self.schedule.push_repeat(id);
        } else {
            self.schedule.push_frame(id, pending.delay);
        }
        player.singles.push_back((player.decoded, pending.picture));
        player.decoded += 1;
    }

    /// Whole cycles of animations that play and hold more than their share of
    /// `playing` (more animations play than when they were kept) become streams: the
    /// frames before the one shown go back at once, the others once they were shown,
    /// and the next play reads the file again. A first play whose decode runs is left
    /// for the next time a frame finds no room. Returns whether one became a stream.
    fn shrink_cycles(&mut self, playing: usize) -> bool {
        let share = self.budget.share(playing);
        let mut shrunk = false;
        for player in self.players.values_mut() {
            if !player.playing
                || player.busy
                || player.choice != CycleChoice::Whole
                || self.budget.of(player.id) <= share
            {
                continue;
            }
            player.choice = CycleChoice::Stream;
            shrunk = true;
            if player.cycle {
                // Its frames are those of the first play; the clock counts on over
                // every play, so they take the places of the play shown now, and the
                // decoder delivers the play after it.
                let id = player.id;
                let count = self
                    .schedule
                    .frame_count(id)
                    .unwrap_or(player.singles.len())
                    .max(1) as u64;
                let play = self.schedule.shown(id).unwrap_or(0) / count;
                for (sequence, _) in player.singles.iter_mut() {
                    *sequence += play * count;
                }
                player.cycle = false;
                player.decoded = (play + 1) * count;
                player.reopen = true;
                self.schedule.drop_cycle(id, player.decoded);
            }
        }
        if shrunk {
            self.give_back();
        }
        shrunk
    }

    /// The first play of a whole cycle ended: its frames are held for every later play
    /// as they are, so nothing is copied and no texture is made again.
    fn end_of_play(&mut self, owner: Owner, cx: &mut Context<Self>) {
        let Some(player) = self.players.get_mut(&owner) else {
            return;
        };
        let id = player.id;
        player.source = None;
        if player.phase == Phase::Opening {
            player.phase = Phase::Failed;
            return;
        }
        let count = match self.schedule.frame_count(id) {
            Some(count) => count,
            None => self.schedule.end_of_play(id),
        };
        if count <= 1 {
            self.settle_still(owner, cx);
            return;
        }
        if player.choice == CycleChoice::Whole && player.singles.len() == count {
            player.cycle = true;
            self.schedule.hold_cycle(id);
        }
    }

    /// A file of one frame: its owner shows its still picture without us. The player
    /// stays while its tile is in view, and its path once it left
    /// (`Animations::settled`), so that the grid does not open the file again; it
    /// holds no frame, no decoder and no share of the budget.
    fn settle_still(&mut self, owner: Owner, cx: &mut Context<Self>) {
        let Some(player) = self.players.get_mut(&owner) else {
            return;
        };
        let id = player.id;
        player.phase = Phase::Still;
        player.source = None;
        player.reopen = false;
        player.cycle = false;
        let pictures: Vec<Picture> = player
            .singles
            .drain(..)
            .map(|(_, picture)| picture)
            .chain(player.pending.take().map(|pending| pending.picture))
            .collect();
        self.retired.extend(pictures);
        self.schedule.remove(id);
        self.budget.forget(id);
        self.changed = true;
        if matches!(owner, Owner::Tile(_)) {
            self.tile_epoch = self.tile_epoch.wrapping_add(1);
        }
        cx.notify();
    }

    /// A tile's decoder found no room for its `needed` bytes: the tile shows its
    /// thumbnail, and its frames go back. It tries again once that much room is free
    /// ([`Self::retry_declined`]), or once it has left the view and comes back
    /// (`Self::release_idle_tile` does not remember it as settled).
    fn decline(&mut self, owner: Owner, needed: usize, cx: &mut Context<Self>) {
        let Some(player) = self.players.get_mut(&owner) else {
            return;
        };
        let id = player.id;
        player.source = None;
        player.reopen = false;
        player.decoder = false;
        player.phase = Phase::Failed;
        player.declined = true;
        player.declined_need = needed;
        player.cycle = false;
        let pictures: Vec<Picture> = player
            .singles
            .drain(..)
            .map(|(_, picture)| picture)
            .chain(player.pending.take().map(|pending| pending.picture))
            .collect();
        self.retired.extend(pictures);
        self.schedule.remove(id);
        self.budget.forget(id);
        self.changed = true;
        if matches!(owner, Owner::Tile(_)) {
            self.tile_epoch = self.tile_epoch.wrapping_add(1);
        }
        cx.notify();
    }

    fn failed(&mut self, owner: Owner, cx: &mut Context<Self>) {
        let Some(player) = self.players.get_mut(&owner) else {
            return;
        };
        player.source = None;
        if player.phase == Phase::Opening {
            player.phase = Phase::Failed;
            if matches!(owner, Owner::Tile(_)) {
                self.tile_epoch = self.tile_epoch.wrapping_add(1);
            }
            cx.notify();
        }
    }

    /// The budget took the frames of an animation that does not play: it is opened
    /// again when it plays again.
    fn evicted(&mut self, id: AnimationId, cx: &mut Context<Self>) {
        let owner = self
            .players
            .iter()
            .find(|(_, player)| player.id == id)
            .map(|(owner, _)| *owner);
        if let Some(owner) = owner {
            if let Some(player) = self.players.remove(&owner) {
                self.schedule.remove(player.id);
                self.retired
                    .extend(player.singles.into_iter().map(|(_, picture)| picture));
                if let Some(pending) = player.pending {
                    self.retired.push(pending.picture);
                }
                if matches!(owner, Owner::Tile(_)) {
                    self.changed = true;
                    self.tile_epoch = self.tile_epoch.wrapping_add(1);
                    cx.notify();
                }
            }
        }
    }
}
