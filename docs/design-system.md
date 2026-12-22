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
| Compute | CPU, threads, GPU | `#0078d4` | `#005fb8` |
| Memory | memory, cache, swap | `#00a888` | `#009d80` |
| Flow | disk, network | `#b946a2` | `#9b3b78` |
| Heat | temperature, fans, energy | `#e07a2e` | `#d9661a` |

The color marks the data, never the text. A second series of a lane (system time, cache, writes) is
the same color, lighter. `warning` is only for alerts: the threshold and what goes over it.

## Window (`theme/metrics.rs`)

- Title bar, 40 px: the logo, the four views, the search, the ranges and Settings.
- Status bar, 30 px: live or paused, the system, what Latexo itself uses, and the pill.
- No side bar. The smallest window is 1024 by 680.

## Charts

- One ruler of time for every lane, 28 px. The names and values are in a column of 232 px.
- The order is CPU, memory, GPU, disk, network, temperature and energy. The lanes share the height,
  the CPU takes more. Settings hides them and changes their order.
- Disk and network are mirrored: what comes in goes up, what goes out goes down.
- The pointer reads every lane at that moment. A drag selects a stretch: the values become its
  average and its highest, and the row below names the processes most active in it.
- A click on a lane opens it: the others shrink to 40 px, and the open one shows its parts (threads,
  engines, volumes, interfaces, sensors) on the same ruler.
- The minutes Latexo was closed are hatched.
- Styles: **line** (1.75 px, area at 17 %; the second series 1.25 px at 60 %, area at 10 %),
  **bars**, **steps** and **dots**.

## Tables

Processes and Connections: 30 px rows, sortable headers, a mono font for the figures. Each process
has its last minute as a small chart and its memory as a bar. A small label tells a paused process, one
that does not respond and a possible leak. The selected process opens a panel at the bottom with its
charts and what can be done to it.

## Alerts

A rule is a lane of the last 24 hours with its threshold, which is dragged. Below, the last alerts,
with how far they went, how long they lasted and a link to their moment in the charts.

## Tray and pill

- The icon: the last five readings of the processor as bars on a dark tile, yellow while an alert
  holds and gray while the charts are paused.
- The flyout: 360 px wide, a 49 px row per lane with its last 5 minutes, and the buttons Open Latexo
  and Pill.
- The pill: 40 px high, CPU, memory, GPU, temperature and energy with their last 5 minutes.
