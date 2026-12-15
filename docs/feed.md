# Feeds

Use `FeedView` to keep the reader's place in a long, live list such as a log or a coding agent's
transcript. Adding, removing, or expanding items off screen leaves the visible rows in place.
Scrolling by 3 rows moves every row by 3 unless you reach the start or end of the feed. Marks
keep the same text at the top when the width changes. Without marks the view keeps the same row
number. By default, following the end keeps the last row of the feed at the bottom of the screen.

Each frame measures only the items in view and those you scroll past. A wheel step costs the
same whether the feed has a hundred items or a million.

`FeedView` uses `termelon::feed::Feed` to handle scrolling. You can use `Feed` without a
terminal in any renderer that measures heights in whole numbers.

## A view

Your application owns the items. Implement `FeedRows` to measure each item's height in rows at a
given width. The view asks you to draw only the visible items.

```rust
use std::ops::Range;

use termelon::feed::{Change, Measure};
use termelon::layout::Rect;
use termelon::text::{self, Line};
use termelon::widgets::{FeedRows, FeedView};
use termelon::{Buffer, Style};

/// Messages, wrapped at the view's width.
struct Messages {
    texts: Vec<String>,
    width: u16,
}

impl Messages {
    fn rows(&self, key: usize) -> Vec<String> {
        let line = Line::from(self.texts[key].as_str());
        text::wrap(&line, self.width, true)
            .iter()
            .map(|row| row.spans.iter().map(|span| span.content.as_ref()).collect())
            .collect()
    }
}

impl Measure<usize> for Messages {
    fn height(&mut self, key: &usize) -> u32 {
        self.rows(*key).len() as u32
    }
}

impl FeedRows<usize> for Messages {
    fn set_width(&mut self, width: u16) {
        self.width = width;
    }

    fn render(&mut self, key: &usize, rows: Range<u32>, area: Rect, buf: &mut Buffer) {
        let all = self.rows(*key);
        for (y, row) in (area.y..).zip(&all[rows.start as usize..rows.end as usize]) {
            buf.set_string(area.x, y, row, Style::new());
        }
    }
}

let mut messages = Messages { texts: Vec::new(), width: 80 };
let mut view = FeedView::new();

// Append text as the reply arrives.
messages.texts.push("hello".into());
let reply = view.feed_mut().push(0, 1);
messages.texts[0].push_str(", and more");
view.feed_mut().changed(reply, Change::Appended);

// In the draw loop.
terminal.draw(|frame| {
    let area = frame.area();
    view.render(area, frame.buffer_mut(), &mut messages);
})?;

// On a wheel event.
view.feed_mut().scroll_by(-3);
```

To draw the same view with `frame.render_widget`, pass `view.widget(&mut messages)` as the
`Widget`. The example wraps the text on each call for simplicity. Cache each item's rows until
its text or the width changes to keep drawing time proportional to the number of visible items.

Call `view.layout(area, &mut messages)` to lay out the next frame without drawing it. You can
then act on the layout before rendering. For example, you could resume following if the end is
visible.

## Reporting changes

Adding an item returns an `ItemId`. Store it with the item and pass it to each subsequent call
for that item. The feed can then find the item without a lookup by key or a growing lookup table.

| Call | Effect |
|---|---|
| `push`, `push_front`, `insert_before` | Adds an item. The feed uses the estimated row count until it measures the item. |
| `remove` | Removes an item. |
| `changed(id, Change::Appended)` | Reports new rows at the end of an item. A streaming reply is one example. |
| `changed(id, Change::Reflowed)` | Reports any other change to the rows. Examples include folding text and parsing it again. |
| `set_height` | Sets a height you know without measuring the item. For example, the output grew by one line. |
| `set_hint` | Sets the estimated height of an item that hasn't been measured yet. The scrollbar uses this estimate. |
| `set_geometry` | Reports a change to every height after a font or theme change. The view calls this automatically when the width changes. |

The view applies changes on the next frame. Off-screen changes leave visible rows in place.
On-screen changes move only the rows below them unless the reader is following the end.

