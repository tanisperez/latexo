# AGENTS.md

Guidance for AI agents working on Latexo.

The rules shared by every Rust desktop app (design first, stack, telaio, performance,
translations, logging, CLI, docs, releases, packaging, CI, testing) are imported below. This file
only adds what is specific to Latexo, and wins where the two differ.

@~/.claude/rust/RULES.md

## Project

Latexo ("heartbeat" in Galician) is a native system monitor for **Linux and Windows**, written in
Rust with `gpui` (through `gpui-kit`) and telaio. It draws the CPU, memory, GPU, disks, network and
temperatures over the same stretch of time, and has views for the processes and the
connections. Postino (`~/dev/vesper/postino`) is the reference implementation and ted
(`~/dev/vesper/ted`) and Hórreo (`~/dev/vesper/horreo`) the closest siblings: copy their skeleton, conventions and
patterns, and rename.

**The UI is the product.** It must look as good as the design and stay light: a monitor that
costs noticeable CPU defeats its purpose.

It is a desktop project, unrelated to the Expo mobile apps in `~/dev`. Do not reuse the
Expo/React Native conventions here.

## Decisions taken

- Name: **Latexo**. Binary `latexo`, app id `codes.tanis.latexo`, env prefix `LATEXO_`,
  repository `tanisperez/latexo`.
- Website: https://latexo.tanis.codes, made from Hórreo's: `site/`, in English. It serves
  `install.sh`.
- Downloads (decided on 2026-12-22): on Linux only the tarball with the binary and the install
  script, no deb, rpm, Arch package or AppImage. On Windows the installer and the portable zip.
- Platforms: **Linux and Windows only** (decided on 2026-11-25). No macOS build, bundle or
  workflow job; where the shared rules mention macOS, skip it.
- License: Apache-2.0, as Postino.
- Stack: Rust (edition 2024, stable toolchain) + `gpui-kit` 1.0.0 + telaio (`telaio-ui`,
  `telaio-app`, `telaio-update`) pinned to one tag in `[workspace.dependencies]`. `cargo tree -d --depth 0 | grep gpui` must stay empty.
- **Readings: `sysinfo` 0.40** (CPU, memory, disks, networks, processes, temperature sensors and
  GPUs through NVML, Vulkan and the Windows performance counters), plus Linux `/sys` readers of
  our own for what sysinfo lacks: fans (`hwmon`), the user and kernel split
  (`/proc/stat`) and the temperature of each core (`topology/core_id` matched with `coretemp`).
- **Sampling runs on a thread of its own** (`latexo-sampler`), not on gpui's background
  executor: sysinfo's GPU handles are not `Send`. It sends one sample per interval through an
  `async-channel`; the interval is an `AtomicU64` the settings update.
- **Settings is a modal**, as in the other apps (decided on 2026-12-22), with five pages: Appearance
  (the one of the sibling apps: language, theme, mode and window),
  Charts, Reading and history, System and About.
- **No side bar and no cards.** The views are in the title bar: Charts, Processes and
  Connections. The interface uses telaio's Blue Moon by default; the colors of the charts belong to the
  data and no theme changes them.
- **The Charts view is a dashboard** (design A, "Como btop", chosen on 2026-12-25): the CPU with each
  thread, the memory, then the GPU and the disk small, and the most
  active programs. Those four are fixed: Settings has no list of resources (removed on
  2026-12-25). The network and the temperature open from `Ctrl+K`. An open
  resource is still shown as lanes. The heat map of the temperature of the cores (proposal B, in the
  page "Guardado para más adelante" of the Artifact) is kept for a possible view of its own; its
  history is already recorded (`SeriesKey::CoreTemperature`).
- **0.4.0 of that view** (page "Gráficas 0.4.0" of the Artifact, decided on 2026-12-27): the threads
  have four views, all kept, with a switch (`threads_view`: meters by default, heat map, tiles and
  summary), and the temperature has a color per range. The height of the processor changes with a splitter (`charts_split`), only that one. The CPU and the
  GPU fit their scale to what they show (`fit_scale`).
