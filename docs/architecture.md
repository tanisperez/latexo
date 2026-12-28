# Architecture

Latexo is a Cargo workspace of four crates. Only `latexo-app` knows gpui.

```
latexo-app ──> latexo-sensors ──> latexo-core
    ├────────> latexo-core
    ├────────> latexo-cli
    └────────> telaio-ui, telaio-app, telaio-update
```

## latexo-core

The domain model, plain data and plain functions, no IO:

- `sample`: `Sample`, one reading of the whole machine (CPU and each logical processor, memory,
  disk throughput, volumes, network and interfaces, temperature sensors, fans, GPUs,
  processes), and `SystemInfo`, what does not change while the app runs. A value the platform
  cannot read is `None` or an empty list, never zero.
- `history`: `History`, every series (`SeriesKey`) aligned on one ring of times. Entry `i` of
  every series was read at `times[i]`; a series that appears later is padded with `NaN`, and a
  sample that misses it adds a `NaN`, drawn as a gap.
- `process`: `ProcessInfo` and `ProcessQuery`, which turns the processes into the rows of the table:
  as applications (`app_of` climbs to the last ancestor that is not a launcher), as a tree or as a
  list, sorted, searched and with the system's left out.
- `search`: what is typed in the search of the processes: conditions that all have to match, each one
  anywhere or in one field (`user:root`), and the part of a command that is shown next to a name.
- `traffic`: what each program, process and connection receives and sends, from counters that go
  away with their connection (`Counter`).
- `tracks`: the last minute of each process, and whether its memory only grows (a possible leak).
- `busiest`: the processes that used each resource most, reading by reading and minute by minute.
- `connections`: `Connection` and the query of the Connections view.
- `trace`: turns a series into the points a chart has room for, with its gaps.
- `minutes`: the minute history of the long ranges: `Aggregator` turns samples into the average
  of each minute, `fill_gap` marks the minutes Latexo was not running, and `to_text` and
  `from_text` write and read `history.tsv` (a header with the series names, then one line per
  minute, tab separated, a gap as an empty field).
- `units`: the unit and decimals of sizes and rates, temperatures in °C or °F, durations.

## latexo-sensors

`Sampler::new` opens the processor and the memory, so the first values show at once, and
`Sampler::open_next` opens the rest one part at a time (sensors, processes, graphics cards, the
slowest). `Sampler::sample` returns one `Sample` whose rates cover the time since the previous call.
It takes a `Wants`: the processes are read less often in the views that do not list them, and the GPU
engines only with its lane open.

| Reading | Linux | Windows |
| --- | --- | --- |
| CPU, each logical processor, clock | sysinfo | sysinfo |
| User and kernel split | `/proc/stat` | not read |
| Load average | sysinfo | none |
| Watts of the processor and its graphics | RAPL (`intel-rapl`, AMD too), through `latexo-power` | none |
| Watts of a graphics card | `hwmon` (AMD) | none |
| Memory, swap | sysinfo | sysinfo (page file) |
| Memory modules | the udev database (`/run/udev/data/+dmi:id`) | CIM, through PowerShell |
| Model and connection of the drives | `/sys/class/block` and the udev database | CIM, through PowerShell, without the speed |
| Volumes, disk throughput | sysinfo, each device counted once | sysinfo |
| Network, interfaces | sysinfo | sysinfo |
| Network of each program | the TCP counters of the kernel (`sock_diag`, `tcp_info`), with the process of each connection looked for once in `/proc/<pid>/fd` | none |
| What keeps the programs waiting | `/proc/pressure` | none |
| Swap and threads of each process | `/proc/<pid>/status`, only while their column shows | none |
| Temperatures | sysinfo (`hwmon`), grouped by `classify` | sysinfo (WMI thermal zones, needs administrator) |
| Temperature of each core | `coretemp` matched with `topology/core_id` | none |
| Fans | `hwmon` `fan*_input` | none without a board driver |
| GPUs, usage per process | sysinfo (NVML, Vulkan, `gpu_busy_percent`); without a device reading, the processes' share added up | sysinfo (performance counters) |
| GPU engines (3D, video, copy) | the DRM `fdinfo` of the processes this user can read, only while the GPU lane is open | none |
| Processes | sysinfo; kernel threads left out; names cut at 15 characters take the executable's name | sysinfo |

`hardware` reads the modules once and each drive when it appears. PowerShell takes a second or two,
so on Windows it runs on a thread of its own and the values show once it answers. The serial numbers
are never read.

What can be done to the machine or asked about it:

| Module | Linux | Windows |
| --- | --- | --- |
| `control`: end | `SIGTERM` | `TerminateProcess` |
| `control`: pause, resume | `SIGSTOP`, `SIGCONT` | none without `unsafe` |
| `control`: priority | `setpriority`, only root can raise it | PowerShell |
| `control`: programs that do not respond | none, only the compositor knows | `tasklist` |
| `connections`: ports and their process | `/proc/net` and `/proc/<pid>/fd`; for other users, the control group of the socket (`sock_diag`, in `sockets`) | `netstat -ano` |
| `control`: details, environment | sysinfo, the control group (service) and `VmHWM` (peak memory) | sysinfo, without service and peak |
| `files`: who uses a file | `/proc/<pid>` (`fd`, `exe`, `cwd`) | none without `unsafe` |
| `files`: what a process uses | `/proc/<pid>` (`fd`, `fdinfo`, `exe`, `maps`) | none without `unsafe` |
| `threads`: its threads | `/proc/<pid>/task/<tid>/stat` | none without `unsafe` |

