# Agent instructions

`rayust` is a Rust program for Wayland desktops. The
[README](README.md) says what it does and how it is used.

## Rules

- **It must stay light.** Measure the program and the compositor
  (`kwin_wayland`) before and after a change to how frames are drawn, and
  update `docs/performance.md`.
- **The help is in the standard format** of cargo and the GNU tools: usage,
  commands, options, `<VALUE>` names, `[default: ...]`, and examples last.
- **The manual, the help and the `Tab` completion change together** when a
  command or a setting does: `man/rayust.1.scd`, `src/main.rs` and
  `completions/rayust.bash`.
- **The manual is written in `man/rayust.1.scd`**, in the format of `scdoc`.
  Never edit `man/rayust.1`: `scdoc < man/rayust.1.scd > man/rayust.1`
  writes it. Both are committed, so that installing does not need `scdoc`.
- **Technical detail goes in `docs/`.** The README says what the program is
  and how to use it, with a link to each document.
- **It must never get in the way.** The layer takes no clicks and no
  keyboard, and stays below windows in full screen.
- **Figures belong to themes.** A new animation is a new folder in
  `themes/`, not new code, whenever the theme format allows it.
- **A new theme is tested** as [Test a new theme](docs/testing-themes.md)
  says, before it is published.
- **No artwork with an owner**, such as film or game logos.

## Checks

Run these before a commit:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
markdownlint-cli2
```
