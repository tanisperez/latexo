# Windows packaging

`latexo.exe` is a GUI subsystem binary (`windows_subsystem` in `main.rs`), so Windows never opens a
console with it. Postino's is a console one because its commands run in scripts; Latexo only has
`--help` and `--version`, which on Windows print when their output is redirected.

`latexo.iss` is the Inno Setup script of the installer, built by `release.yml`.
