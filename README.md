# Sidebar PDF

Windows x64 prototype for local PDF reading, tab groups, split views, and annotations. Built with Rust, GPUI, PDFium, and SQLite.

## Try the Windows build

Run **dist/Sidebar PDF.exe**. Choose **Open PDFs**, drag files onto the window, or pass one or more PDF paths on the command line. No installer or PDFium download is needed at runtime. The bundled library is extracted to the local cache on first use.

**Try annotations on a copy first. Ctrl+S replaces the original PDF.** This prototype keeps a temporary backup while writing, then removes it after verification. It does not maintain permanent backups or support undo across a save. Use trusted documents while the PDF engine runs in-process.

### Choose a theme and accent color

Click the gear at the bottom of the sidebar or press **Ctrl+,** to open **Settings**. Under **Theme**, choose **Use system default**, **Light**, or **Dark**. The default follows your system as it changes.

Under **Accent color**, pick a swatch to change buttons, icons, and selections. Blue is the default. Choose Purple for the original look. Both settings take effect immediately and are saved in the local workspace. PDF pages, annotations, and tab group colors stay unchanged.

Use Up and Down to change the theme, Left and Right to change the accent, and Enter or Escape to close Settings.

### Organize documents

- Right-click a tab or click the active tab's **…** for pinning, grouping, and **Open beside**. Ctrl-click or Shift-click to select multiple tabs before grouping or closing them.
- Drag tabs before other tabs, onto group headers, or onto **Open tabs** to ungroup them. Drag a group onto another group to reorder it. Use a group's **…** to rename, recolor, ungroup, or close it.
- Drag the sidebar edge to resize. Use Ctrl+B to collapse it, then hover over the rail to see filenames.
- Click the split icon to show a second view of the current file. To compare two files, right-click another tab and choose **Open beside**. Click a pane to focus it. Drag the center divider to resize. The split icon returns to the focused view and keeps both tabs.

### Read and annotate

With the pointer over a PDF, spread two fingers on the trackpad to zoom in or pinch them together to zoom out. Slide both fingers together to scroll. In split view, the gesture affects the pane under the pointer.

Scroll through pages, click the page counter to jump, or use the fit and rotation buttons. The zoom percentage is relative to fit width. In selection mode, drag across text, double-click a word, or triple-click a line. Press Ctrl+C to copy. Click elsewhere to clear the selection.

Open the pencil toolbar. Choose highlight or underline and drag over text. For a note, click the page, type the note, then press Enter. Click a note with the selection tool to read it in the status bar. Drag to draw ink, rectangles, and ellipses. Click the thickness value to cycle widths. The eraser removes a whole unsaved mark. A dot on a tab indicates pending changes.

| Shortcut | Action |
| --- | --- |
| Ctrl+O / Ctrl+W | Open files / close focused tab |
| Ctrl+R | Refresh the focused PDF from disk, keeping your view. Save or discard unsaved annotations first. |
| Ctrl+Shift+T | Reopen the last closed batch, including groups |
| Ctrl+Tab / Ctrl+Shift+Tab | Cycle tabs forward / backward |
| Ctrl+Shift+A / Ctrl+B | Search tabs / toggle sidebar |
| Ctrl+F / F3 | Find a page containing text / find next matching page |
| Ctrl+G / Page Up / Page Down | Jump to a page / previous / next |
| Ctrl+wheel / Ctrl+0 | Zoom / fit width |
| Ctrl+Z / Ctrl+Y / Ctrl+S | Undo / redo unsaved annotations / save to PDF |
| Enter / Escape | Accept input / cancel or return to selection |

## Session and recovery

The local SQLite workspace stores paths, grouping, reading positions, and pending marks. It restores the focused file first and opens the other visible file in split view. Sleeping tabs keep their metadata until selected. Two views of a file share pending edits.

The default folder on Windows is under **%LOCALAPPDATA%** in the Sidebar PDF application directory. Set **SIDEBAR_PDF_HOME** to a separate folder to isolate a test session. Running a second instance with the same profile forwards file paths to the first window. No account or sync is involved.

