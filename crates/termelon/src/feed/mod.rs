//! Scrolling for long, live feeds such as a streaming transcript.
//!
//! A [`Feed`] stores an ordered list of items with heights in whole rows. It tracks the reader's
//! place by item, row within the item, and row in the viewport rather than by distance from the
//! start. Adding, removing, or expanding an item off screen leaves the visible rows in place. Even
//! while following the end, the feed records the reader's position in the last frame so a scroll
//! up starts there.
//!
//! An item's height is an estimate until measured at the current width and font. [`Feed::layout`]
//! positions visible items and measures only the items it crosses. Estimates affect only
//! scrollbar size, seeks, and scrolls beyond the exact limit. Use [`Feed::sweep`] in idle time to
//! replace estimates with exact heights.
//!
//! A width change invalidates all measurements without visiting each item. A mark from
//! [`Measure`] identifies the content of a row so the reader can keep the same text in view.
//!
//! Report new rows at the end of an item with [`Change::Appended`] and other changes with
//! [`Change::Reflowed`]. Use [`Feed::set_height`] if you already know the new height without
//! measuring.
//!
//! ```
//! use termelon::feed::{Change, Feed, Measure};
//!
//! /// Items whose heights are known, one entry each.
//! struct Heights(Vec<u32>);
//!
//! impl Measure<usize> for Heights {
//!     fn height(&mut self, key: &usize) -> u32 {
//!         self.0[*key]
//!     }
//! }
//!
//! let mut heights = Heights(vec![3; 100]);
//! let mut feed = Feed::new();
//! let ids: Vec<_> = (0..100).map(|key| feed.push(key, 1)).collect();
//!
//! // Start at the end and scroll up one screen.
//! let frame = feed.layout(10, &mut heights);
//! assert!(frame.following);
//! feed.scroll_by(-10);
//! let frame = feed.layout(10, &mut heights);
//! let top = frame.items[0];
//!
//! // The top row stays in place when an item above it grows.
//! heights.0[5] = 40;
//! feed.changed(ids[5], Change::Reflowed);
//! let frame = feed.layout(10, &mut heights);
//! assert_eq!(frame.items[0], top);
//! assert!(!frame.following);
//! ```

mod index;
#[cfg(test)]
mod tests;

use core::cmp::Ordering;
use core::fmt;

use index::{Cur, Index};

/// An item's id. The calls that add an item give it, and every later call about the item takes
/// it. The id of an item that was removed finds nothing. An id belongs to the feed that gave it,
/// and another feed may take it for one of its own items.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ItemId {
    slot: u32,
    generation: u32,
}

/// Measures a feed's items at the current geometry, for [`Feed::layout`] and [`Feed::sweep`].
pub trait Measure<K> {
    /// The item's exact height.
    fn height(&mut self, key: &K) -> u32;

    /// Returns a mark for the content of `row` that survives a new layout. For example, use the
    /// starting byte offset in the source. Marks should increase down the item. The default
    /// returns `None` to keep the row number instead. The same row number may show different text
    /// after a width change.
    fn mark_at(&mut self, _key: &K, _row: u32) -> Option<u64> {
        None
    }

    /// The row the content `mark` names is on now.
    fn resolve(&mut self, _key: &K, _mark: u64) -> Option<u32> {
        None
    }
}

/// The reader's position. It's exact after layout. A change that moves the reader (for example,
/// removing their item) leaves an approximate position until the next layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Anchor {
    /// At the end, staying there as the feed grows.
    Follow,
    /// The row `offset` of the item `item` is on the viewport's row `row`.
    #[non_exhaustive]
    At {
        /// The item.
        item: ItemId,
        /// The row of the item.
        offset: u32,
        /// The viewport's row it's on, 0 after a layout.
        row: i64,
        /// The mark that keeps the same text at the top when the item's rows change.
        mark: Option<u64>,
    },
}

/// An item the viewport shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Placed {
    /// The item.
    pub item: ItemId,
    /// The viewport row of its top, negative when its first rows are above the viewport.
    pub y: i64,
    /// Its height, exact.
    pub height: u32,
}

/// Why a layout put the reader's row somewhere other than where it was, or where the scroll
/// asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// The reader's row is where it was, or where the scroll put it.
    #[default]
    Kept,
    /// The feed's start reached the viewport's top.
    ClampedStart,
    /// The feed's end reached the viewport's bottom.
    ClampedEnd,
    /// The feed is shorter than the viewport.
    Short,
    /// The reader's item was removed, and a neighbour took its place.
    Replaced,
    /// The scroll was longer than [`Feed::set_exact_limit`] allows, and landed by hints.
    Approximate,
}

/// What a viewport shows, from [`Feed::layout`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Placement {
    /// The items on screen, top to bottom, the first starting at or above row 0.
    pub items: Vec<Placed>,
    /// Blank rows between the feed's end and the viewport's bottom.
    pub gap: u32,
    /// Whether the reader follows the end.
    pub following: bool,
    /// How many items the layout measured.
    pub measured: u32,
    /// Where the reader's row went.
    pub outcome: Outcome,
    /// How far the frame's scroll moved the lines, up when positive as [`Feed::scroll_by`]
    /// counts, and 0 where it moved none, as at the start or the end. A scroll longer than the
    /// exact limit gives it by the heights known so far.
    pub scrolled: i64,
}

