# Sidebar PDF

**Product and engineering proposal · 13 December 2026 · Windows first, then macOS and Linux**

## Decision

**Use GPUI for the desktop interface. Keep the workspace, reading positions, and annotation logic in ordinary Rust.** Start with PDFium behind a small Rust adapter and give PDF Oxide, a pure-Rust alternative, the same tests before committing to a PDF engine. Prefer the pure-Rust engine if it meets the same requirements for document fidelity, safe saves, responsiveness, and memory use.

The product is a local PDF reader for someone who regularly keeps about 20 documents open. The most important moment is reopening the app. The entire organized sidebar should be usable immediately, the focused document should open where you stopped reading, and you should be able to switch away without waiting for the first document to finish.

GPUI suits the custom sidebar, split panes, and live drawing overlay. The main risks are PDF rendering under load and preserving annotations across readers. Prove those two behaviors early. Rust gives us control over memory and scheduling, but the performance targets below still need measurements.

## What the first release feels like

Imagine closing the app with a paper on page 83 on the left and a reference manual on page 214 on the right. The right pane has focus. Tomorrow, all 20 tab names and their groups appear together. The manual renders first, then the paper. The other 18 PDFs stay unopened, even if some sit on a disconnected drive. Selecting a different tab immediately changes which page gets priority.

### The sidebar is the workspace

Use one desktop window. Keep a vertical tab list on the left and a compact reading toolbar above the document. Give the document outline, thumbnails, and annotation list a separate, dismissible panel so they never replace the tab list. Omit browser navigation, an address bar, and a duplicate horizontal tab strip.

| Action | Behavior |
| --- | --- |
| Organize | Create, name, recolor, collapse, expand, reorder, and ungroup one level of groups. Drag tabs within or between groups. Drag a group as a unit. |
| Pin | Keep pinned tabs in a section at the top. Remember the previous group and position for unpinning. Exclude pinned tabs from bulk close unless explicitly selected. |
| Find | Search cached titles, filenames, paths, and group names, including collapsed groups. Show the parent folder for duplicate names. Clearing a search restores the previous expansion state. |
| Manage in bulk | Shift-select a range or Ctrl-select individual tabs. Move, group, pin, or close the selection. Reopening a closed group restores its order, color, and reading positions together. |
| Make room | Resize the sidebar, collapse it to a narrow rail, or let it expand temporarily on hover or keyboard focus. Temporary expansion overlays the page so fit-width zoom stays steady. |
| Navigate | Use Ctrl+Tab and Ctrl+Shift+Tab for recently used tabs, Ctrl+Shift+A to search tabs, Ctrl+W to close, and Ctrl+Shift+T to undo the last close. Provide menu equivalents and platform-appropriate shortcuts on macOS. |

