<p align="center"><img src="app/assets/laserdesk.png" width="96" alt="LaserDesk icon"></p>
<h1 align="center">LaserDesk</h1>
<p align="center"><b>A free, open source alternative to EZCAD2</b><br>
Marking software for galvo lasers (fiber, CO2, UV) with JCZ / BJJCZ LMC control boards, written in Rust.</p>

![LaserDesk main window](docs/screenshots/main.png)

LaserDesk drives the same control boards that EZCAD2 drives, on the laser you already have. It aims to be
the best open alternative to EZCAD2: a modern window, real Arabic text, tags that arrive from your
website, camera positioning, and it opens your old `.ezd` files.

> [!WARNING]
> **A laser can blind and burn.** LaserDesk is alpha software. The developer has tested it on a real
> galvo laser, where it marks correctly, and it passes its automatic tests against a simulated board.
> Other boards, lasers and lenses can behave differently. For your first test: laser glasses on,
> emergency stop in reach, low power on scrap, and check **Red light**, then a small square, then
> **Stop (F4)** during a long mark. You use it at your own risk (MIT licence, no warranty).

## Contents

- [Features](#features)
- [Screenshots](#screenshots)
- [LaserDesk and EZCAD2](#laserdesk-and-ezcad2)
- [Get started](#get-started)
- [Change the laser's USB driver](#change-the-lasers-usb-driver)
- [Build from source](#build-from-source)
- [What is not there yet](#what-is-not-there-yet)
- [Developer and contact](#developer-and-contact)
- [Licence and credits](#licence-and-credits)

## Features

### Draw and edit
- Lines, arcs through three points, rectangles, circles, ellipses, polygons, stars, spirals, points.
- **Text typed directly on the field**, with any installed font or the built-in single-line font,
  text on a circle, slant, spacing and width.
- **Arabic and mixed Arabic/English text** shaped and ordered correctly, with Arabic digits.
- **Barcodes:** QR, Data Matrix, Code 128, Code 39, EAN-13, EAN-8, UPC-A, ITF.
- **Variables in text and codes:** `{serial}`, `{date}`, `{time}`, week, shift and more. Serial numbers
  count up with every finished mark.
- **CAD tools:** parallel offset, round corners, arrays in rows and columns, move / copy / rotate from a
  base point, typed sizes while drawing, angle steps (90°, 45°, 30°, 15°), snapping to corners, middles,
  centres and a grid, smart guides, measure tool.
- Group, lock, hide, align, mirror, undo and redo.
- A ribbon that opens the right tab for what you select, and a **search box (Alt+Q)** for every command.

### Import and export
- **EZCAD2 `.ezd` files**: shapes, fills, texts, pictures and the pen speed and power. A batch converter
  turns a folder of `.ezd` files into LaserDesk projects.
- **SVG, DXF, PLT / HPGL, Adobe Illustrator `.ai`**, and pictures (PNG, JPG, BMP, GIF, TIFF, WebP).
- **Picture to outlines:** turn a logo picture into clean vector lines.
- Export the laser path as SVG or a preview as PNG.

### Work without worries
- **Autosave:** the open project is copied every few seconds. After a power cut or a crash LaserDesk
  offers the work again.
- **Recent projects** in the *File* tab.
- **Arabic or English window:** *View > Arabic menus*.

### Marking
- **256 pens** like EZCAD2: speed, power, frequency, pulse width (MOPA), loop count, delays, wobble.
- **Hatch fills:** up to four fills per object, each with its own angle, spacing, pen and mode.
- **Sharp small text:** filled letters and shapes keep their drawn size, because the width of the laser
  line is taken into account.
- **Photos** marked as dots, with three dithering methods, or in **true grey**, where the power follows
  the brightness (not tested on a real laser yet).
- **Preview (Ctrl+P):** watch the laser lines on the screen, in their order and at their speed.
- **Pause and continue (F7)**, time left, the object being marked lights up, and a sound at the end.
- **Job history:** every finished mark with date, serial number and pen values. Bring good values back
  with one click, or save the list as a table for Excel.
- **11 material presets** as starting points (steel, aluminium, brass, plastics and more) and a
  **test grid** that marks squares with rising power and speed to find the right values.
- **Red light preview**, footswitch start, repeat counts, pause between marks.
- **Rotary** for rings, pipes and cups (chuck or rollers).
- **Large designs in parts:** a design bigger than the field is marked piece by piece.
- **Jig:** several parts in one run, with saved layouts.
- **Lens calibration wizard** (English and Arabic) and EZCAD2 `.cor` correction files.
- A **simulator**, so you can try everything without a laser.

### Production
- **Website inbox:** finished tags (DXF, or just the data for a template) arrive from your website,
  and the website hears which tags were really marked. A small Flask add-on is included; see
  [WEBSITE_SETUP.md](WEBSITE_SETUP.md). A watched folder works too. A tag never marks by itself.
- **Templates:** design a tag once with `{fields}`, fill it by hand or from the website.
- **Camera positioning:** lay the picture of a USB camera under the design and drag the design onto
  the real part.
- **Backup and restore** of all settings in one file.

### Safety
- **Stop (F4)** works at any time, also while a dialog is open.
- If the USB connection is lost, LaserDesk says plainly that the laser may still be on and to use the
  emergency stop. It never sends marking data twice.
- Pen values that the board cannot carry out are refused before the mark starts.
- A crash watcher writes down what happened, so a problem can be reported and fixed.

## Screenshots

| | |
|---|---|
| ![Marking on the simulator](docs/screenshots/marking.png) **Marking**, with progress and the red-light frame | ![Text tab](docs/screenshots/text.png) **Text** with serial numbers; the tab follows the selection |
| ![Arabic text](docs/screenshots/arabic.png) **Arabic** and mixed text | ![Machine settings](docs/screenshots/machine.png) **Machine settings**: laser type, field, rotary, red light |
| ![Preview of the job](docs/screenshots/preview.png) **Preview**: the laser lines play on the screen before you mark | ![Job history](docs/screenshots/history.png) **Job history** with serial numbers and pen values |
| ![Arabic window](docs/screenshots/arabic_window.png) **The window in Arabic** | |
| ![Modify tab](docs/screenshots/modify.png) **Modify**: hatch, offset, arrays, corners | ![About window](docs/screenshots/about.png) **About** |

## LaserDesk and EZCAD2

| | LaserDesk | EZCAD2 |
|---|---|---|
| Price and source | Free, open source (MIT) | Closed source, comes with the board |
| Control boards | JCZ LMC V2 / V4 over USB (`9588:9899`) | JCZ LMC |
| Opens `.ezd` files | Yes (import and batch convert) | Yes (its own format) |
| Runs on | Windows; builds on Linux and macOS (not tested there with a laser) | Windows |
| Tags straight from a website | Yes | No |
| Tested on real machines | Yes, on the developer's machine; few others so far | Yes, for many years |

LaserDesk does not yet have everything EZCAD2 has. See [what is not there yet](#what-is-not-there-yet).
EZCAD is a product of Beijing JCZ Technology. LaserDesk is an independent project and is not connected
with or endorsed by JCZ.

## Get started

1. Build `LaserDesk.exe` ([Build from source](#build-from-source)), or take a ready program from the
   [Releases](../../releases) page when one is published.
2. **Try it without a laser:** *Laser > Device*, tick **Simulator**, *Save*, then **Connect**.
   Open `examples/demo.gfm` and press **Mark (F2)**.
3. **With your laser:** change the USB driver once (next section), untick Simulator, choose your laser
   type and field size, and connect.
4. Read the [user guide](docs/USER_GUIDE.md) for every tool, key and window.

## Change the laser's USB driver

EZCAD2 and LaserDesk need different Windows drivers for the board. You switch once, and you can always
switch back. The short version:

1. Close EZCAD2. Plug in the board and switch the machine on.
2. In **Device Manager**, check the board's hardware id. If it is `9588:9980`, the board is waiting for
   its firmware: give that device the **EZCAD2 driver** and replug, so it becomes `9588:9899`.
3. Start **[Zadig](https://zadig.akeo.ie)**, *Options > List All Devices*, pick the device with USB ID
   **`9588 9899`**, choose **WinUSB**, press **Replace Driver**.
4. In LaserDesk press **Connect**.
5. To go back to EZCAD2, put the EZCAD2 driver back on the board in Device Manager.

**The full guide with every click, the error messages and the way back is in
[docs/DRIVER.md](docs/DRIVER.md).**

## Build from source

You need [Rust](https://rustup.rs) 1.89 or newer.

```
git clone https://github.com/Abdallahwaleed0/LaserDesk.git
cd LaserDesk
cargo build --release -p laserdesk      # the program: target/release/laserdesk(.exe)
cargo test --workspace                  # all tests, against the simulated board
```

- Windows program from Linux: install `mingw-w64`, then
  `cargo build --release -p laserdesk --target x86_64-pc-windows-gnu`.
- Linux needs the usual X11 / Wayland libraries, and the udev rule in `linux/` for the board.
- Website inbox tests: `PYTHON=python3 cargo test -p laserdesk-core --test inbox -- --include-ignored`
  (needs Python with Flask).

| Folder | What is in it |
|---|---|
| `core/` | The engine without a window: drawing, text, hatch, import, the LMC board, inbox |
| `app/` | The window, built with [iced](https://iced.rs) |
| `website_addon/` | The Flask add-on for your website, and a demo site |
| `examples/` | Sample projects and import files |
| `installer/` | Inno Setup script and the safe-graphics starter |
| `vendor/iced_graphics/` | iced 0.14 with two fixes for right-to-left text |
| `docs/` | User guide, driver guide, screenshots |

The reference files in `core/tests/golden` were written by the earlier Python version of LaserDesk; the
tests check that the Rust engine sends the same commands to the board.

## What is not there yet

- Reports from many different machines. It works on the developer's laser; please report how it does on yours.
- Input / output and wait steps inside a job (for automatic feeding).
- A right-to-left layout. The menus can be Arabic, but the parts of the window stay where they are.
- True grey photos on the rotary.
- A signed program. Windows shows "Windows protected your PC" for an unsigned
  program: *More info*, then *Run anyway*.
- Windows 7 and 8. LaserDesk needs Windows 10 or 11.
- Pause, true grey, the rotary and the camera were tested with the simulator and test pictures only.

## Developer and contact

<img src="app/assets/iraq.svg" width="40" alt="Flag of Iraq">

Developed by **Abdallah Waleed**, Iraq.

- Email: abdowaleed50@gmail.com
- Phone: +964 781 334 4666
- Problems and ideas: please open an [issue](../../issues).

LaserDesk was called GalvoForge in its early versions. Settings and projects from that time are taken
over automatically.

## Licence and credits

LaserDesk is released under the [MIT licence](LICENSE). Other people's work that it builds on is listed
in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md). What is known about the LMC board's commands comes
from the open work of the **Balor** project and **MeerK40t**'s `balormk` driver.