The `probe` example prints what a machine reports: `cargo run -p latexo-sensors --example probe`.

## latexo-power

The kernel lets only root read the energy counters (RAPL). btop solves it with a permission on its
own file, given once with `setcap`. Latexo gives it to `latexo-power`, a program of its own without
dependencies, and not to the window, for three reasons: `cap_dac_read_search` lets a program read every
file, a program with permissions cannot be inspected by the others of the user, and the in-app updater
writes a new `latexo`, which would lose it.

`PowerMeter` (`latexo-sensors`, `power`) starts it from `lib/latexo/` of the prefix, or from next to
`latexo` in a build, and writes an empty line for each sample. It answers with the watts of the processor
and of its graphics, and ends with Latexo. Without the permission it ends at once, and the watts are not
shown. It takes no paths, and never measures over less than 400 ms, because fine readings of the power can
leak keys (CVE-2020-8694). `install.sh` does not write it again while `latexo-power --protocol`
is the same, so an update keeps the permission. A change of what it answers, or a fix of its security,
must raise `PROTOCOL`.

## latexo-app

- `main.rs`: the command line, the settings, the logger, the language, the theme and the window,
  as ted.
- `state/sampling.rs`: the **sampling thread** (`latexo-sampler`). It opens the `Sampler`, sends the
  `SystemInfo`, then reads the machine, sends the `Sample` through a bounded `async-channel` and
  sleeps for the rest of the interval. The interval and the `Wants` are shared values the views
  update. The sampler stays on its thread because sysinfo's GPU handles are not `Send`.
- `state/monitor.rs`: `Monitor`, what has been read: the history, the minutes, the tracks, the
  busiest processes.
- `state/icons.rs`, `views/icons.rs`: the icon of each process. A new one is looked up once, in the
  background, by `telaio_app::program_icons`: its own, the one of its application, or a sign for what
  works in a terminal and for what works by itself.
- `state/needs.rs`: what the view shown and the open lane need read.
- `views/root.rs`: `AppView` owns the settings and the `Monitor`. A task on the window waits on the
  channel, pushes each sample and notifies: an idle Latexo draws once per sample and does nothing
  else. After three samples without a frame the window is out of sight, and the machine is read
  every 5 seconds.
- `views/title_bar.rs`, `views/status_bar.rs`: the views, the search, the ranges and the state.
- `views/dashboard.rs`: the Charts view, with the processor, the memory and the programs.
  `views/threads.rs`: its threads, in four views. `views/memory.rs`: the
  figures of its memory. `views/disks.rs`: its disks, as tiles and as a table.
- `views/lanes.rs`, `views/open_lane.rs`: what every chart shares (the pointer, the selection, the
  scales), and the lanes with one open and its parts.
- `views/chart.rs`: one chart, painted with a `canvas` in four styles.
- `views/processes.rs`, `views/connections.rs`: the other views. The tables are `uniform_list`s:
  only the visible rows exist.
- `views/suggestions.rs`: the fields and the users offered under the search.
- `views/pressure.rs`, `views/network.rs`: what keeps the programs waiting, and the table of the
  programs that use the network.
- `views/file_filter.rs`: the processes that use a file, and the notice while one is dragged.
- `views/process_panel.rs`, `views/panel_state.rs`, `views/panel_tables.rs`: the panel of the
  selected process: its header and summary, what it knows and when it is read, and its tables.
- `views/settings.rs`: the Settings modal. `views/palette.rs`: the search of `Ctrl+K`.
- `views/tray.rs`, `views/tray_icon.rs`, `views/flyout.rs`, `views/pill.rs`: the tray icon with its
  menu, its picture, its flyout, and the mini monitor.
- `state/` also has the formatting in the active language, autostart, the updater gate and the tests
  of the translations.

## Files Latexo writes

| File | Where | What |
| --- | --- | --- |
| `settings.toml` | config folder (`~/.config/latexo`, `%APPDATA%\latexo`) | every setting |
| `history.tsv` | config folder | the average of every series per minute, for 24 h (none with "1 h") |
| `processes.tsv` | config folder | the most active processes of each minute, with "Keep the most active processes" |
| `window.toml` | config folder | the window size and whether it was maximized |
| `latexo.log` | `~/.local/state/latexo`, `%LOCALAPPDATA%\Latexo\logs` | the log, rotated at 5 MB, 10 files |
| `codes.tanis.latexo.desktop` | `~/.config/autostart` (Linux) | only with "Start when I log in" |
| `Latexo` value | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (Windows) | only with "Start with Windows" |
| the exported CSV | where the user saves it | the history of the last hour |