These interaction defaults follow the [Edge vertical tabs model](https://explore.microsoft.com/en-us/edge/features/vertical-tabs). Pin placement, shortcut choices, and the right-side document panel are proposed defaults.

### Read and compare

- Support continuous scrolling, page jump, zoom, fit width, fit page, and view rotation. Include selection, copy, in-document search, internal links, and external web links. Show the PDF outline, thumbnails, and a clickable list of annotations.
- Open files through the system file picker, drag-and-drop, or the operating system's **Open with** action. Route them to the current window. Opening an existing file normally focuses its tab. **Open beside** shows another tab in a resizable second pane. **Duplicate view** creates a second tab for the same file so you can compare a figure and its explanation.
- Give each view its own page, scroll position, zoom, fit mode, and rotation. Two views of one file share one annotation set, undo history, and unsaved indicator. Editing in either updates both. Closing a pane returns to single view and keeps the tabs available.
- On restart, restore the divider, focus, and both visible views. If both show the same PDF, open the file once and prioritize the focused viewport.

### Annotate and save

Support highlights and underlines snapped to selected text, sticky notes, freehand ink, rectangles, and ellipses. Use mouse or trackpad input, selectable colors and stroke widths, a whole-stroke eraser, select/delete, and undo/redo. A scanned page without a text layer still supports notes, ink, and shapes.

**Ctrl+S writes standard, editable PDF annotations into the original file.** Keep the page content intact. A recovery journal protects unsaved work locally. The app must never require that journal to display a saved mark in another reader.

On closing the last tab for a modified document, offer **Save**, **Discard**, or **Cancel**. For a group close or quit, list each modified file once. Resolve the choices before removing tabs. A failed save leaves that document open with its edits intact.

### Scope boundaries

The first release is for personal, offline use, with the option to publish later. Defer content editing, page rearrangement, OCR, printing, two-page book layout, password entry, advanced stylus input, nested groups, multiple windows, accounts, and sync. A side-by-side comparison uses two independently scrollable views.

## Technology choices

### Why GPUI

[GPUI](https://github.com/zed-industries/gpui#readme) supports Windows, macOS, and Linux. Its [lazy list](https://docs.rs/gpui/latest/gpui/fn.uniform_list.html) can draw just the visible sidebar rows. Its [window drawing APIs](https://docs.rs/gpui/latest/gpui/struct.Window.html#method.paint_image) can present rendered page images and support a separate overlay for selections and ink. A sidebar with 20 rows is inexpensive. Avoiding 20 PDF opens is the larger win.

GPUI is pre-1.0 and can introduce breaking changes. Pin a tested version, commit the lockfile, and keep framework types out of the workspace and document model. Test keyboard focus, high-DPI scaling, smooth scrolling, and image eviction on integrated graphics before building the complete interface. If GPUI exposes a reproducible platform blocker, use the same small reader prototype to evaluate [Iced](https://github.com/iced-rs/iced#readme).

### Choose the PDF engine with the same files

| Candidate | Reason to try it | What could rule it out |
| --- | --- | --- |
| **PDFium via pdfium-render** | The [Rust wrapper](https://github.com/ajrcarey/pdfium-render) supports page and region rendering. PDFium [lists every required annotation subtype](https://pdfium.googlesource.com/pdfium/+/refs/heads/main/public/fpdf_annot.h) and provides [save-to-copy](https://pdfium.googlesource.com/pdfium/+/refs/heads/main/public/fpdf_save.h). | Native binaries need packaging and updates per OS and architecture. Annotation creation is experimental. [PDFium requires serialized calls](https://pdfium.googlesource.com/pdfium/+/refs/heads/main/public/fpdfview.h), so a slow page can delay the next request. |
| **PDF Oxide** | Pure-Rust [page rendering](https://pdf.oxide.fyi/rust/docs/extraction/rendering) and [annotation editing](https://pdf.oxide.fyi/rust/docs/editing/annotations) make it worth testing against the same documents. | Its documented [region renderer](https://docs.rs/pdf_oxide/latest/pdf_oxide/rendering/fn.render_page_region.html) renders the full page before cropping. Measure peak memory at high zoom and verify every annotation type, text selection geometry, and preservation of existing marks. |

Build a small test harness for opening, rendering, text hit-testing, and saving annotations. Use the same fonts, viewport, page, and output scale. Inspect text, diagrams, transparency, and marks on cropped or rotated pages. Open the saved PDFs in Acrobat Reader and Edge, then edit and resave a supported mark in a second reader. Confirm existing notes, links, and unrelated pages survive.

Choose one engine for release. If only PDFium passes, isolate its native calls and ship a pinned matching library. If neither passes the save tests, keep the prototype read-only until the writer is reliable. Do not silently flatten marks or ship two independent PDF parsers in the reading path.

## How the app stays responsive

### Keep a tab cheaper than an open PDF

Separate four kinds of state. A **document** identifies a file and owns its edits. A **tab** records its place in the sidebar. A **view** records where the reader is looking. A **rendered page** is disposable. Evicting the last page image must never lose a tab, a position, or an unsaved mark.

1. **Restore the workspace first.** Read a small local SQLite snapshot and draw all tab labels from cached metadata. Skip file existence checks, thumbnails, parsing, and indexing for hidden tabs. Start the PDF worker independently of drawing the window.
2. **Render in focus order.** Request the focused viewport, followed by the second visible viewport, then nearby pages in the direction of scrolling. A new selection takes priority. Cancel obsolete queued work and discard late results using document revision and view request IDs.
3. **Keep the UI thread available.** Run disk operations and database writes off the UI thread. With PDFium, use a single owning worker for all engine calls. Break searches and thumbnail generation into page-sized jobs. Test [progressive rendering](https://pdfium.googlesource.com/pdfium/+/refs/heads/main/public/fpdf_progressive.h) for expensive pages so a tab switch can interrupt rendering where supported.
4. **Reuse pixels while moving.** Keep recent views in a byte-limited cache. During zoom, immediately scale the last image, then replace it with sharp pixels. At high zoom request only visible tiles when supported. Draw ink and selections over the page directly without rerendering on every pointer move.
5. **Release idle resources.** Start with a proposed 128 MiB budget for cached page pixels on an 8 GB machine. Account for CPU and GPU copies, shrink on memory pressure, and measure total process memory separately. Drop distant pages and inactive textures first, then close idle clean file handles. Retain recoverable edits independently.

For scale, a 2,000 × 3,000 pixel page at four bytes per pixel takes about 23 MiB. Keeping one such image for every tab would consume about 458 MiB before GPU copies, PDF parsing, and the interface. This is why the cache budget follows visible work, even when every tab stays in the sidebar.

### Remember the exact reading position

Use per-user SQLite storage on this device. Commit related workspace changes in [one transaction](https://sqlite.org/atomiccommit.html). Save tab and group changes promptly, debounce scrolling by about 300 ms, and flush pending positions on tab switch, close, and normal exit.

| Stored record | Restore behavior |
| --- | --- |
| Workspace and groups | Restore sidebar width and mode, group names, colors, order, collapse state, pinned tabs, active views, focus, and split ratio. |
| Tab and view | Keep stable IDs, file reference, cached label, order, and an independent reading anchor per view. Preserve a recently closed batch for undo. |
| Document history | Keep the last focused position after the final tab closes. Reopening the file starts there. Provide a command to clear local reading history. |
| Unsaved edits | Track ordered edits against the original file revision, independent of visible tabs. Clear only after a confirmed save or explicit discard. |

Store a page index plus the point on that page at the viewport center, normalized to the unrotated crop box, together with zoom or fit mode and rotation. Restore the same point after resizing or changing display scale. Recalculate fit modes for the new pane width. If a document is shorter after an external change, clamp to a valid page and flag the change.

Use a path and platform file identity where available, with a revision check when the file is actually opened. An unavailable file keeps its tab and offers **Locate**, **Retry**, and **Close**. Never attach recovered annotations to a different file just because its name matches.

### Protect the original

Keep annotation geometry in PDF page coordinates. Use the same transform for rendering, selection, hit-testing, and saving, including page rotation and crop offsets. Give each new mark a stable identifier. Store the standard PDF geometry and appearance needed by other readers, and avoid drawing a saved mark twice when refreshing the page.

1. Journal completed strokes, shapes, and text markup promptly. Checkpoint note drafts while typing. On recovery, offer to restore or discard pending edits without writing to the PDF.
2. On Save, snapshot the current edit revision. Check permissions, signatures, and external changes. Block overwriting a signed or externally changed source and offer a separate copy where appropriate.
3. Write a temporary sibling file, flush it, reopen it, and verify the page count and expected annotations. Recheck the source revision, release conflicting handles, and use the platform's safe replacement operation, such as [ReplaceFileW on Windows](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew). Keep a recoverable original until the result is confirmed.
4. Reopen the saved file, refresh both views, and acknowledge only the saved edit revision. Retain later edits. If interrupted after replacement, reconcile the saved revision and mark IDs before replaying the journal so recovery never duplicates a stroke.

## Performance and acceptance

These **proposed engineering targets** still need measurement. Start with a Windows laptop with 8 GB RAM, integrated graphics, and an SSD. Use a release build, 20 local PDFs in several groups, and a mix of searchable documents, long manuals, image-heavy scans, and complex diagrams. Test at standard and high display scaling.

| User-visible event | Initial target |
| --- | --- |
| Launch to usable sidebar with 20 tabs | Within 500 ms on repeat launch and 1 second from a cold start |
| Launch to readable focused page on an ordinary text PDF | Within 1 second on repeat launch and 2 seconds cold |
| Switch to a cached view | Correct page visible within 50 ms of input |
| Select a sleeping tab | Selected row updates within 50 ms and an ordinary local page is readable within 500 ms |
| Scroll or draw on a rendered page | Aim for 60 fps on a 60 Hz display, with ink visible by the next frame |
| Restore 20 tabs | Open one file in single view, two for different split documents, or one for two views of the same file. Zero hidden PDF opens. |

Measure input to visible result, including image upload. Report median and 95th percentile for repeated runs, separating cold starts, warm starts, and heavy documents. Compare a one-tab launch against the same focused file with 19 sleeping tabs. Record peak memory at 400% zoom and after cycling through all 20 tabs three times. Investigate persistent growth, stale pages, or UI freezes even if average timings pass.

## Delivery plan

| Milestone | Exit test |
| --- | --- |
| 1 · Prove the risky parts on Windows | Show a GPUI window with 20 restored rows and two viewports. Switch away from a slow render. Compare both engines, verify saved annotations in other readers, and record the engine decision. |
| 2 · Daily reading | Finish the sidebar, keyboard controls, reader tools, split views, and local history. Restart with a missing file and two views of one PDF. Verify exact positions and count actual file opens. |
| 3 · Reliable annotation | Finish tools, undo/redo, shared edits, Save, and recovery. Test disk-full, locked files, external edits, and forced exits before and after file replacement using disposable copies. |
| 4 · Windows release | Test the packaged app on a clean machine without developer tools. Record startup, switching, frame time, and memory results. Verify Unicode paths, keyboard access, display scaling, and system file-open behavior. |
| 5 · macOS and Linux | Run shared model tests throughout development. Validate packaging, shortcuts, fonts, gestures, display scaling, and file replacement on macOS and on Linux with Wayland and X11. Repeat the Windows acceptance suite on each. |

Before public distribution, review bundled library and font notices, establish a dependency update process, and evaluate isolating untrusted PDF processing in a restricted helper process. Keep document JavaScript and embedded program launches disabled. The first release requires no cloud service.

**Start with a small Windows reader** that opens a saved 20-tab workspace, restores two panes, and saves one of each supported annotation into a disposable PDF. Use those results to decide on GPUI and the PDF engine before investing in the full set of sidebar commands.