/// How an item changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Change {
    /// Content came at its end, so the rows it had keep their numbers.
    Appended,
    /// The rows changed in some other way (for example, after folding or reparsing).
    Reflowed,
}

/// The feed's height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Extent {
    /// The rows of every item, by the heights known so far.
    pub total: u64,
    /// Whether every item was measured at the current geometry.
    pub exact: bool,
}

/// One end of a selection. It names content rather than a screen row, so it keeps its text
/// across a new layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Point {
    /// The item.
    pub item: ItemId,
    /// The mark of the row, from [`Measure::mark_at`].
    pub mark: Option<u64>,
    /// The row of the item, for an item without marks.
    pub row: u32,
    /// The column in the row.
    pub column: u32,
}

impl Point {
    /// Creates a point at `column` in the row identified by `mark`. Uses `row` for an item
    /// without marks.
    pub fn new(item: ItemId, mark: Option<u64>, row: u32, column: u32) -> Self {
        Self {
            item,
            mark,
            row,
            column,
        }
    }
}

/// The reader's place, the row `offset` of the item on the viewport's row `row`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    item: ItemId,
    offset: u32,
    row: i64,
    /// The mark that keeps the row's text in view when the item's rows change.
    mark: Option<u64>,
    /// The viewport's height the place was laid out at, `None` for a place a call gave.
    seen: Option<u32>,
    /// The rows of items removed since the last layout between the item and the one before
    /// it, which is that much higher.
    gone: u32,
    /// The blank rows below the end in the frame it was laid out in.
    blank: u32,
}

impl Place {
    /// The place a call gives, with no mark.
    fn at(item: ItemId, offset: u32, row: i64) -> Self {
        Self {
            item,
            offset,
            row,
            mark: None,
            seen: None,
            gone: 0,
            blank: 0,
        }
    }

    /// Adjusts the reader's position while following the end in a viewport of `viewport` rows.
    /// `limit` caps the gap and `start` indicates that the start of the feed is visible.
    ///
    /// A shorter viewport consumes blank rows first and moves the content up by the remaining
    /// difference. A taller viewport restores up to `back` rows of earlier upward movement. Extra
    /// height becomes blank rows unless the gap exceeds the limit. Then the content moves down
    /// with the bottom of the viewport.
    fn following(self, viewport: u32, back: u32, limit: u32, start: bool) -> Self {
        let seen = self.seen.unwrap_or(viewport);
        let moved = if viewport < seen {
            -i64::from((seen - viewport).saturating_sub(self.blank))
        } else if start {
            0
        } else {
            let grown = viewport - seen;
            let back = back.min(grown);
            let blank = self.blank.saturating_add(grown - back);
            if blank <= limit && blank < viewport {
                i64::from(back)
            } else {
                i64::from(grown)
            }
        };
        Self {
            row: self.row.saturating_add(moved),
            seen: None,
            ..self
        }
    }
}

/// A layout's viewport, and what its height changed since the last layout.
#[derive(Clone, Copy)]
struct Size {
    viewport: u32,
    /// The rows a taller viewport gives back of those shorter ones moved a follower's rows up.
    back: u32,
    /// The rows it gained.
    grown: u32,
    /// The rows it lost.
    shrunk: u32,
}

/// An ordered list of items with their heights and the reader's position. [`Measure`] receives
/// the application's key `K` for each item.
pub struct Feed<K> {
    index: Index<K>,
    /// The reader's place, the top row of the last frame or where a call put it. `None` while
    /// following puts the end on the viewport's last row.
    place: Option<Place>,
    /// Whether the reader follows the end, from `place` when there is one.
    following: bool,
    /// The scroll asked for since the last layout, down when positive.
    pending: i64,
    /// The reader's item was removed since the last layout.
    replaced: bool,
    /// The reader's place came from a jump since the last layout, a removal, or a seek, so the
    /// end comes down to the viewport's last row if it's above it.
    settle: bool,
    /// The place's rows may have changed since the last layout, so its mark is resolved.
    resolve: bool,
    /// The reader asked to follow from their place since the last layout, so where the end
    /// shows, their rows stay, following or not.
    resume: bool,
    /// The most rows a scroll measures its way across.
    exact_limit: Option<u64>,
    /// The most blank rows kept below the end while following.
    gap_limit: u32,
    /// The number of rows the content moved up as the viewport shrank since following began. A
    /// taller viewport restores these rows first.
    lifted: u32,
    /// The viewport's height at the last layout.
    viewport: Option<u32>,
}

impl<K> fmt::Debug for Feed<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Feed")
            .field("len", &self.len())
            .field("anchor", &self.anchor())
            .field("extent", &self.extent())
            .finish_non_exhaustive()
    }
}

impl<K> Default for Feed<K> {
    fn default() -> Self {
        Self::new()
    }
}

/// The rows from an item's top on `top`, at or above the viewport's first row, to that row.
fn rows_above(top: i64) -> u32 {
    u32::try_from(top.saturating_neg()).unwrap_or(0)
}

