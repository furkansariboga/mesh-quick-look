<img src="docs/icon.png" width="128" alt="">

# Mesh Quick Look

Select a simulation mesh in Finder, press Space, and look at it in 3D, with its
results as colors. Zoom, move and rotate it with a mouse or a trackpad. For
macOS, free and open source.

![A plate with a hole, colored by stress, with a color scale](docs/preview.png)

[Türkçe](README.tr.md)

## Files it opens

| Files | Extensions | What is read |
| --- | --- | --- |
| VTK, legacy | `.vtk` | Text and binary; surfaces, unstructured, structured and rectilinear grids, image data |
| VTK, XML | `.vtu` `.vtp` `.vts` `.vtr` `.vti` | Text, base64 and raw data; zlib, LZ4 or no compression; both byte orders |
| Gmsh | `.msh` | Versions 2, 4.1 and 4.2, text and binary, with node and element results |
| Abaqus input | `.inp` | Nodes, elements, sets, generated nodes and elements, parts and instances |

- Solids are shown by their outer surface. Shells, lines and points are shown too.
- Elements with nodes on their edges (second order) are supported.
- Results are shown with a color scale, its smallest and largest value, and the
  name of the result. Choose another result, a component, or a time step in the
  bar at the bottom.
- A mesh without results is colored by its groups, sets or parts.
- The number of nodes and elements is shown at the top.
- Finder also gets thumbnails.

## Install

Needs macOS 10.15 or later. One app runs on both Intel and Apple silicon Macs.

### With Homebrew

```bash
brew install --cask furkansariboga/tap/mesh-quick-look
```

Homebrew does not run on macOS 10.15. There, use the zip.

### With the zip

1. Download `MeshQuickLook-….zip` from the [releases](../../releases) and open it.
2. Move **Mesh Quick Look** to your Applications folder.

### Open the app once

```bash
open "/Applications/Mesh Quick Look.app"
```

This tells macOS about the Quick Look extension. Then select a mesh in Finder and
press Space. Open the app once after each update too, also after `brew upgrade`:
the preview can stop working until you do.

The app is signed ad hoc and not notarized, because that needs a paid Apple
account. If macOS refuses to open it the first time, choose **Open Anyway** in
System Settings > Privacy & Security, or run this in Terminal:

```bash
xattr -dr com.apple.quarantine "/Applications/Mesh Quick Look.app"
```

The Homebrew cask removes this mark from the app, so Gatekeeper does not check
it. If you do not want this, use the zip.

## Controls

| | Trackpad | Mouse |
| --- | --- | --- |
| Rotate | Click and drag | Drag |
| Move | Two fingers | Right-drag, middle-drag or Shift-drag |
| Zoom | Pinch, or Option + two fingers | Wheel, or Option-drag |
| Turn the picture | Twist with two fingers | |
| Show everything | Double-click, or double-tap with two fingers | Double-click |

The bar at the bottom changes what dragging does, has standard views, and turns
the borders of the elements on and off.

## Limits

- An `.inp` file has no results. Results in `.odb` files are not supported.
- A preview can only read the file that is shown. Data in other files
  (`*INCLUDE` in `.inp`, `.pvtu` and similar) is not shown, and the preview says so.
- Curved edges of second-order elements are drawn with straight lines between
  their nodes.
- Gmsh version 1 and 4.0 files are not supported. Other kinds of `.msh` and
  `.inp` files get a message.
- Files above 1.5 GB are not opened. Files above 150 MB get no thumbnail.
- Very large structured grids are drawn with fewer lines.

## If the preview does not appear

- Open the app. It says whether the extension is active.
- Another app can give your files its own type. See which type macOS uses:

  ```bash
  mdls -name kMDItemContentType part.vtu
  ```

  If it does not start with `io.github.furkansariboga`, please open an issue that names it.
- Restart Quick Look:

  ```bash
  qlmanage -r
  ```

## Privacy and safety

The app does not use the network. The extensions run in the macOS sandbox and can
only read the file that is shown. All readers are written in Rust, with unsafe
code only at the border to C. They have limits for time and memory. The tests also
read damaged files.

## Build

Needs Xcode, Rust (with `rustup`) and CMake.

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
```

```bash
scripts/build.sh
```

This builds, runs the tests, and writes the app and the zip to `dist/`.
`cargo test` in `core/` tests the readers. `scripts/install.sh` installs the app for
your user account, and `scripts/uninstall.sh` removes it.

| Folder | What it holds |
| --- | --- |
| `core/` | Mesh readers, surfaces, results, camera and thumbnail drawing, in Rust |
| `mac/` | App, preview extension and thumbnail extension, in Objective-C++ |
| `packaging/icon/` | The app icon; `scripts/make-icon.sh` makes it |
| `tests/` | Tests of the app; `verify_quicklook.py` checks an installed build with `-DMQL_DIAGNOSTICS=ON` |

All sample files are made by `core/examples/make-samples.rs`. The plate in the
picture shows the solution of G. Kirsch for a pulled plate with a hole.

macOS 10.15 is the build target, but no test has run on a 10.15 machine yet.
Reports are welcome.

## Contact

Report problems in the [issues](../../issues), or write to furkansaribogaci@gmail.com.

## License

[MIT](LICENSE). The app includes some Rust libraries under similar licenses. See
[third_party/NOTICES.md](third_party/NOTICES.md). The app contains these texts too:
choose **Show Licenses** in its menu.

The names VTK, Gmsh and Abaqus are only used to say which files the app opens.
They belong to their owners. This project is not affiliated with them.