For a long streaming reply, use one item per paragraph or block. Each frame then needs to wrap
only the last item. Parsing the text above the reader again won't change the item they're
reading.

The view skips items with zero rows. It still has to measure and skip each such item near the
viewport on every frame. If a filter hides an item, remove it and add it back later rather than
giving it a height of zero.

## Marks

The feed tracks the reader's place by item, row within the item, and row on screen. A row number
can refer to different text after a change to the item or the width. Use a mark to track the
text instead.

`mark_at` returns a number that identifies a row's content. It could be the byte offset of the
row's first character in the source. `resolve` returns the row that now contains that text. Here
`row_starts` returns the starting byte offset of each wrapped row.

```rust
impl Measure<usize> for Messages {
    // height as above

    fn mark_at(&mut self, key: &usize, row: u32) -> Option<u64> {
        Some(self.row_starts(*key)[row as usize] as u64)
    }

    fn resolve(&mut self, key: &usize, mark: u64) -> Option<u32> {
        let starts = self.row_starts(*key);
        let row = starts.iter().rposition(|start| *start as u64 <= mark)?;
        Some(row as u32)
    }
}
```

Without marks, a change in width keeps the same row number at the top. That row may now show
different text from the same item. When following the end, the feed also tracks the top row by
number. If the top item loses rows above the screen, the visible rows move up and leave blank
rows below the end up to the gap limit.

## Moving the reader

| Call | Effect |
|---|---|
| `scroll_by(rows)` | Scrolls up for negative values or down for positive ones. Stops at the start or when the end reaches the last screen row. Scrolling down does nothing if the end is already above that row. `Placement::scrolled` reports how far the lines moved. |
| `follow` | Goes to the end and follows it like the End key. |
| `follow_in_place` | Follows from the current position if the end is visible. The rows stay in place subject to the gap limit below. If the end is out of sight, it goes to the end like `follow`. Use it after a mouse press that held the view still or after toggling a fold near the end. |
| `stay` | Stops following and keeps the rows where the last frame drew them. Use it to hold the view still during a mouse press. |
| `scroll_to_start` | Goes to the start like the Home key. |
| `place(id, row, screen_row)` | Places a row of an item on a given screen row. Use it to keep a fold under the pointer. |
| `place_settled(id, row, screen_row)` | Starts with the same placement as `place`. If that leaves rows hidden above and blank rows below the end, it moves the end down to the last screen row. Use it to start another view at the block the reader was reading. |
| `seek(fraction, viewport)` | Seeks to a fraction of the scrollable height (feed height minus viewport height). Use it when dragging the scrollbar thumb. A fraction of 1 follows the end. |
| `set_exact_limit(Some(rows))` | For scrolls longer than `rows`, the feed uses the heights known so far to find the destination and reports `Outcome::Approximate`. |

The reader starts following when they scroll down to the end. A reader a few rows above the end
stays there even if the feed shrinks enough to leave blank rows at the bottom.

When following, a scroll up starts from the last frame even if the feed has grown since then.
Moving even one line stops following, whether or not the end is still visible. New content won't
move the lines the reader scrolled back to. If scrolling up or calling `scroll_to_start` moves
nothing because the feed already shows its first row, the reader keeps following.

To keep the clicked line in place when toggling a fold, call `view.item_at(position)` to find
the item and row under the pointer. Change the item, report the change, then call `place` to put
that row back on the same screen row.

## Following and blank rows

By default, following keeps the end on the last screen row. If a status line disappears or a
closing marker changes how a paragraph wraps, the feed can get shorter. The rows above then move
down to keep the end at the bottom.

Call `feed.set_gap_limit(rows)` to keep those rows still instead. The feed leaves up to `rows`
blank rows below the end until new content fills them. If the gap exceeds that limit, the end
moves back down to the last row. The default limit is 0. With `u32::MAX`, the end moves down
only if the viewport would otherwise be empty.