impl<K> Feed<K> {
    /// An empty feed, following its end.
    pub fn new() -> Self {
        Self {
            index: Index::new(),
            place: None,
            following: true,
            pending: 0,
            replaced: false,
            settle: false,
            resolve: false,
            resume: false,
            exact_limit: None,
            gap_limit: 0,
            lifted: 0,
            viewport: None,
        }
    }

    /// How many items it has.
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// Whether it has no items.
    pub fn is_empty(&self) -> bool {
        self.index.len() == 0
    }

    /// Whether the item is in the feed.
    pub fn contains(&self, item: ItemId) -> bool {
        self.index.locate(item).is_some()
    }

    /// The item's key.
    pub fn key(&self, item: ItemId) -> Option<&K> {
        self.index.locate(item).map(|cur| self.index.key(cur))
    }

    /// The first item.
    pub fn first(&self) -> Option<ItemId> {
        self.index.first().map(|cur| self.index.id(cur))
    }

    /// The last item.
    pub fn last(&self) -> Option<ItemId> {
        self.index.last().map(|cur| self.index.id(cur))
    }

    /// The item after this one.
    pub fn next(&self, item: ItemId) -> Option<ItemId> {
        let cur = self.index.next(self.index.locate(item)?)?;
        Some(self.index.id(cur))
    }

    /// The item before this one.
    pub fn prev(&self, item: ItemId) -> Option<ItemId> {
        let cur = self.index.prev(self.index.locate(item)?)?;
        Some(self.index.id(cur))
    }

    /// Adds an item at the end, counted at `hint` rows until it's measured.
    pub fn push(&mut self, key: K, hint: u32) -> ItemId {
        self.index.push(key, hint)
    }

    /// Adds an item at the start.
    pub fn push_front(&mut self, key: K, hint: u32) -> ItemId {
        match self.index.first() {
            Some(cur) => self.index.insert(cur, key, hint),
            None => self.index.push(key, hint),
        }
    }

    /// Adds an item before the item `before`, or at the end when that isn't in the feed.
    pub fn insert_before(&mut self, before: ItemId, key: K, hint: u32) -> ItemId {
        match self.index.locate(before) {
            Some(cur) => self.index.insert(cur, key, hint),
            None => self.index.push(key, hint),
        }
    }

    /// Removes the item and returns its key. If the reader's row belonged to this item, the next
    /// item replaces it. While following the end, that item stays in place.
    ///
    /// For a reader above the end, the replacement starts where the removed item started or at
    /// the top of the viewport if the removed item started above it. If there is no next item,
    /// the end moves down to the last row. The next layout reports [`Outcome::Replaced`].
    pub fn remove(&mut self, item: ItemId) -> Option<K> {
        let cur = self.index.locate(item)?;
        let height = self.index.height(cur);
        if let Some(place) = self.place
            && place.item != item
            && self
                .index
                .next(cur)
                .is_some_and(|next| self.index.id(next) == place.item)
        {
            self.place = Some(Place {
                gone: place.gone.saturating_add(height),
                ..place
            });
        }
        if let Some(place) = self.place
            && place.item == item
        {
            let offset = place.offset.min(height.saturating_sub(1));
            let top = place.row.saturating_sub(i64::from(offset));
            let neighbour = if let Some(next) = self.index.next(cur) {
                let row = if self.following {
                    top.saturating_add(i64::from(height))
                } else {
                    top.max(0)
                };
                Some((next, 0, row, place.gone.saturating_add(height)))
            } else {
                // The item before it that has rows, its last row just above where it started,
                // and above the rows removed between them.
                let mut prev = self.index.prev(cur);
                while let Some(at) = prev
                    && self.index.is_fresh(at)
                    && self.index.height(at) == 0
                {
                    prev = self.index.prev(at);
                }
                let row = top.saturating_sub(1).saturating_sub(i64::from(place.gone));
                prev.map(|prev| (prev, u32::MAX, row, 0))
            };
            self.place = neighbour.map(|(next, offset, row, gone)| Place {
                seen: place.seen,
                gone,
                ..Place::at(self.index.id(next), offset, row)
            });
            if self.place.is_none() {
                self.following = true;
            } else if !self.following {
                self.replaced = true;
                self.settle = true;
            }
            self.resolve = false;
        }
        Some(self.index.remove(cur))
    }

    /// Says that an item's height may have changed. It counts its old height until it's
    /// measured again.
    pub fn changed(&mut self, item: ItemId, change: Change) {
        let Some(cur) = self.index.locate(item) else {
            return;
        };
        self.index.invalidate(cur);
        // (Rows that came at the end leave the rows before them as they were, so the reader's
        // row number still holds.)
        if change == Change::Reflowed && self.place.is_some_and(|place| place.item == item) {
            self.resolve = true;
        }
    }

    /// Sets an exact height without measuring the item. For example, the application may know the
    /// output grew by one line. This counts as [`Change::Appended`].
    pub fn set_height(&mut self, item: ItemId, height: u32) {
        if let Some(cur) = self.index.locate(item) {
            self.index.set(cur, height);
        }
    }

    /// Counts an item at `hint` rows until it's measured, as an estimate from its owner. A
    /// height measured at the current geometry stays.
    pub fn set_hint(&mut self, item: ItemId, hint: u32) {
        if let Some(cur) = self.index.locate(item) {
            self.index.set_hint(cur, hint);
        }
    }

