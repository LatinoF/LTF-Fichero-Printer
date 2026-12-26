<div align="center">

<img src="docs/images/logo.png" width="96" alt="LTF Fichero Printer logo">

# LTF Fichero Printer

**Design and print 30 x 14 mm labels on a Fichero Bluetooth label printer.**

[![Release](https://img.shields.io/github/v/release/LatinoF/LTF-Fichero-Printer?style=flat-square)](https://github.com/LatinoF/LTF-Fichero-Printer/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](LICENSE)
![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat-square&logo=windows)
![Rust](https://img.shields.io/badge/Rust-WinUI%203-B7410E?style=flat-square&logo=rust)
![AI-assisted](https://img.shields.io/badge/AI-assisted-8A2BE2?style=flat-square)

</div>

> [!NOTE]
> **AI-assisted project.** The code was written largely with AI tools, under the author's direction.

![Editor](docs/images/editor.png)

## Features

- **What you see is what prints**: the label is shown dot by dot, exactly as the printer burns it.
- **Text** in every font of the PC, sized by itself to fill its place.
- **QR codes and barcodes**: Code 128, EAN-13, and EAN-8, drawn in whole dots so they stay sharp.
- **Dates**: today's or some days later, always up to date when printed.
- **Symbols, pictures, and shapes**: pictures become clear black dots as a drawing, a photo, or solid black, frames and lines can have any thickness.
- **Preview first**: something new is set up and placed before it is added to the label.
- **Layers**: a list of everything on the label, to select, reorder, and delete.
- **Moving and resizing** with the mouse or the arrow keys, with undo and redo.
- **Drag and drop**: drop pictures from Explorer onto the editor.
- **All labels are kept**: open, rename, copy, or print one again at any time.
- **Direct Bluetooth printing**: up to 99 copies, with battery level, darkness, and print position. No driver, phone, or account.
- **Fluent design**: light and dark themes, accent colors, icon libraries, and fonts.
- **Updates** from GitHub releases.

![Labels](docs/images/labels.png)

![Printer](docs/images/printer.png)

## Install

1. Download `LTF-Fichero-Printer.exe` from the [latest release](https://github.com/LatinoF/LTF-Fichero-Printer/releases/latest). It is a single file, with nothing to install.
2. It needs the [Windows App Runtime](https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads) and the [Visual C++ Redistributable](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist).
3. Turn the printer on and pair it once in the Bluetooth settings of Windows. The app finds it by itself.

It is made for the Fichero printer that calls itself `FICHERO_...` (model D11s) with labels of 30 x 14 mm. Other sizes are not supported. This project is not affiliated with Fichero or the maker of the printer.

New versions can be installed from **Settings > General**, or automatically.

## Build

```powershell
cargo build --release --target x86_64-pc-windows-msvc
```

This needs Rust with the `x86_64-pc-windows-msvc` target, Visual C++ Build Tools, and the Windows SDK.

## License

[MIT](LICENSE). Bundled fonts and icons keep their own licenses, listed in [`assets/licenses`](assets/licenses). The vendored `windows-reactor` crate is under MIT or Apache 2.0.
