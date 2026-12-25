# Linux packaging

| File | Purpose |
| --- | --- |
| `codes.tanis.latexo.desktop` | desktop entry |
| `package.sh` | the release tarball: the binary, `latexo-power`, the desktop entry, the icons and the install script |
| `test-install.sh` | tests the install script, `site/install.sh`, against fake releases, without network |

Latexo has no deb, rpm, Arch package or AppImage: on any distribution the install script puts the
tarball under `~/.local`, and the in-app updater keeps it up to date.