    /// Marks all heights as estimates after a change of width, font, or scale. Each item keeps its
    /// old height until measured again. Only the index leaves are visited (one per 64 items).
    /// While following, the end returns to the last row of the viewport.
    pub fn set_geometry(&mut self) {
        self.index.bump_epoch();
        if self.following {
            self.place = None;
        }
        self.resolve = self.place.is_some();
    }

    /// Scrolls by `rows` at the next layout. Positive values scroll down until the end reaches
    /// the last row of the viewport. If the end is already above that row, scrolling down moves
    /// nothing. Scrolling down to the end follows it from there like
    /// [`follow_in_place`](Self::follow_in_place).
    ///
    /// Scrolling up stops following if it moves even one line, whether or not the end is still
    /// visible. The lines the reader scrolled back to stay in place as new content arrives. If
    /// nothing moves because the start is already visible, the reader keeps following.
    /// [`Placement::scrolled`] reports how far the lines moved.
    pub fn scroll_by(&mut self, rows: i64) {
        self.pending = self.pending.saturating_add(rows);
    }

    /// Goes to the end and follows it, with the end on the viewport's last row.
    pub fn follow(&mut self) {
        if !self.following {
            self.lifted = 0;
        }
        self.following = true;
        self.pending = 0;
        self.replaced = false;
        self.settle = false;
        self.place = None;
        self.resolve = false;
        self.resume = false;
    }

    /// Requests that the next layout follow the end from the current position. If the end is
    /// visible, the rows stay in place and any blank rows below the end remain. If the end is out
    /// of sight, this goes to the end like [`follow`](Self::follow).
    ///
    /// When the gap exceeds the limit, following would move the end down. The reader stays above
    /// the end instead. Once new content reduces the gap to within the limit, scrolling down
    /// starts following.
    ///
    /// If your application holds the view still during a mouse press, call this on release.
    pub fn follow_in_place(&mut self) {
        self.resume |= !self.following;
        self.pending = 0;
        self.replaced = false;
        self.settle = false;
    }

    /// Stops following and keeps the rows where the last layout placed them. Use this to hold the
    /// view still during a mouse press. Before the first layout, after [`follow`](Self::follow),
    /// or after a geometry change, there's no position to keep and the reader continues
    /// following.
    pub fn stay(&mut self) {
        if self.place.is_some() {
            self.following = false;
            self.resume = false;
        }
    }

    /// Goes to the start. A reader who follows with the start on the top row already moves
    /// nothing, and follows on.
    pub fn scroll_to_start(&mut self) {
        if self.following
            && let Some(place) = self.place
            && (place.offset, place.row) == (0, 0)
            && self
                .index
                .locate(place.item)
                .is_some_and(|cur| self.index.offset_of(cur) == 0)
        {
            self.pending = 0;
            return;
        }
        if let Some(first) = self.first() {
            self.place(first, 0, 0);
        }
    }

    /// Places item row `offset` on viewport row `row` like [`place`](Self::place). If this leaves
    /// rows hidden above and blank rows below the end, the end moves down to the last row as
    /// after a [`seek`](Self::seek). Use this to start another view at the reader's current
    /// block.
    pub fn place_settled(&mut self, item: ItemId, offset: u32, row: i64) {
        if self.contains(item) {
            self.place(item, offset, row);
            self.settle = true;
        }
    }

    /// Places item row `offset` on viewport row `row` at the next layout instead of applying any
    /// pending scroll. When opening a fold under the pointer, use the clicked row to keep the
    /// line in place. A row below the viewport counts as the first row below it.
    pub fn place(&mut self, item: ItemId, offset: u32, row: i64) {
        if !self.contains(item) {
            return;
        }
        self.place = Some(Place::at(item, offset, row));
        self.following = false;
        self.pending = 0;
        self.replaced = false;
        self.settle = false;
        self.resolve = false;
        self.resume = false;
    }

