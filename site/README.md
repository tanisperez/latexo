# Latexo website

https://latexo.tanis.codes, made from Hórreo's: plain HTML, CSS and JavaScript. The `Website`
workflow publishes it on every push to `main` that touches `site/`, and after each stable release.

- `index.html` and `install.html`: the home and download pages, written by hand.
- `install.sh`: the install script for Linux, tested by `packaging/linux/test-install.sh`.
- `docs-src/`: the sources of the user docs. `make docs` writes `docs/`, `sitemap.xml` and
  `llms.txt`, which git ignores. It fails on a broken link, a missing image or an em dash.
- `screenshots/`: `make screenshots` takes `img/*.webp` again, light and dark, and `img/og.png`. The
  app runs in a headless sway and a sandbox with made-up processes, connections and history, so
  nothing of the computer shows.

`make site` serves it on http://127.0.0.1:8000.
