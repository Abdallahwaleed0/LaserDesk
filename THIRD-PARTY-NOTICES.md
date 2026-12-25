# Third-party notices

LaserDesk itself is under the MIT licence (see `LICENSE`). It includes or builds on the following.

## In this repository

| What | Where | Licence |
|---|---|---|
| Inter font family, © The Inter Project Authors | `core/fonts/` | SIL Open Font License 1.1 (`core/fonts/OFL.txt`) |
| `iced_graphics` 0.14.0, © Héctor Ramón and the iced contributors, with one change (caret of right-to-left text, `src/text/editor.rs`) | `vendor/iced_graphics/` | MIT (`vendor/iced_graphics/LICENSE`) |
| Fira Sans and the iced icon font, shipped with `iced_graphics` | `vendor/iced_graphics/fonts/` | Fira Sans: SIL Open Font License 1.1; icons: MIT, as iced |
| Flag of Iraq from the flag-icons project, © Panayiotis Lipiridis | `app/assets/iraq.svg` | MIT |

## Knowledge about the laser board

The command numbers and the start-up sequence of the JCZ LMC board were learned from two open projects.
No source code of either is included; LaserDesk's driver is written new, in Rust.

- **MeerK40t** and its `balormk` driver, © 2021 meerk40t, MIT licence. <https://github.com/meerk40t/meerk40t>
- **Balor** by Bryce Schroeder, the first open description of the LMC protocol.

## Rust crates

The program is built from the crates listed in `Cargo.lock`, each under its own open source licence
(mostly MIT or Apache-2.0). `cargo tree` shows them; a tool such as `cargo-about` or `cargo-license`
prints every licence.

## Trademarks

EZCAD is a product of Beijing JCZ Technology Co., Ltd. Adobe Illustrator is a trademark of Adobe.
These names are used only to say which files and machines LaserDesk works with.