    /// Seeks to `fraction` of the scrollable height using the heights known so far. Use this when
    /// dragging the scrollbar thumb. If high estimates leave the end above the last row, the end
    /// moves down to that row. A fraction of 1 follows the end.
    pub fn seek(&mut self, fraction: f64, viewport: u32) {
        if fraction >= 1. {
            self.follow();
            return;
        }
        let range = self.index.total().saturating_sub(u64::from(viewport));
        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a share of the height, rounded to a row, between 0 and the height"
        )]
        let target = (fraction.clamp(0., 1.) * range as f64).round() as u64;
        if let Some((cur, within)) = self.index.find(target) {
            let item = self.index.id(cur);
            self.place(item, within, 0);
            self.settle = true;
        }
    }

    /// Sets the maximum distance for an exact scroll. Longer scrolls use the heights known so far
    /// instead of measuring every item crossed and report [`Outcome::Approximate`]. The default
    /// (`None`) measures any distance.
    pub fn set_exact_limit(&mut self, rows: Option<u64>) {
        self.exact_limit = rows;
    }

    /// Sets the maximum number of blank rows below the end while following. When the feed gets
    /// shorter, the rows above it stay in place until content fills the gap. If the gap exceeds
    /// `rows`, the end moves back down to the last viewport row.
    ///
    /// The default of 0 keeps the end on the last row, moving content down as the feed gets
    /// shorter. Use `u32::MAX` to keep the rows in place unless the viewport would otherwise be
    /// empty.
    ///
    /// A shorter viewport uses up blank rows first and moves content up by the remaining
    /// difference. When the viewport grows, it reverses that upward movement. The count starts
    /// over when the reader chooses to follow by scrolling down to the end or calling
    /// [`follow`](Self::follow). Extra height becomes blank rows up to the gap limit. Beyond it,
    /// the rows move down with the bottom of the viewport.
    pub fn set_gap_limit(&mut self, rows: u32) {
        self.gap_limit = rows;
    }

    /// Whether the reader follows the end.
    pub fn is_following(&self) -> bool {
        self.anchor() == Anchor::Follow
    }

    /// Where the reader is.
    pub fn anchor(&self) -> Anchor {
        match self.place {
            Some(place) if !self.following => Anchor::At {
                item: place.item,
                offset: place.offset,
                row: place.row,
                mark: place.mark,
            },
            _ => Anchor::Follow,
        }
    }

    /// The feed's height by the heights known so far.
    pub fn extent(&self) -> Extent {
        Extent {
            total: self.index.total(),
            exact: self.index.all_fresh(),
        }
    }

    /// How far the viewport's top is from the feed's start, by the heights known so far, for a
    /// scrollbar. It's exact once [`extent`](Self::extent) is.
    pub fn offset(&self, viewport: u32) -> u64 {
        let place = self
            .place
            .and_then(|place| Some((place, self.index.locate(place.item)?)));
        let Some((mut place, cur)) = place else {
            return self.index.total().saturating_sub(u64::from(viewport));
        };
        if self.following {
            let start = place.offset == 0 && self.index.offset_of(cur) == 0;
            place = place.following(viewport, self.lifted, self.gap_limit, start);
        }
        let offset = place.offset.min(self.index.height(cur).saturating_sub(1));
        let top =
            i128::from(self.index.offset_of(cur)) + i128::from(offset) - i128::from(place.row);
        u64::try_from(top.max(0)).unwrap_or(u64::MAX)
    }

    /// The item's place in the order, for comparing the ends of a selection.
    pub fn rank(&self, item: ItemId) -> Option<usize> {
        self.index.locate(item).map(|cur| self.index.rank(cur))
    }

    /// Returns the total height after this item using the heights known so far. Use it to count
    /// new lines below the screen.
    pub fn extent_after(&self, item: ItemId) -> Option<u64> {
        let cur = self.index.locate(item)?;
        let end = self.index.offset_of(cur) + u64::from(self.index.height(cur));
        Some(self.index.total().saturating_sub(end))
    }

    /// Compares selection endpoints by item, mark, and column in that order. If either mark is
    /// missing, compares rows instead of marks. Returns `None` if either item is gone.
    pub fn cmp_points(&self, a: &Point, b: &Point) -> Option<Ordering> {
        let by_item = self.rank(a.item)?.cmp(&self.rank(b.item)?);
        let by_row = match (a.mark, b.mark) {
            (Some(x), Some(y)) => x.cmp(&y),
            _ => a.row.cmp(&b.row),
        };
        Some(by_item.then(by_row).then(a.column.cmp(&b.column)))
    }

    /// Measures up to `max` items not yet measured at the current geometry. It starts with the
    /// items nearest the reader and only refines [`extent`](Self::extent). Returns the number
    /// measured. A count below `max` means all heights are exact.
    pub fn sweep(&mut self, max: usize, m: &mut impl Measure<K>) -> usize {
        let near = match self.anchor() {
            Anchor::At { item, .. } => self.index.locate(item),
            _ => self.index.last(),
        };
        let Some(near) = near else {
            return 0;
        };
        let mut done = 0;
        while done < max {
            let Some(cur) = self.index.next_stale(near) else {
                break;
            };
            let height = m.height(self.index.key(cur));
            self.index.set(cur, height);
            done += 1;
        }
        done
    }

    /// Places items in a viewport of `viewport` rows. Applies the scroll requested since the last
    /// layout and measures the items crossed.
    pub fn layout(&mut self, viewport: u32, m: &mut impl Measure<K>) -> Placement {
        let mut placement = Placement::default();
        self.layout_into(viewport, m, &mut placement);
        placement
    }

    /// Runs [`layout`](Self::layout) using the existing storage in `out`.
    pub fn layout_into(&mut self, viewport: u32, m: &mut impl Measure<K>, out: &mut Placement) {
        out.items.clear();
        let mut measured = 0;
        let v = i64::from(viewport);
        let resolve = core::mem::take(&mut self.resolve);
        let mut delta = core::mem::take(&mut self.pending);
        let replaced = core::mem::take(&mut self.replaced);
        let mut settle = core::mem::take(&mut self.settle);
        // (A scroll up asked for after it wins.)
        let resume = core::mem::take(&mut self.resume) && delta >= 0 && self.place.is_some();
        // A taller viewport first gives back what shorter ones moved a follower's rows up.
        let size = {
            let was = self.viewport.unwrap_or(viewport);
            let back = viewport.saturating_sub(was).min(self.lifted);
            self.lifted -= back;
            Size {
                viewport,
                back,
                grown: viewport.saturating_sub(was),
                shrunk: was.saturating_sub(viewport),
            }
        };
        self.viewport = Some(viewport);
        let Some(last) = self.index.last() else {
            self.place = None;
            self.following = true;
            out.gap = viewport;
            out.following = true;
            out.measured = 0;
            out.outcome = Outcome::Short;
            out.scrolled = 0;
            return;
        };
        let mut outcome = if replaced {
            Outcome::Replaced
        } else {
            Outcome::Kept
        };

        // A scroll up while following starts from the last frame's rows. They move with the
        // bottom of the viewport. Scrolling down changes nothing.
        let mut left_follow = false;
        if self.anchor() == Anchor::Follow {
            if delta < 0 {
                let place = if let Some(place) = self.place {
                    let start = place.offset == 0
                        && self
                            .index
                            .locate(place.item)
                            .is_some_and(|cur| self.index.offset_of(cur) == 0);
                    place.following(viewport, size.back, self.gap_limit, start)
                } else {
                    let end = self.place_end(last, v, m, &mut measured);
                    Place::at(self.index.id(end.first), rows_above(end.top), 0)
                };
                self.place = Some(place);
                self.following = false;
                left_follow = true;
            } else {
                delta = 0;
            }
        }
        let down = delta > 0;

        // A scroll down stops where the end reaches the viewport's last row, so the rows never
        // move down to close blank rows below it. (A scroll longer than the exact limit counts
        // the rows below no further than that, and lands by hints when the end is further.)
        let mut stopped = false;
        if down
            && !self.following
            && let Some(place) = self.place
        {
            let cur = self.index.locate(place.item).unwrap_or(last);
            let height = self.exact(cur, m, &mut measured);
            let (offset, _) = self.resolved(cur, place, height, resolve, m);
            let top = place.row.min(v).saturating_sub(i64::from(offset));
            let cap = self.exact_limit.map_or(delta, |limit| {
                delta.min(i64::try_from(limit).unwrap_or(i64::MAX).saturating_add(1))
            });
            let below = self.rows_below(cur, top, v, cap, m, &mut measured);
            if below < cap {
                delta = below;
                stopped = true;
            }
        }

        // A scroll too long to measure across lands by the known heights.
        let mut scrolled = None;
        if let Some(limit) = self.exact_limit
            && !self.following
            && delta.unsigned_abs() > limit
        {
            let from = i128::from(self.offset(viewport));
            let range = i128::from(self.index.total().saturating_sub(u64::from(viewport)));
            let target = (from + i128::from(delta)).clamp(0, range);
            scrolled = Some(i64::try_from(target - from).unwrap_or(0));
            if let Some((cur, within)) = self.index.find(u64::try_from(target).unwrap_or(u64::MAX))
            {
                self.place = Some(Place::at(self.index.id(cur), within, 0));
            }
            delta = 0;
            outcome = Outcome::Approximate;
            settle = true;
        }

        // The reader's mark, while their row doesn't move, and the row it named.
        let mut kept = None;
        let placed = match self.place {
            Some(place) if !self.following => {
                let cur = self.index.locate(place.item).unwrap_or(last);
                let height = self.exact(cur, m, &mut measured);
                if height == 0 {
                    // An item with no rows has no place on screen, so the reader leaves it as
                    // they would leave one that went.
                    settle = true;
                    outcome = Outcome::Replaced;
                }
                let (offset, mark) = self.resolved(cur, place, height, resolve, m);
                if delta == 0
                    && let Some(mark) = mark
                {
                    kept = Some((place.item, offset, mark));
                }
                // The item's top, moved by the scroll. (A row below the viewport counts as the
                // row just below it, so the walk up crosses a viewport at most.)
                let from = place.row.min(v).saturating_sub(i64::from(offset));
                let (first, top, clamped) =
                    self.fill_up(cur, from.saturating_sub(delta), m, &mut measured);
                if clamped {
                    outcome = Outcome::ClampedStart;
                }
                // How far the lines moved, the start stopping a scroll up where it reaches the
                // first row.
                let scrolled = *scrolled.get_or_insert(match delta {
                    0 => 0,
                    _ if clamped => {
                        from.saturating_sub(i64::try_from(self.index.offset_of(cur)).unwrap_or(0))
                    }
                    _ => delta,
                });
                let placed = self.skip_down(first, top, v, m, &mut measured);
                // (Their place is past the end, so none of their rows is left to keep.)
                settle |= placed.past;
                let above = placed.top < 0 || self.index.prev(placed.first).is_some();
                match placed.end {
                    // The reader scrolled down to the end, or asked to follow from where it
                    // shows. They follow from there where following keeps the blank rows below
                    // it, and otherwise stay. (A feed that fits the viewport shows from its
                    // start when followed.)
                    Some(end) if (down || resume) && !settle => {
                        if stopped {
                            outcome = Outcome::ClampedEnd;
                        }
                        let gap = v - end;
                        self.following = gap <= 0 || !above || self.keeps(gap, v);
                        if self.following && down {
                            self.lifted = 0;
                        }
                        placed
                    }
                    // A jump took them to the end, or they asked to follow it from where it's
                    // out of sight, so it comes to the last row.
                    end if resume || (down && end.is_some()) => {
                        if let Some(end) = end
                            && end < v
                            && above
                        {
                            outcome = Outcome::ClampedEnd;
                        }
                        if down {
                            self.lifted = 0;
                        }
                        self.following = true;
                        self.place = None;
                        self.place_end(last, v, m, &mut measured)
                    }
                    // Scrolling up moved no lines because the start was already visible. Keep
                    // following. The reader's position has already moved with the viewport.
                    _ if left_follow && scrolled == 0 => {
                        self.following = true;
                        let size = Size {
                            back: 0,
                            grown: 0,
                            shrunk: 0,
                            ..size
                        };
                        self.place_following(last, size, resolve, m, &mut measured, &mut kept)
                    }
                    // Their place came from a jump, so the end comes down to fill.
                    Some(end) if end < v && above && settle => {
                        outcome = Outcome::ClampedEnd;
                        let (first, top, _) =
                            self.fill_up(placed.first, placed.top + (v - end), m, &mut measured);
                        self.skip_down(first, top, v, m, &mut measured)
                    }
                    // Content went from under a reader who didn't move. Their rows stay, and
                    // the rows below the end are blank.
                    Some(end) => {
                        if end < v && !above && outcome == Outcome::Kept {
                            outcome = Outcome::Short;
                        }
                        placed
                    }
                    None => placed,
                }
            }
            _ => {
                self.following = true;
                self.place_following(last, size, resolve, m, &mut measured, &mut kept)
            }
        };

        // The items on screen, top to bottom.
        let mut cur = Some(placed.first);
        let mut y = placed.top;
        while let Some(at) = cur {
            if y >= v {
                break;
            }
            let height = self.exact(at, m, &mut measured);
            if height > 0 {
                out.items.push(Placed {
                    item: self.index.id(at),
                    y,
                    height: u32::try_from(height).unwrap_or(0),
                });
            }
            y += height;
            cur = self.index.next(at);
        }

        let item = self.index.id(placed.first);
        let offset = rows_above(placed.top);
        let gap = placed
            .end
            .map_or(0, |end| u32::try_from((v - end).max(0)).unwrap_or(0));
        // (Taken again only when the reader's row moved, so widths one after another keep the
        // text it named rather than the start of each width's row.)
        let mark = match kept {
            _ if self.index.height(placed.first) == 0 => None,
            Some((at, row, mark)) if (at, row) == (item, offset) => Some(mark),
            _ => m.mark_at(self.index.key(placed.first), offset),
        };
        let place = Place {
            mark,
            seen: Some(viewport),
            blank: gap,
            ..Place::at(item, offset, 0)
        };
        self.place = if self.index.height(placed.first) == 0 {
            // No item has rows, so the reader follows the end as in an empty feed.
            self.following = true;
            None
        } else {
            Some(place)
        };
        out.gap = gap;
        out.following = self.following;
        out.measured = measured;
        out.outcome = outcome;
        out.scrolled = scrolled.unwrap_or(0);
    }

    /// The item's height, measured first if it's a hint.
    fn exact(&mut self, cur: Cur, m: &mut impl Measure<K>, measured: &mut u32) -> i64 {
        if !self.index.is_fresh(cur) {
            let height = m.height(self.index.key(cur));
            self.index.set(cur, height);
            *measured += 1;
        }
        i64::from(self.index.height(cur))
    }

    /// Finds the row in item `cur` specified by `place`. The item has `height` rows. Uses the
    /// mark if the rows may have changed and returns it if it still identifies that row.
    fn resolved(
        &self,
        cur: Cur,
        place: Place,
        height: i64,
        resolve: bool,
        m: &mut impl Measure<K>,
    ) -> (u32, Option<u64>) {
        let mut offset = place.offset;
        let mut mark = place.mark.filter(|_| height > 0);
        if resolve && let Some(named) = mark {
            // (A mark whose text went names nothing, and the row's own is taken again.)
            match m.resolve(self.index.key(cur), named) {
                Some(found) => offset = found,
                None => mark = None,
            }
        }
        (offset.min(u32::try_from(height - 1).unwrap_or(0)), mark)
    }

    /// What shows when the feed's end, the item `last`, is on the viewport's last row.
    fn place_end(
        &mut self,
        last: Cur,
        v: i64,
        m: &mut impl Measure<K>,
        measured: &mut u32,
    ) -> Laid {
        let height = self.exact(last, m, measured);
        let (first, top, _) = self.fill_up(last, v - height, m, measured);
        self.skip_down(first, top, v, m, measured)
    }

    /// Positions the end on the last viewport row while following. Leaves blank rows below it up
    /// to the gap limit to keep the reader's row from moving down farther than a taller viewport
    /// restores.
    fn place_following(
        &mut self,
        last: Cur,
        size: Size,
        resolve: bool,
        m: &mut impl Measure<K>,
        measured: &mut u32,
        kept: &mut Option<(ItemId, u32, u64)>,
    ) -> Laid {
        let v = i64::from(size.viewport);
        let end = self.place_end(last, v, m, measured);
        let Some((place, cur)) = self
            .place
            .and_then(|place| Some((place, self.index.locate(place.item)?)))
        else {
            return end;
        };
        let height = self.exact(cur, m, measured);
        let (offset, mark) = self.resolved(cur, place, height, resolve, m);
        *kept = mark.map(|mark| (place.item, offset, mark));
        // The row the end on the last row puts the reader's on. (An item with no rows at the
        // end is on the row after the last, and one above the screen is where the known heights
        // put it.)
        let mut at = Some(end.first);
        let mut y = end.top;
        let row = loop {
            let Some(here) = at.filter(|_| y <= v) else {
                let (first, at) = (self.index.offset_of(end.first), self.index.offset_of(cur));
                if at > first {
                    return end;
                }
                break end
                    .top
                    .saturating_sub(i64::try_from(first - at).unwrap_or(i64::MAX))
                    .saturating_add(i64::from(offset));
            };
            if here == cur {
                break y + i64::from(offset);
            }
            y += self.exact(here, m, measured);
            at = self.index.next(here);
        };
        // (A taller viewport moves the rows back down by what it gives back, and a shorter one
        // lets them move up, by what the blank rows can't take, but not down.)
        let down = row
            .saturating_sub(place.row)
            .saturating_sub(i64::from(size.back));
        let gap = end
            .end
            .map_or(0, |end| (v - end).max(0))
            .saturating_add(down);
        if down < 0 {
            let lift = (-down).min(i64::from(size.shrunk));
            self.lifted = self
                .lifted
                .saturating_add(u32::try_from(lift).unwrap_or(u32::MAX));
        }
        // (Where the limit doesn't keep the blank rows a taller viewport adds, the rows move down
        // with its bottom for those, as far as the limit keeps the rest.)
        let rest = i64::from(size.grown - size.back);
        if down > 0 && self.keeps(gap, v) {
            self.skip_down(end.first, end.top.saturating_sub(down), v, m, measured)
        } else if rest > 0 && down > rest && self.keeps(gap - rest, v) {
            self.skip_down(
                end.first,
                end.top.saturating_sub(down - rest),
                v,
                m,
                measured,
            )
        } else {
            end
        }
    }

    /// Whether following keeps rows that leave `gap` blank rows below the end of a viewport of
    /// `v` rows, rather than bring the end down to the last row.
    fn keeps(&self, gap: i64, v: i64) -> bool {
        gap <= i64::from(self.gap_limit) && gap < v
    }

    /// How many of the feed's rows are below the viewport's last row, counting no more than
    /// `cap`, when the item `cur` has its top on row `top`.
    fn rows_below(
        &mut self,
        cur: Cur,
        top: i64,
        v: i64,
        cap: i64,
        m: &mut impl Measure<K>,
        measured: &mut u32,
    ) -> i64 {
        // (Counted from the row the layout scrolls from, also where the feed's start would put
        // the item higher.)
        let mut at = cur;
        let mut y = top;
        loop {
            y = y.saturating_add(self.exact(at, m, measured));
            let below = y.saturating_sub(v);
            if below >= cap {
                return cap;
            }
            match self.index.next(at) {
                Some(next) => at = next,
                None => return below.max(0),
            }
        }
    }

    /// Walks up from item `cur` at row `top` to the item covering the first viewport row. Returns
    /// that item, its top row, and whether the walk reached the start of the feed first. In that
    /// case the feed starts at row 0.
    fn fill_up(
        &mut self,
        mut cur: Cur,
        mut top: i64,
        m: &mut impl Measure<K>,
        measured: &mut u32,
    ) -> (Cur, i64, bool) {
        while top > 0 {
            match self.index.prev(cur) {
                Some(prev) => {
                    top -= self.exact(prev, m, measured);
                    cur = prev;
                }
                None => return (cur, 0, true),
            }
        }
        (cur, top, false)
    }

    /// Walks down from item `cur` at row `top`. Skips items that end above the viewport and
    /// locates the end of the feed if it's visible.
    fn skip_down(
        &mut self,
        mut cur: Cur,
        mut top: i64,
        v: i64,
        m: &mut impl Measure<K>,
        measured: &mut u32,
    ) -> Laid {
        let mut past = false;
        loop {
            let mut height = self.exact(cur, m, measured);
            if top.saturating_add(height) > 0 {
                break;
            }
            if let Some(next) = self.index.next(cur) {
                top += height;
                cur = next;
            } else {
                // Everything is above the viewport, so the last row of the last item that has
                // rows goes on the first row.
                past = true;
                while height == 0
                    && let Some(prev) = self.index.prev(cur)
                {
                    cur = prev;
                    height = self.exact(cur, m, measured);
                }
                top = (1 - height).min(0);
                break;
            }
        }
        let mut at = cur;
        let mut y = top;
        // (An item that ends on the last row may be the last one that has rows, so the walk
        // looks at the one after it too.)
        let end = loop {
            y += self.exact(at, m, measured);
            match self.index.next(at) {
                Some(_) if y > v => break None,
                Some(next) => at = next,
                None => break (y <= v).then_some(y),
            }
        };
        Laid {
            first: cur,
            top,
            end,
            past,
        }
    }
}

/// The first item on screen, the row its top is on (0 or above), and the row after the feed's
/// last one when the feed ends in the viewport.
#[derive(Clone, Copy)]
struct Laid {
    first: Cur,
    top: i64,
    end: Option<i64>,
    /// Whether the walk started past the feed's end, so its last row went on the first row.
    past: bool,
}