If the end is visible above blank rows, scrolling down or calling `follow_in_place` leaves the
rows in place. The reader follows from there if the gap is within the limit. Closing a fold
under the pointer can leave a larger gap. In that case the reader stays above the end without
following it. Once new content reduces the gap to within the limit, scrolling down resumes
following. Calling `follow` or changing the width closes the gap.

If a menu opens below the feed while the reader is following, the shorter viewport uses up blank
rows first. It moves the content up only as far as necessary. When the viewport grows again, it
moves the content back down by the same amount. Opening and closing the menu leaves every row
where it started.

The feed tracks how far the rows moved up since the reader last chose to follow by scrolling
down to the end or calling `follow`. Any extra height beyond that becomes blank rows at the
bottom up to the gap limit. Beyond the limit the rows move down with the bottom of the viewport.

## The scrollbar and counts

An item's height is an estimate until the feed measures it at the current width. For a
scrollbar, use `extent()` for the total height and whether it's exact. `offset(viewport)`
returns the distance from the start to the top of the viewport. To count new lines below the
screen, use `extent_after(id)`. It returns the number of rows after an item.

Call `sweep(max, &mut rows)` in idle time to make the total exact a little at a time. Each call
measures up to `max` items that still have estimated heights. It starts with those nearest the
reader and never moves the screen.

## Selections

Each end of a selection is a `Point`. It identifies an item, a mark, and a column rather than a
screen row, so the selection survives a width change. Use `view.point_at(position, &mut rows)`
to find the point under the pointer and `feed.cmp_points(a, b)` to order two points. Copy the
text between them from your application's own data to include even items the feed has never laid
out.

## Scroll regions

The view calls `Buffer::note_scroll` when rows have moved since the last frame. If
`Capabilities::scroll_regions` is `Yes`, the encoder can scroll the rows in the terminal and
write just the new rows. At 120 by 40 a wheel step then writes about 400 bytes instead of about
3,300.

Terminals scroll whole rows. The encoder rewrites any cells beside the view that differ after
the scroll. It uses scrolling only when it saves bytes.

The capability table sets `scroll_regions` to `Yes` for terminals that scrolled regions
correctly in the [terminal test matrix](real-terminals.md). Set
`TERMELON_CAPS=scroll_regions=yes` to enable it for another terminal.

## Trying it

Run `cargo run --release --example feed_demo` to watch a coding agent's transcript stream
continuously. Scroll while replies arrive, "Working…" appears and disappears, and folds open and
close. Press 1, 2, and 3 to compare three ways of keeping your place:

- 1 tracks the position as a fraction of the top block's height.
- 2 uses `FeedView` with the end on the last row.
- 3 uses `FeedView` with room for blank rows below the end.

The status line counts frames in which the text moved under the reader. The affected rows flash.

## Costs

The benchmark ran a release build on 6 cores of an i9-13980HX. The viewport measured 120 by 50
and each item contained 1 to 550 words.

| | 100,000 items | 1,000,000 items |
|---|---|---|
| 3-row wheel step in the scroll core, p50 / p99 | 0.25 / 0.45 µs | 0.27 / 0.46 µs |
| First frame at a new width in the scroll core, p50 / p99 | 3.3 / 8.6 µs | 33 / 93 µs |
| Wheel step in the view including wrapping and drawing, p50 / p99 | 47 / 201 µs | 53 / 240 µs |
| First frame at a new width in the view, p50 / p99 | 278 / 355 µs | 283 / 510 µs |
| `push`, average and maximum | 58 ns, 8 µs | 57 ns, 61 µs |
| `push_front`, average | 0.36 µs | 5.1 µs |
| `insert_before` the last item, average | 0.37 µs | 4.8 µs |

The scroll core benchmark looks up item heights in a table. The view benchmark includes wrapping
newly visible items with `text::wrap` and writing their cells. After a width change the view
wraps all 15 to 17 items on screen.

The cost of `push` is independent of the length of the feed. Inserting an item anywhere else
occasionally splits an index block and rebuilds the sums. The last two rows show how this cost
grows with the feed.

```sh
cargo run --release -p bench --bin feed
```
