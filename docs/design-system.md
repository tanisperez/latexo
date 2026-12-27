# Design system

The readable summary of the design, from the Artifact
(https://claude.ai/artifact/BBz9jnvQ18edWBrTdvJwki). Once built, the code is the source of truth:
`theme/` for colors and metrics, `views/` for the views.

## Colors

The interface uses telaio's themes unchanged. **Blue Moon** is the default one; Indigo and Graphite
change the interface and never the charts.

Every resource belongs to a family, and the family has the color. They live in
`theme::LatexoColors` (`palette.lane(lane)`):

| Family | Lanes | Dark | Light |
| --- | --- | --- | --- |
| Processor | CPU, threads | `#0078d4` | `#005fb8` |
| GPU | GPU, its engines | `#a283ff` | `#8a5cf5` |
| Memory | memory, cache, swap | `#00a888` | `#009d80` |
| Flow | disk, network | `#b946a2` | `#9b3b78` |
| Heat | temperature, fans | `#e07a2e` | `#d9661a` |

The color marks the data, never the text, except for the temperature of a processor, whose color tells
its range (`palette.heat(Heat)`), in every view the same:

| Range | Dark | Light |
| --- | --- | --- |
| under 55 °C | `#6cb8d9` | `#1f6f91` |
| from 55 °C | `#e8b75a` | `#8a5a00` |
| from 70 °C | `#f08a3c` | `#b04c0c` |
| from 85 °C | `#ff5c6c` | `#c0262d` |

A second series of a lane (system time, cache, writes) is
the same color, lighter. `warning` is only for states: paused charts and the label of a process.

## Window (`theme/metrics.rs`)

- Title bar, 40 px: the logo, the three views, the search, the ranges and Settings.
- Status bar, 30 px: live or paused, the system, what Latexo itself uses, and the mini monitor.
- No side bar. The smallest window is 1024 by 680.

## Charts (`views/dashboard.rs`)

- The processor first, with 34 % of the height, from 24 to 68 % with the splitter under it: its usage
  at 34 px, with its peak, the watts and the hottest core at the right, its chart and the marks of the
  time under it.
- Next to it, the threads (`views/threads.rs`): 460 px, or 600 px with more than 32 threads, for a
  window of 1280 px, and they grow with it. A header with the model, the clock and the switch of the
  views, and a foot with the ranges of temperature and the load average. Four views:
  - **Meters** (the default) and **heat map**: rows of 36 px at most, in two columns, or four with
    more than 32 threads. The meter has segments of 5 px, 2 px apart, with the peak of the last minute
    at 32 %. A cell of the heat map is the highest usage in it, with the square root as its opacity.
    The figures are at 12 px, and at 14 px from a window of 1440 px on with rows of 20 px or more.
  - **Tiles**: 4, 8 or 16 in a row, tinted with the color of the temperature. They say less as they
    shrink, and the smallest ones have the rest under the pointer.
  - **Summary**: a bar per thread, the busiest, the hottest and how many are above 50 %.
- Under it, at the left, the memory, and under it the GPU and the disk. At the right, the most active programs, in rows of 26 px, dimmed when they do nothing.
- The memory (`views/memory.rs`) has its figures at the right of its chart, 260 px wide, or 200 px in
  a narrow part: a bar of 10 px, a row of 26 px for each figure, and a mark for each place for a
  module, filled when there is one. With little height, what does not fit is left out from the bottom.
- The GPU and a single disk have their model in a line under the header. The temperature of the GPU
  has the color of its range.
- The disk (`views/disks.rs`) has one row of tiles, 52 px high, over its chart. It never grows nor
  scrolls: when they do not all fit, the first disk and the fullest ones stay, and a button of 52 px
  opens the lane with the rest. A bar of 4 px at the bottom is the space, `warning` from 90 % and
  `danger` from 95 %. The size, the activity and the connection show as the width of the tile allows.
  The open lane has a table with all the disks, in rows of 26 px.
- The charts of the CPU and the GPU reach 10, 25, 50 or 100 %, whichever fits, and the bars of the
  programs go by the one of the CPU. The top of the CPU is a button, in the accent color while it is
  not 100 %, that fixes both at 100 %.
- The CPU, the memory, the GPU and the disk are always there. The network and the temperature (every
  sensor and fan) open from `Ctrl+K`.
- Disk and network are mirrored: what comes in goes up, what goes out goes down. The small chart of the
  disk has its two rates inside.
- The pointer over any chart reads all of them at that moment, which goes over the marks of the
  time. A drag selects a stretch: the values become its average and its highest, and the programs
  the most active in it.
- A click on a name opens the resource (`views/lanes.rs`): lanes on one ruler of time, with the names
  in a column of 232 px. The others shrink to 40 px, and the open one shows its parts (threads,
  engines, volumes, interfaces, sensors).
- The minutes Latexo was closed are hatched.
- Styles: **line** (1.75 px, area at 17 %; the second series 1.25 px at 60 %, area at 10 %),
  **bars**, **steps** and **dots**.

## Tables

Processes and Connections: 30 px rows, sortable headers, a mono font for the figures. Each process
has its last minute as a small chart and its memory as a bar. A small label tells a paused process, one
that does not respond and a possible leak. The selected process opens a panel at the bottom with its
charts and what can be done to it.

## Tray and mini monitor

- The icon: the last five readings of the processor as bars on a dark tile, gray while the charts are paused.
- The flyout: 360 px wide, a 49 px row per lane with its last 5 minutes, and the buttons Open Latexo
  and Mini monitor.
- The mini monitor (`pill` in the code): 40 px high, CPU, memory, GPU and temperature with their last 5 minutes.
