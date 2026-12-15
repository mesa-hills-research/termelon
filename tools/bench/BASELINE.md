# Baseline: ratatui 0.30 and crossterm 0.29

This benchmark measured the cost of drawing a terminal coding agent's screen with ratatui and
crossterm. Rows ending in `-rec` replay frames recorded from Arko and set the baseline for
Termelon's targets. The other rows use generated screens of the same shape.

## Results

```
workload         stack    frames render_us_p50 render_us_p95 encode_us_p50 encode_us_p95 bytes_mean bytes_max allocs alloc_bytes
idle             ratatui     100         117.4         169.3         116.9         173.5      212.6       312    1.0           5
streaming        ratatui     300          47.6          86.2          47.8         100.0      666.4      6141    1.7           8
scrolling        ratatui     100          47.0          78.4          94.4         147.9     4575.7      5590   10.0          50
typing           ratatui     100          47.2          87.2          47.7          64.8       83.2        95    1.0           5
full-redraw      ratatui      50         378.3         438.2        5031.6        5294.3   981685.8    983537    1.0           5
idle-rec         ratatui      99         116.9         167.9         116.4         170.1      220.1       319    2.1          11
streaming-rec    ratatui     299          46.6          84.0          47.9         140.8     1361.6      8349    3.3          17
scrolling-rec    ratatui      99          46.8          82.5          83.0         133.9     3522.8      3807    9.4          47
typing-rec       ratatui      99          47.1          77.0          47.1          87.9       82.1        93    1.0           5
full-redraw-rec  ratatui       6         300.8         354.7         929.6         998.7    35889.3     36909   26.3         132

workload         stack    repeats render_us_min render_us_max render_pct encode_us_min encode_us_max encode_pct
idle             ratatui       10         114.6         122.7        7.1         112.5         122.2        8.7
streaming        ratatui       10          46.6          48.9        5.1          46.6          50.3        7.9
scrolling        ratatui       10          46.5          49.0        5.3          92.1          97.5        6.0
typing           ratatui       10          46.1          48.6        5.5          46.6          49.3        5.8
full-redraw      ratatui       10         367.1         408.7       11.3        4877.7        5219.4        7.0
idle-rec         ratatui       10         114.9         120.6        5.0         113.4         119.8        5.7
streaming-rec    ratatui       10          46.0          48.5        5.4          46.7          50.9        9.1
scrolling-rec    ratatui       10          46.2          48.7        5.5          80.5          85.6        6.3
typing-rec       ratatui       10          45.2          48.7        7.9          45.8          49.3        7.5
full-redraw-rec  ratatui       10         278.6         333.3       19.6         833.2         962.6       15.5
```

The first table pools frames from all 10 repeats. It gives the median (`p50`) and 95th percentile
(`p95`) in microseconds per frame.

| Column | Meaning |
|---|---|
| `frames` | Timed frames per repeat. The first recorded frame sets up the screen and isn't timed. |
| `render_us_*` | Time to copy every cell from the neutral frame into ratatui's buffer |
| `encode_us_*` | Time for `Terminal::apply_buffer_with_cursor` and the surrounding synchronized update commands. This includes the diff, `CrosstermBackend::draw`, cursor updates, and the buffer swap and reset. Full redraws also include the resize before each frame. |
| `bytes_*` | Mean and maximum bytes written per frame |
| `allocs`, `alloc_bytes` | Mean number of allocations and bytes allocated in the timed part of each frame |

The second table shows how much the median varied between repeats in the same run.

| Workload | Screen | Frames |
|---|---|---|
| `idle` | 200 by 60. During a turn only the spinner, the shimmer over "Working…", and the status timer change. | 100 |
| `streaming` | 120 by 40. The view follows a reply at the bottom as it grows by one word per frame. | 300 |
| `scrolling` | 120 by 40. Page Up moves through a long transcript one page per frame. | 100 |
| `typing` | 120 by 40. One character appears in the input box per frame. | 100 |
| `full-redraw` | 300 by 100. Each cell has its own RGB colours and the screen resizes before each frame. This is a worst case for colour changes. | 50 |
| `full-redraw-rec` | Arko's screen at 300 by 100 with a resize before each frame. | 6 |

## What the numbers say

Both passes scale with the size of the screen rather than the size of the change. At 200 by 60 an
idle frame takes 117 µs to build and 117 µs to diff and encode (about 10 ns per cell for 12,000 cells
in each pass). It writes 220 bytes, close to Arko's own measurement of 200. At 120 by 40 a typed
character takes 47 µs per pass and writes 82 bytes.

Generated and recorded frames take about the same time to build, diff, and encode except for scrolling
(94 µs generated and 83 µs recorded). More text changes on Arko's screens, so the byte counts differ.
A recorded streaming frame writes 1,362 bytes on average compared with 666 for a generated frame.

Filling the buffer makes no allocations. The diff and encode pass allocates 5 bytes per frame for
the reset the backend writes after each `draw`. Each text attribute costs another allocation because
crossterm builds a `String` for it. Scrolling takes about 10 allocations per frame.

Even when nothing changes, a frame writes about 50 bytes for the synchronized update, the closing
resets, and the cursor. The baseline excludes Arko's `CursorBackend`. That backend writes nothing
when the frame hasn't changed.

A recorded full redraw takes 0.93 ms and writes 36 KB. In the generated full redraw every cell changes
colour. It takes 5.0 ms and writes 982 KB.

## Machine and toolchain

- The benchmark ran on a VM with 6 vCPUs (Intel Core i9-13980HX) and 22 GiB of memory. It shared the
  VM with other jobs. The OS was Ubuntu 26.04.1 with Linux 7.0.0-38-generic.
- Load averages over 1, 5, and 15 minutes were 2.42, 3.52, and 4.32 before the run and 2.47, 3.51,
  and 4.31 afterwards.
- The build used rustc 1.97.1 and cargo 1.97.1 with the workspace's default release profile.
- The stack used ratatui 0.30.2 (ratatui-core 0.1.2, ratatui-crossterm 0.1.2) and crossterm 0.29.0.
  The build disabled ratatui's default features and enabled `crossterm`, `underline-color`, and
  `unstable-backend-writer`. The last feature only exposes the backend's writer.
- An allocation counter wraps the system allocator. It adds a few atomic increments per allocation
  for every stack.

## Command

```
cargo build --release -p bench
target/release/bench --repeat 10 --recordings DIR
```

`DIR` contains Arko recordings in styled-text format. The files are `idle.styled`, `streaming.styled`,
`scrolling.styled`, `typing.styled`, and `redraw.styled`. They're kept outside the repository. Without
`--recordings` only the generated workloads run. See `bench --help` for the other options.

## How noisy it was

Three runs a few minutes apart at a load of 1.5 to 2.5 gave medians within 0.8 to 4.4% of each other.
The tables show the middle run. The medians varied by 5 to 20% between repeats in that run and by up
to 54% in the other two. That's why each figure pools 10 repeats.

Two earlier runs of the same code at a load of 3.4 to 5.7 were 30 to 55% slower. Compare timings only
within the same quiet period. To compare Termelon with the baseline, interleave the stacks in each
repeat. The benchmark does this when it runs two stacks. Byte and allocation counts don't vary.

## Not covered

- What a terminal does with the bytes.
- The system call ratatui's `Terminal::draw` makes to query the screen size before each frame.
- Rendering lines into the buffer with widgets. A comparison would require Termelon's own widget
  API. This baseline copies the frame into the buffer instead.
- Input events such as pastes and mouse drags.
- Hyperlinks, overlines, and underline shapes. A ratatui cell can't represent them. The frames use
  none of them.