- **Memory, GPU and disks of 0.4.0** (page "Memoria 0.4.0" of the Artifact, decided on 2026-12-27): the
  figures of the memory go at the right of its chart, with its modules, and never split what is in use
  by program. The GPU has its model and its temperature. The disks are a row of tiles that never grows
  nor scrolls, whatever their number: the system, the fullest ones and a button for the rest. The
  table with all of them is in the open lane.
- **What is expensive is read only when it shows** (`state/needs.rs`): the processes less often
  outside of their view, and the GPU engines only with its lane open.
- **The panel of the selected process** (`views/process_panel.rs`, `panel_state.rs`,
  `panel_tables.rs`) has parts: summary, files, connections, threads and environment. The one in
  sight is read every 2 s, all of them every 10 s for the numbers of the tabs, and the environment
  only while it shows, because it may hold passwords: never log it. Files and threads are only on
  Linux: Windows gives them through `unsafe` calls.
- **1.0.0** (pages "Procesos 1.0.0" and "Gráficas y red 1.0.0" of the Artifact, decided on 2026-12-28):
  - The search has fields (`latexo_core::search`), whose names work in every language, and offers them
    in a list under the box. The commands of the processes may hold passwords: never log them.
  - The columns of the processes are chosen (`state/columns.rs`, `process_columns`). Swap and threads
    cost one more file for each process, so they are read only while their column shows.
  - The pressure of Linux (`/proc/pressure`) is a figure in the header of its resource and a band under
    its chart, and nothing at rest (proposal A). It is called "Esperas" in Spanish.
  - The network by process comes from the TCP counters of the kernel (`sock_diag`), without a
    permission: TCP only, the user's own programs, not on Windows. What is left is always shown, as
    "Not shared out". It is read every 10 s out of sight, or the totals would miss what nobody saw.
  - The icons of the processes come from `telaio_app::program_icons`, looked up once for each process and
    never while drawing. A program without one gets a sign: a terminal under a shell, a gear if not.
- **"Who uses a file" is a filter of the list** (`views/file_filter.rs`), not a dialog. A file
  dropped on the window sets it.
