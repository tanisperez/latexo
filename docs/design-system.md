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

The color marks the data, never the text. A second series of a lane (system time, cache, writes) is
the same color, lighter. `warning` is only for states: paused charts and the label of a process.

## Window (`theme/metrics.rs`)

- Title bar, 40 px: the logo, the three views, the search, the ranges and Settings.
- Status bar, 30 px: live or paused, the system, what Latexo itself uses, and the mini monitor.
- No side bar. The smallest window is 1024 by 680.

## Charts (`views/dashboard.rs`)

- The processor first, with a bit more than half of the height: its usage at 34 px, the hottest core
  at the right, with the watts before it, its chart and the marks of the time under it. Next to it,
  460 px with its model, its cores and its clock, then each thread in two columns (its number, its
  usage as a line and as a figure, and the temperature of its core), and the load average. More than
  32 threads take 600 px and four columns, and more than fit scroll. Both widths
  are for a window of 1280 px and grow with it, and the chart of a thread fills its row.
  The figures of the threads are at 12 px, and at 14 px from a window of 1440 px on, in two columns with
  rows of 20 px or more.
- Under it, at the left, the memory with how it is shared out, and under it the GPU and the disk. At the right, the most active programs, in rows of 26 px.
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
