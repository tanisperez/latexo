//! The keyboard shortcuts: their actions and their keys.

use gpui_kit::{App, KeyBinding, actions};

actions!(
    latexo,
    [
        /// Puts the cursor in the search box of the table shown, or of the processes from the
        /// other views (`Ctrl+F`).
        FocusSearch,
        /// Opens the palette: processes, views and actions (`Ctrl+K`).
        OpenPalette,
        /// Ends the selected process, after the confirmation (`Delete`, on the Processes screen).
        EndProcess,
        /// Forgets the stretch of time selected in the charts, or closes the open lane. In
        /// Processes, closes the panel and then the filter by file (`Escape`).
        Back,
        /// Shows Settings (`Ctrl+,`).
        OpenSettings,
        /// Selects the process above (`Up`, on the Processes screen).
        SelectPrevious,
        /// Selects the process below (`Down`, on the Processes screen).
        SelectNext,
    ]
);

/// The key context of the window while the Processes screen is shown.
pub const PROCESSES_CONTEXT: &str = "LatexoProcesses";

/// Binds the keys of the actions above.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-f", FocusSearch, None),
        KeyBinding::new("ctrl-k", OpenPalette, None),
        KeyBinding::new("delete", EndProcess, Some(PROCESSES_CONTEXT)),
        KeyBinding::new("ctrl-,", OpenSettings, None),
        KeyBinding::new("escape", Back, Some("Latexo")),
        KeyBinding::new("escape", Back, Some(PROCESSES_CONTEXT)),
        KeyBinding::new("up", SelectPrevious, Some(PROCESSES_CONTEXT)),
        KeyBinding::new("down", SelectNext, Some(PROCESSES_CONTEXT)),
    ]);
}
