//! The in-app updater, as Postino's: Latexo's [`SETUP`] for telaio-app's `Updater`, which runs
//! the checks, the downloads and the installs (`views/update.rs` holds the glue).
//!
//! The feature exists only in builds made with `LATEXO_UPDATER=github` (the release CI sets it for
//! Windows and Linux) on a platform `telaio-update` knows. On Linux, a copy the install script
//! installed in a prefix the user can write (`~/.local` by default) downloads and installs updates
//! like Windows; the other manual installs (the tarball, the AppImage, a script install under
//! `/usr/local`) only announce new versions, and a package managed copy (deb, rpm, Arch) shows
//! nothing.

use telaio_app::update::UpdaterSetup;
use telaio_update::UpdaterConfig;

/// Latexo's updater: releases of `tanisperez/latexo`, `LATEXO_UPDATE_URL` to test an update between
/// pre-releases (`docs/releasing.md`).
pub const UPDATER: UpdaterConfig = UpdaterConfig {
    owner: "tanisperez",
    repo: "latexo",
    app_name: "Latexo",
    dir_name: "latexo",
    url_env: "LATEXO_UPDATE_URL",
    version: env!("CARGO_PKG_VERSION"),
};

/// What Latexo tells telaio-app's `Updater`.
pub static SETUP: UpdaterSetup = UpdaterSetup {
    config: UPDATER,
    build_flag: option_env!("LATEXO_UPDATER"),
    install_command: "curl -fsSL https://latexo.tanis.codes/install.sh | bash",
};