Completed unsaved marks are restored from the workspace after a restart. The app checks the source hash before saving and blocks a changed, read-only, or signed source. A changed source with a pending draft requires review. Keep a copy of both the workspace and the PDF before discarding a draft you need. Full conflict recovery and a crash during replacement still need more testing.

## Build and verify

Use stable Rust with the MSVC toolchain, Windows SDK, and Visual Studio C++ build tools. The first build needs network access for Cargo dependencies and the pinned PDFium binary. Keep Cargo.lock. The bundled PDFium 8066 works with pdfium-render 0.9.4. Version 0.9.7 requested a missing export on Windows.

```powershell
cargo run --locked --release
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --features pdf_oxide -- --nocapture
```

The optional comparison reads the same small test document before and after saving. It reports whether each annotation region changes. On this sample PDFium and MuPDF displayed all six marks. PDF Oxide 0.3.78 displayed none. MuPDF's editing API did not enumerate the directly embedded annotation dictionaries. Interoperability with other editors, including Acrobat and Edge, needs more testing.

To package the Windows build, run `scripts\package.ps1`. It builds the release executable and produces two files in **dist**:

- **Sidebar PDF.exe** is the portable build. Run it from any folder. It installs nothing.
- **Sidebar-PDF-Setup-*version*.exe** is the installer. Building it requires Inno Setup 6.3 or later (`winget install JRSoftware.InnoSetup`). Pass `-PortableOnly` to skip it, or `-SkipBuild` to package the existing release build.

The installer script is `installer/sidebar-pdf.iss`, and the version comes from Cargo.toml. Setup installs for the current user without an admin prompt by default, with an option at the start to install for all users. It adds a Start menu shortcut and offers these choices:

- **Update the existing installation.** This page appears only when Setup finds an earlier install. Leave it ticked to replace the program in its current folder. Untick it to remove the old copy and pick a new folder. The saved workspace is kept either way. Setup warns before installing an older version over a newer one.
- **Create a desktop shortcut.** Unticking it during an update removes the existing shortcut.
- **Open .pdf files with Sidebar PDF by default.** Setup registers the app for **Open with** and **Default apps** in every case. Windows does not let installers override a default app the user picked. If another app is already the default, Setup offers to open **Default apps** so you can choose Sidebar PDF.
- **Launch Sidebar PDF** on the last page.

Setup closes a running copy before it replaces files. To update, run a newer installer. Your previous choices are preselected. For an unattended update, run `Sidebar-PDF-Setup-x.y.z.exe /VERYSILENT /SUPPRESSMSGBOXES`. To uninstall, use **Settings > Apps > Installed apps**. Uninstalling removes the program, shortcuts, and file association. It then asks whether to delete the saved workspace in %LOCALAPPDATA%\Sidebar PDF. It never touches your PDF files. Keep the `AppGuid` in the installer script unchanged, because Setup uses it to find earlier installs.

The build script renders the app icon from `assets/icon/sidebar-pdf.svg` (32 px and larger) and `assets/icon/sidebar-pdf-small.svg` (16–24 px). It embeds the icon in the executable with the product name and version, so the file, window, and taskbar icons need no separate files. Edit the SVGs and rebuild to change the icon. If Explorer still shows an old icon for an existing path, sign out or run `ie4uinit.exe -show`.

For a GPUI frame test, set **SIDEBAR_PDF_HOME** to an isolated session directory and **SIDEBAR_CAPTURE** to an output PNG path. Run `cargo run --locked --features visual-test` with optional PDF paths following `--`. The test build opens the annotation toolbar, renders a frame, and exits.

## Remaining work

- Verify live keyboard, pointer, drag-and-drop, and file dialog behavior end to end. GPUI render tests check the scene only.
- Add PDF outline, thumbnail and annotation panels, clickable links, precise search-result highlighting, and editing of existing saved annotations.
- Improve selection on rotated or complex text, input methods, high-zoom detail, and restoration across page-size changes. Position currently uses a page-relative top offset.
- Benchmark startup, memory, and switching with a representative document collection. The page cache limits pixel buffers to about 128 MiB, separate from document bytes, GPU textures, and text metadata.
- Validate macOS and Linux, package third-party notices, and review isolation before public distribution.
