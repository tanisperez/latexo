# Latexo

[![Latest release](https://img.shields.io/github/v/release/tanisperez/latexo)](https://github.com/tanisperez/latexo/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/tanisperez/latexo/build.yml?branch=main)](https://github.com/tanisperez/latexo/actions/workflows/build.yml)
[![License](https://img.shields.io/github/license/tanisperez/latexo)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-Linux%20%C2%B7%20Windows-blue)

Latexo ("heartbeat" in Galician) is a native system monitor for Linux and Windows, written in Rust.
It draws the processor, the memory, the graphics card, the disks, the network and the
temperatures over the same stretch of time, from the last minute to the last day, and tells which
processes were busy at each moment.

[Website](https://latexo.tanis.codes) · [Documentation](https://latexo.tanis.codes/docs/) ·
[Download](https://latexo.tanis.codes/install.html)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="site/img/hero-dark.webp">
  <img alt="Latexo's charts: the CPU with each core and its temperature, the memory, the GPU, the disk and the most active programs" src="site/img/hero-light.webp">
</picture>

- **Charts**: the processor with each thread and its temperature, the memory, the GPU, the disk and
  the most active programs in one view. The pointer reads every chart at that moment, a drag
  selects a stretch, and a click on a resource opens it with its cores, engines, volumes or
  sensors. On Linux, also how long the programs wait for each resource, and what each one receives
  and sends.
- **Processes** as applications, as a tree or as a list, each with its icon and its last minute.
  Search by name, command, user or path, and choose the columns. End, pause or give another priority
  to one, once or every time it opens.
- **Connections**: which process uses each port. And which one uses a file (Linux).
- **Tray and mini monitor**: an icon that draws the processor, a flyout with the last minutes, and a
  mini monitor that stays above the other windows.
- **History**: the average of each minute for a day, on this computer only.
- **Light**: the processes are read less often while no list shows them. An idle Latexo draws once per reading.
- Blue Moon, Indigo and Graphite, light and dark. English, Spanish, Galician and Italian.

## Install

**Linux** (x86_64), on any distribution, for the current user:

```sh
curl -fsSL https://latexo.tanis.codes/install.sh | bash
```

**Windows** 10 and 11: the installer or the portable zip of the
[latest release](https://github.com/tanisperez/latexo/releases/latest). The installer needs no
administrator.

Some readings need more than a normal user can read: on Windows the fans and most temperatures
need a driver. Latexo shows what the computer
gives and never makes a value up.

## Building from source

Rust stable (see `rust-toolchain.toml`). On Linux, the development packages of Wayland, X11,
xkbcommon, fontconfig and Vulkan (the list is in `.github/workflows/build.yml`).

```sh
make run       # debug build and run
make install   # optimized build, installed under ~/.local
make test      # every test
make help      # every target
```

## Documentation

The user docs are at [latexo.tanis.codes/docs](https://latexo.tanis.codes/docs/). For developers:

- `docs/architecture.md`: the crates, the sampling thread and the files Latexo writes.
- `docs/design-system.md`: colors, sizes and views, from the design.
- `docs/i18n.md`: translations.
- `docs/releasing.md`: how a version is released.

## Built with

- [Rust](https://www.rust-lang.org)
- [gpui-kit](https://crates.io/crates/gpui-kit), Zed's GPU accelerated UI framework with its
  components
- [telaio](https://github.com/tanisperez/telaio), the design system and application shell shared
  with Postino, ted and Hórreo
- [sysinfo](https://crates.io/crates/sysinfo), the readings shared by Linux and Windows

## License

Apache-2.0, see [LICENSE](LICENSE) and [NOTICE](NOTICE).