- Ideas came from Argus (https://github.com/Ray-lea/Argus). It is AGPL-3.0 and Latexo is Apache-2.0:
  **never copy its code**. Services, startup programs, SMART and AI access were left out on purpose.
- Limits of each platform, because `unsafe` is forbidden and nothing runs elevated: pausing a process
  and "who uses a file" are only on Linux, "not responding" is only on Windows, and on Linux only
  root can raise a priority.
- Languages of the UI: **English** (source and fallback), **Spanish**, **Galician** and
  **Italian**.
- History: the last hour in memory, sample by sample (7200 samples, the longest range at 0.5 s),
  for the 1, 5 and 15 minute and 1 hour ranges. Besides, the average of every series over each
  minute (`latexo_core::minutes`), kept for 24 hours, or not at all with the `history_keep` setting,
  and saved in `history.tsv` every 10 minutes and on close, for the 6 and 24 hour ranges (0.2.0
  removed the 7 day one, 2026-12-25). The minutes Latexo was not running are gaps. Settings exports the last hour as
  CSV.
- **Watts, but no energy** (decided on 2026-12-25): 0.1.0 measured the energy, with the price of a kWh,
  and 0.2.0 removed it. 0.3.0 shows the watts of the processor and the GPU on Linux, as btop, and
  nothing else: no kWh, no price, no battery.
- **Only `latexo-power` has a permission** (`cap_dac_read_search`, given once with `setcap`), to read
  the watts. Latexo itself never has one and never needs sudo to run. Raise its `PROTOCOL` when it
  changes, see `docs/architecture.md`.
- **gpui stays as released** (decided on 2026-12-25): gpui 0.3.0 loads OpenGL next to Vulkan and takes
  130 MB more (#49). Its main branch has the fix; wait for the release, no patched copy.
- **No alerts** (decided on 2026-12-25): 0.1.0 had them, 0.2.0 removed the whole feature.
- Tray flyout: a click on the tray icon opens `views/flyout.rs` at the bottom right of the
  primary display (a layer shell surface on Wayland, a pop-up elsewhere). It closes when it loses
  the focus or on a second click.
- Tray icon: drawn by `views/tray_icon.rs` from the last readings of the processor, and sent only
  when the picture changes. A StatusNotifierItem on Linux (`ksni` without tokio, on the zbus and
  async-io gpui already builds; GNOME needs its AppIndicator extension, and without a watcher the
  icon is only logged as missing) and `tray-icon` on Windows, driven by the main thread's message
  loop. Both send the menu choices through a channel the window waits on. Closing the window still
  quits.
- Mini monitor ("Minimonitor" in Spanish, never "Pastilla"; `pill` in the code and
  `floating_pill` in the settings): `views/pill.rs`, a layer shell overlay on Wayland, an always-on-top pop-up
  dragged by its logo on Windows and X11.
- Keyboard: `Ctrl+K` (the palette: processes, views, lanes and actions), `Ctrl+F` (the search of the
  table shown), `Up`/`Down` (move the selection) and `Delete` (end the selected process), both only
  in Processes, `Escape` (back; in Processes the panel, then the filter), `Ctrl+,` (Settings), in `actions.rs`.
- `latexo.exe` is a **GUI subsystem** binary, unlike Postino's: Windows must never open a console with
  it (#34). Every command it runs there goes through `control::silent`.
- Start with the session: an XDG autostart entry on Linux, an `HKCU\...\Run` value written with
  `reg.exe` on Windows (no registry crate, no `unsafe`).
- Design: the prototype lives in a claude.ai Artifact (Design canvas),
  https://claude.ai/artifact/BBz9jnvQ18edWBrTdvJwki (every view in light and dark, the open lanes,
  the chart styles, the settings, the tray, the mini monitor and the icon). UI changes are
  designed there first; read its pages with the Artifact tool, never a local copy.

## Pending decisions (ask before choosing)

- **Fan curves and fan control**: the design's profiles need a board driver; Latexo only reads.
- **Windows sensors beyond sysinfo** (fans, more temperatures) need a kernel
  driver such as the one of LibreHardwareMonitor. Not planned without the user.
- **Code signing on Windows**, and an AUR package.

## Architecture

A Cargo workspace of small crates, UI kept thin. Dependency direction, no cycles, no crate
depends on `latexo-app`:

```
latexo-app ──> latexo-sensors ──> latexo-core
    ├────────> latexo-core
    ├────────> latexo-cli (standalone, depends on no other latexo crate)
    └────────> telaio-ui, telaio-app, telaio-update
latexo-power (a program of its own, only the standard library, Linux)
```

- `latexo-core`: the domain model, no IO and no gpui. `Sample` (one reading of the whole
  machine), `History` (every series aligned on one ring of times, `NaN` for gaps), the minute
  history (`minutes`: averages per minute, gaps, the `history.tsv` text format), the processes as
  rows (`process`), their last minute (`tracks`), the busiest ones (`busiest`), the connections and
  the units.
- `latexo-sensors`: reads the machine. `Sampler::new` opens the handles, `Sampler::sample`
  returns one `Sample` with rates over the time since the previous call. `linux` holds the `/sys`
  readers (each takes the root folder, so tests use fixtures), `classify` groups sensors by their
  label, `control` ends, pauses and gives priority to processes, `connections` reads the ports,
  `hardware` the memory modules and the drives, `files` who uses a file and
  which ones a process uses, and `threads` its threads. The
  `probe` example prints what a machine reports: `cargo run -p latexo-sensors --example probe`.
- `latexo-power`: tells `latexo-sensors` (`power`) the watts of the processor.
- `latexo-cli`: `-h/--help`, `-V/--version`, `IDENTITY`, `build.rs` with the commit, as
  `ted-cli`, without paths (Latexo opens no files).
- `latexo-app`: the gpui binary (`latexo`).
  - `state/`: settings, the sampling thread, the `Monitor` (everything that has been read), `needs`
    (what has to be read), value formatting in the active language, navigation, autostart, the
    updater gate, locale tests.
  - `theme/`: telaio's themes, `LatexoColors` (the colors of the data) and `metrics`.
  - `views/`: `root`, `title_bar` and `status_bar`; `dashboard`, `threads`, `memory`, `disks`, `lanes`, `open_lane` and
    `chart` (the charts);
    `pressure` and `network` (what waits, and the programs that use the network); `processes`,
    `icons` (the icon of a process), `suggestions`, `process_panel`, `panel_state`, `panel_tables`, `file_filter` and `connections`; `settings`, `palette`,
    `tray`, `tray_icon`, `flyout` and `pill`; `widgets` (the pieces of the tables).

Everything except `latexo-app` is testable with `cargo test`, with no window and no GPU.

## App-specific rules

- **Colors only from the palette** (`cx.palette()` and `LatexoColors`), sizes only from
  `theme::metrics`.
- **An idle Latexo redraws once per sample and does nothing else**: no timers, no animations.
  The sampling thread sleeps between samples; the UI task sleeps on the channel. Charts never
  draw more points than pixels (`views/chart.rs` buckets at paint time).
- **Never a made up value**: a reading the platform does not give is `None` and shows as "Not
  available" or is left out, with a note that explains why when it helps.
- A change the user sees updates `site/docs-src/pages/` in the same commit, and `make docs` passes.
- New strings go to `crates/latexo-app/locales/<area>.yml` in the four languages at once.

## Testing and debug hooks

- Unit tests in every crate; `/sys` readers with fixtures in a temporary folder.
- Visual checks in the headless sway of the shared rules (section 17), with isolated
  `XDG_CONFIG_HOME` and `XDG_STATE_HOME`. The window opens at 1280x800 in the 1600x1000 output.
- In a test that ends or pauses a process, use one of its own with a name nobody else has.
- Windows: cross-build with `cargo xwin build --release --target x86_64-pc-windows-msvc -p
  latexo-app` (an isolated rustup, see the Windows VM notes in Postino's memory) into
  `target/xwin`, copy `latexo.exe` to the `windows11` VM and run it there.
- Debug hooks, read once at startup: `LATEXO_LOG=<level>`, `LATEXO_UPDATE_URL` (updater manifest)
  and `LATEXO_OPEN=<view>`: `charts`, `processes`, `connections`, a lane open in the charts
  (`cpu`, `memory`, `gpu`, `disk`, `network`, `temperature`, `pressure`), `settings`,
  `settings-charts`, `settings-reading`, `settings-system`, `about` or `flyout`.

## Working rules

- Git remote `origin` is `tanisperez/latexo`. Commits are fine; never `git push` unless the user
  says so explicitly. Commit messages, issues and pull requests in English.
- Work is tracked in the GitHub milestone of each version (`gh issue list --milestone X.Y.Z`).
  Complex issues go on a branch.
- Keep changes small and traceable to the request. Do not refactor unrelated code.
- Run `make format`, `make lint` and `make test` before considering a task done.
- GPUI evolves quickly. Read the pinned `gpui-kit` source in `~/.cargo/registry/src/` instead of
  relying on memory of its API. `use gpui_kit::*` brings gpui's `test` macro into scope: test
  modules of view files import what they test by name instead of `use super::*`.
- Writing style: never use the em dash in code, comments, docs or translations.

## Commands

See `make help`. Main targets: `run`, `build`, `release`, `check`, `lint`, `format`, `test`,
`dist`, `install`, `docs`, `site`, `screenshots`.
