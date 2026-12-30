# bevyistr

<img src="assets/bevyistr.png" alt="bevyistr — rainbow finite-element mesh duck" width="160" height="160">

A viewport-first pre/post processor for [FrontISTR](https://gitlab.com/FrontISTR-Commons/FrontISTR), built with Rust, Bevy 0.20, and `bevy_ui`.

`bevyistr` is read **Bevy Aistar** (ベビーアイスター).

This source tree targets **0.9.0**. See the [release notes](docs/src/release-notes.md),
[crates.io packages](https://crates.io/crates/bevyistr), and
[manual](https://michioga.github.io/bevyistr/).
See the [verification results](docs/verification.md) and [maintainer procedures](docs/releasing.md).

The project combines direct 3-D interaction with the numerical precision required by finite-element analysis:

> **Operate intuitively in the viewport; confirm engineering data exactly.**

bevyistr is under active development. It can currently assemble meshes, author and review a useful subset of FrontISTR input, export a complete FrontISTR project, launch FrontISTR directly or through MPI, and inspect common result formats. It does **not** yet expose every FrontISTR keyword.

## Install from crates.io

```sh
cargo install bevyistr --version 0.9.0 --locked
bevyistr
```

Cargo builds the application from source. A Rust toolchain, native build tools,
and a Bevy-compatible graphics environment are required; see [Build & run](#build--run).
FrontISTR, MPI, and Gmsh are separate installations for the features that use them.
Existing result files can be viewed without installing the solver. The application
icon and default material library are embedded.

On Windows x86_64, you can also install the release MSI from [GitHub Releases](https://github.com/michioga/bevyistr/releases). The installer creates desktop and Start menu shortcuts. [Installation and ZIP migration (日本語)](docs/src/getting-started.md#windowsでmsiを使う)

## Manual (日本語)

The [Japanese user manual](docs/src/introduction.md) is organized as an mdBook; see its [table of contents](docs/src/SUMMARY.md). It covers viewport operation, setup, execution, and result viewing, with current limitations kept explicit.

Read the manual for the published version on GitHub Pages. Build the manual for this source tree with `mdbook build docs`, or preview with `mdbook serve docs --open` (mdBook 0.5.4). [Published manual](https://michioga.github.io/bevyistr/) · [Authoring instructions](docs/README.md) · [Media requests](docs/media-requests.md)

## Current capabilities

**0.9.0** adds cancellable project loading, resizable panes, and a prompt before replacing unsaved work. It expands support for thermal, dynamic, frequency response and restart analyses.

Use **Model → Setup → Solve → Results** on the left, select geometry in the center, and review targets and settings on the right. Open **Quick Guide** for a worked example.

- Select faces to set fixed constraints, pressure, or contact, assign material to the owning part, or save named surface groups. Check the part name and face IDs before applying changes.
- Use the pre-analysis checklist to review material coverage, constraints, loads, and contacts. Follow validation messages to the relevant editor when Export or Run is blocked.
- Preview one frame or load a full result series. Track progress, cancel a load, and check the active result and mesh filenames while stepping with the left and right arrow keys.

[Release notes](docs/src/release-notes.md)

STEP-to-FrontISTR meshing uses Gmsh and includes a preview with local refinement on selected faces. The viewport uses SolidCraft-style mouse bindings and the UI embeds Japanese fonts.

**Export pinned history CSV...** is available below the pinned probe's
history plot. It saves all loaded frames of the selected part-local node/element
and field, with separate Frame / Step / Time columns and explicit missing-value
status. Exported values are independent of deformation scale and contour colors.
Compare up to four part-local probes in one history plot with shared axes,
stable colors, and individual removal. CSV export saves the current pinned probe.
Eigenvalue results retain global `EIGENVALUE`
metadata from RES/VTU/PVTU and show Mode / Eigenvalue instead of Time; CSV keeps
mode metadata in separate columns without inventing a physical timeline or frequency.
See the [probe and CSV guide (日本語)](docs/src/results/probe.md).

### Model import and assembly

- Open a mesh as a new model or add several meshes as assembly parts.
- Open `hecmw_ctrl.dat` together with its referenced HEC-MW mesh and FrontISTR `.cnt` setup.
- Read HEC-MW `.msh`, Gmsh ASCII MSH 4.1 or newer, Gmsh `.geo`, and basic Abaqus/CalculiX `.inp` meshes.
- Preserve HEC-MW groups and Gmsh physical groups.
- Move or rotate parts with the viewport gizmo, grouped axis controls, or an exact value entered in the lower-right measurement box.
- Reset part poses and inspect clearance, touching, or interference against every other part.
- Navigate with an orbit camera and an axis-aligned view cube.

### SketchUp-inspired selection

- Select Node, Edge, Face, or Element topology directly in the viewport.
- Click or drag to replace, `Ctrl` to add, `Shift` to toggle, and `Alt` or `Ctrl+Shift` to remove.
- Double-click connected boundaries and triple-click connected components.
- Drag left-to-right for fully enclosed box selection or right-to-left for crossing/touching selection.
- Use Single, Coplanar, and Smooth growth modes where they apply.
- Follow continuous feature lines in Edge mode and preview growth results on hover.
- Save selected topology as HEC-MW node or element groups.

See the [selection controls in the user manual (日本語)](docs/src/operation.md#選択).

### Contact and MPC

- Define `NODE-SURF` and `SURF-SURF` pairs from viewport selections.
- Configure Small sliding, Finite sliding, or Tied behaviour, including exact friction and optional penalty values.
- Detect contact candidates using a model-unit gap and normal-angle tolerance.
- Review candidates with unrelated parts ghosted and an optional exploded-view separation, then accept or reject each pair.
- Create two-node MPC equations for `Ux`, `Uy`, `Uz`, or grouped `XYZ` coupling.
- Detect and review rigid-spider candidates and export accepted constraints as HEC-MW `!EQUATION` entries.
- Review defined equations in the viewport and edit constants or coefficients exactly.

### Boundary conditions and loads

- Author prescribed translations and rotations across all six structural DOFs.
- Author nodal force and moment components.
- Apply pressure to selected faces and gravity with explicit acceleration and direction.
- Interpret rotational values as direct DOFs or about a selected centre node.
- Pick principal load directions in the viewport while keeping exact numeric fields authoritative.
- Preview glyphs before committing with **Apply**.
- Undo or redo analysis-setup changes with `Ctrl+Z`, `Ctrl+Y`, or `Ctrl+Shift+Z`.

### Materials and sections

- Assign project or library materials with an explicit object → material → confirm sequence.
- Edit isotropic Young's modulus, Poisson ratio, and optional density exactly.
- Assign solid, shell, and beam sections, including thickness or area where required.
- Color the viewport by part or material; identical material names use identical colors.
- Undo an assignment, including creation of a new project material, as one operation.

### Solve setup and export

- Load a standalone FrontISTR `.cnt` file into the current mesh.
- Open **Analysis type: ...** on Solve to choose Static, Nonlinear static, Dynamic, or Eigenvalue analysis.
- Open **Linear solver: ...** to choose MUMPS, MKL (DIRECTmkl), CG, BiCGSTAB, GMRES, or Direct. MUMPS is listed first; opening the menu does not replace the current setting or change the default.
- Both popups show the selected item with `[x]` and the corresponding CNT keyword. Click an item (or navigate with arrow keys and press Enter) to apply it; Esc or focus loss closes the menu unchanged. Ctrl+Z / Ctrl+Y undo / redo a selection. Numeric settings remain unchanged when selecting an analysis type or solver. Project loads and Undo refresh the visible current values.
- Result-field, output-field, analysis-type and solver popups share keyboard controls: Up/Down moves focus, Home/End goes to the first/last available item, Enter activates, and Esc cancels. Focus is highlighted and navigation scrolls the popup to keep the focused item visible. In output-field menus, Enter on a quantity changes only the draft; Home then Enter activates **Apply output fields**, while Esc discards the draft.
- The linear solver method **Direct** is separate from the execution mode **Direct / MPI** below: choosing a method does not change the process or thread count.
- Enter substeps, maximum iterations, and convergence tolerance exactly.
- Validate references before exporting `hecmw_ctrl.dat`, `<name>.msh`, and `<name>.cnt`.
- Flatten multi-part assemblies while consistently remapping IDs, groups, setup data, contacts, and MPC equations.
- Run `fistr1` directly, or partition the mesh with `hecmw_part1` and then solve through MPI, without blocking the viewport during partitioning/solving. Inspect the stdout/stderr tail and stop local child processes from the Solve page.

**Run Original Project...** (after **Open Project**) runs a fresh copy of the original control, mesh and CNT files, even when re-export would lose unsupported settings. It ignores in-app edits, follows the original Direct/MPI configuration and leaves the regular export destination unchanged. Use trusted, self-contained, single-stage projects with relative paths. The selected solver must support the original analysis options.

**Run FrontISTR** is available without a separate Export step. On the first run for a loaded model, it asks for an output folder, validates/writes the current inputs, and starts analysis. Cancelling the folder dialog does not start a run. Existing input files require confirmation when choosing a folder. Subsequent runs of that model refresh the same target; **Export** can still select a different target without starting analysis. A previously used folder is only a dialog hint after reopening/changing a model, never an automatically restored write target.

**Output fields** in Solve provides separate RES (`!OUTPUT_RES`) and VTK (`!OUTPUT_VIS`) popup menus. Choose Default / ON / OFF for common structural quantities, then Apply; Esc or outside click cancels the draft. Default means the solver's default, not OFF. New models explicitly enable DISP and NMISES. Imported output cards retain unspecified and unknown items; advanced GROUP/ACTION syntax is read-only rather than flattened. For multi-part assemblies, export remaps unique named node groups to their merged mesh names. Missing or ambiguous group references block export. These project settings are written to CNT, independently of the result-file-driven Contour menu. Changing output fields requires a new analysis; it does not modify existing results. See the [Japanese guide](docs/results-guide.ja.md#solveで出力する物理量を選ぶ).

Choose the `fistr1` executable once in Solve: its path, Direct/MPI mode, MPI rank count, and last output folder are saved automatically to **bevyistr.toml** and restored on the next launch. Alternatively, put `fistr1` on `PATH`. Explicit paths for `hecmw_part1` and the MPI launcher can also be configured in TOML.

- **Direct** runs one `fistr1` process with `HECMW-ENTIRE` input.
- **MPI** follows FrontISTR's [partition-then-solve workflow](https://source-docs.frontistr.com/execution_guide/overview/01_flow.html). In Solve, choose **PMETIS**, **KMETIS**, or **RCB** under **Partition method**. RCB requires a power-of-two rank count and an axis for each split. A new project defaults to node-based PMETIS. bevyistr writes `hecmw_part_ctrl.dat` with the chosen method and rank count and writes `hecmw_ctrl.dat` (`part_in`: entire mesh; `part_out` and `fstrMSH`: distributed mesh), runs `hecmw_part1`, checks all N partition files, and only then runs `mpiexec -n N fistr1` (or `mpirun`). Failed or cancelled partitioning never proceeds to the solver. `hecmw_part1` is found beside the selected `fistr1`, then on the effective runtime `PATH`.

Each MPI run uses a fresh `bevyistr_part_*` mesh prefix so old partition files cannot mask missing output. These files remain in the export folder; rerunning Direct or Export restores the entire-mesh control file. **Open Project** uses the original entire mesh (`part_in`) when reopening such a parallel project. PMETIS and KMETIS require a METIS-enabled partitioner. The solver mesh advertised by `NAME=fstrMSH` selects Direct for `HECMW-ENTIRE` and MPI for `HECMW-DIST`. MPI uses the imported partition count from `DOMAIN`. You can change these settings in Solve after opening the project.

Auto looks for a launcher that matches the solver's MPI implementation (MS-MPI, Intel MPI or Open MPI). For an unrecognized build, choose a compatible launcher explicitly. A known mismatch stops the run before partitioning.

On Windows, only a detected Intel MPI build uses oneAPI `setvars.bat` when Intel MPI is not already configured. Set `FRONTISTR_RUNTIME=inherit` to keep an environment you prepared yourself. Linux inherits the launching environment without invoking this Windows adapter. Process cancellation targets the local run's child processes, not unrelated FrontISTR jobs.

Solver stdout/stderr is displayed **inside Solve**; no external log console is launched. Use **Stop** to cancel analysis. Each run also saves a UTF-8 transcript as `bevyistr_run_<id>.log` in the output folder, with a `.log.done` completion marker. Full decoded lines are kept on disk independently of the shortened in-app tail, so a busy UI does not block output collection. Previous transcripts are not overwritten, and Solve displays the latest log's path.

A normal solve requires a zero exit code and the FrontISTR completion message. Fatal diagnostics or a reported process-count mismatch fail the run. When RES is requested, each new step must have a fresh, nonempty file for every rank. Result decoding errors are reported separately and preserve the previous display.

### Application preferences (bevyistr.toml)

- Windows: `%APPDATA%\bevyistr\bevyistr.toml`
- Linux: `$XDG_CONFIG_HOME/bevyistr/bevyistr.toml`, or `~/.config/bevyistr/bevyistr.toml`
- Optional portable/custom path: set `BEVYISTR_CONFIG` to the desired TOML path before launch.

The file is created when an execution preference or output folder changes; the exact location and any load/save error are shown in Solve. Preferences do not depend on the current working directory. See [bevyistr.example.toml](bevyistr.example.toml) for editable fields. An empty partitioner/launcher path means automatic discovery. Use absolute executable paths or program names on `PATH`, and TOML literal strings (`'C:\Tools\fistr1.exe'`) for Windows paths.

Settings are loaded at startup. To edit the file manually, close bevyistr, edit the file, then restart. Existing unrelated keys/tables are preserved on save. Invalid settings are reported and not overwritten; the app can still be used with defaults/current in-memory values. Saving uses a same-directory temporary file and replacement to avoid truncating the existing file on a failed write. Environment overrides take precedence over TOML at startup; when preferences are changed in the UI, the current effective values are saved. Runtime environment detection (`FRONTISTR_RUNTIME`) remains separate from saved execution preferences.

### Results

- After a successful Solve run, the app automatically loads the complete result
  series in the background and switches to Results when it is ready. No file
  dialog or extra click is needed. It opens the last output step, with
  displacement magnitude and deformation scale 1 when displacement is present.
  Use First/Play to inspect earlier steps, including time zero when written.
  **Open analysis results again** remains available on Solve when a manual
  reload is useful.
- This handoff reads native HEC-MW ASCII result versions 1/2.0, using explicit
  component labels, widths, and global node IDs. It joins all MPI ranks using
  **that run's distributed mesh node ownership**, not averages of ghost copies,
  and maps exported assembly IDs back to each part. Contours share one range
  across parts; a stopped timeline does not rebuild their surfaces every frame.
- Only files created or changed since that run started enter its timeline.
  Old files remain on disk. Missing ranks/nodes, truncated files, and read errors
  leave the existing display intact and show a message in Solve. Reopening
  replaces results instead of appending duplicate steps. Changing the model or
  starting another run invalidates a pending handoff. Failed/stopped runs cannot
  use this button.
- For the current opening workflow and limitations, see the [Results manual (日本語)](docs/src/results/index.md). The [manual verification checklist](docs/verification.md) is maintained separately.
- Open FrontISTR ASCII `.res.0.N` series, CalculiX ASCII `.frd`, and inline ASCII VTK XML `.vtu`/`.pvtu` results.
- Inline ASCII VTU opens its own coordinates/connectivity and nodal/cell scalar components, including stress and custom arrays, without a preloaded MSH. Single- and multi-piece PVTU are supported with fixed geometry/topology across sequences. Multi-piece results keep local IDs and values separate, with a common contour range per frame; coincident points are not welded or averaged. Explicit duplicate/hidden ghost cells are excluded, but unmarked overlaps and internal partition boundaries remain. Missing pieces or inconsistent fields reject the entire load without replacing the previous display. Missing unused nodes in native RES have no result (not zero) and do not affect contour ranges.
- **Open Results...** detects numbered `.pvtu`/`.vtu` and `.res.<rank>.<step>` sequences, including native files under sibling `STEP<number>` folders. FrontISTR piece VTUs resolve through their referencing PVTU; rank numbers are not animation frames. The requested step opens first, with frame count, output step and time shown in Results. Native results also tolerate omitted unused mesh nodes, while missing element-node results remain errors. Result edges follow deformation and animation; undeformed base edges/node markers are hidden until results are cleared.
- In Results, **Display field: current value** opens a popup populated from the current result frame's actual fields (Node / Element). The selected item is marked `[x]`; clicking another field immediately changes the contour and color bar while preserving deformation settings. The selector is independent of the animation sliders and disabled until fields are loaded. Result, solver and output selectors share a separate right-hand `>` / `v` indicator and hover/focus hints.
- **COLOR RANGE** selects the current frame's range (default) or a shared range over all loaded frames. All frames keeps the same color/value mapping during playback, across all parts, without changing stored values or deformation. Missing fields are skipped rather than treated as zero. The legend identifies its range mode; result statistics still describe the current frame.
- Constant scalar fields (or constant vector magnitudes) show **Constant field**. When the selected legend range is also constant, its single color matches the surface. All frames retains a gradient if other frames have different values. Missing-only or empty fields are not reported as constant zero.
- The menu follows the current step's file order, including custom fields. If the selected quantity is absent at another step, its selection is retained and marked unavailable rather than silently switching to another physical quantity.
- Display native FrontISTR element scalars on their boundary faces without nodal averaging, including MPI owner-based assembly mapping.
- Toggle **Deformation: ON/OFF** independently of the contour field; the displacement scale is preserved when switching fields or disabling deformation.
- Move through result steps manually or animate them with playback and speed controls.
- Pause playback and hover a result surface to inspect the selected contour field, part/element IDs and step/time. Nodal fields report the nearest vertex of the hit display triangle (with a node marker), not an interpolated cursor value; element fields report stored values without averaging. Probing follows displayed deformation without scaling result values. Missing values are unavailable, and units remain those of the result/model. Hover probes are hidden during playback, dragging and UI interaction; line-only elements are not supported.
- Click a result surface while paused to pin that part-local node or element in the Results panel. The pinned value follows frame/field changes and remains visible during playback. Nodal and element associations are never converted implicitly; incompatible or missing fields show unavailable. Click another surface point to replace the target, or use **Clear pinned probe**. Loading another model/result or leaving Results clears the pin. This is read-only inspection, not a change to pre-processing selection or analysis data.

This post-processing UI focuses on convenient inspection. ParaView remains the recommended tool for detailed result analysis.

The Solve handoff displays native ASCII nodal and element fields. Binary `.res`,
adaptive/refined distributed result mapping, and automatic VTK output discovery
are not supported by this handoff. After restarting the app, use **Open Results**
for existing files. For MPI RES, keep the control file, partitioned meshes,
and results from all ranks together. The Solve handoff initially selects the first
field (typically displacement magnitude). Manual opening prefers `NodalMISES`
when present in the requested step;
surface values can be inspected with the hover probe. Component indices retain file ordering.

MPI execution uses `hecmw_part1` and then `mpiexec -n N fistr1 -t T`. The MPI
process count `N` follows the partition control, while the OpenMP thread count
`T` is independently adjustable in Solve and is stored as
`frontistr.openmp_threads` in the user settings TOML (or can be overridden by
`FRONTISTR_OPENMP_THREADS`).

## Materials workflow

Viewport operations use lightweight previews and explicit commit/cancel behaviour. Exact values remain visible and numerically editable.

On **Materials**, follow **1 Select object → 2 Select material → 3 Confirm**:

1. Click an object in the viewport, or choose a part / named element group in
   the first panel. A cyan bounding outline identifies the target without
   hiding its material color. Hover uses a yellow outline. Ordinary
   Node/Edge/Face/Element growth controls are not shown in this workflow.
2. Choose a material already in the model, or one from the external TOML
   library. For a library entry, explicitly choose **m / kg / N / s**
   (Pa, kg/m³) or **mm / t / N / s** (MPa, t/mm³).
3. **Confirm** adds/reuses the material and assigns it in one undoable operation.
   Choosing a library entry alone changes nothing in the analysis setup.
   Changing the target or pressing **Esc** cancels the pending choice.

Whole-part assignment preserves existing section thickness/area and adds a
fallback section when needed. Named groups can override the fallback. New
section options appear only when necessary; thickness/area is hidden for
solids. **Ctrl+Z / Ctrl+Y** undo/redo the complete assignment, including a new
library material. If a different project material already has the same name,
the new entry receives a unique suffix shown on the confirmation button.

After selecting a project material, its isotropic Young's modulus, Poisson
ratio, and density can be edited directly. **Enter** commits the focused
property; **Esc** or changing material/page discards uncommitted text. An empty
density means unspecified. Property edits affect every section using that
project material, independently of assignment confirmation.

### Standard material library

The app looks for **materials.toml** in a separate working directory first,
then in the user configuration directory, then next to the executable.
On Windows, copy the installed catalogue to `%APPDATA%\bevyistr\materials.toml`
before customizing it. On Linux, use `$XDG_CONFIG_HOME/bevyistr/materials.toml`
or `~/.config/bevyistr/materials.toml`. For Cargo runs from the repository root,
edit [materials.toml](materials.toml). Materials shows the active path.
The standard file is loaded automatically at startup. Edit the displayed file,
then press **Reload materials.toml** to apply library changes without recompiling
or restarting; reload runs off the UI thread. If no external file exists,
the app uses embedded standard records and displays **Bundled defaults** with
the external override path. No file is created or overwritten automatically.
Invalid values, duplicate names, unreadable files, and TOML syntax errors in an
existing external file are reported rather than silently using the fallback.
Reload also detects a newly created override file. Re-select a library
material after reloading; stale drafts cannot be confirmed.

Files are UTF-8 (a BOM is accepted), up to 1 MiB. Add entries as follows:

```toml
schema_version = 1

[[materials]]
name = "MY_STEEL"
label = "My steel"
young_pa = 210e9
poisson = 0.3
density_kg_m3 = 7850
source = "Replace with your verified source"
note = "Specify the applicable grade, temperature and conditions"
```

Names are unique HECMW identifiers (letters, digits, underscores).
The storage units are always **Pa** and **kg/m³**, regardless of display/model
units. Density may be omitted; label, source, source_url, and note are optional.
Only the copied library values are converted. Geometry, loads, and imported
materials are never rescaled, and project edits never rewrite the TOML file.

The supplied file starts with generic steel, aluminum 6082, stainless 301L,
and Ti-6Al-4V, with source URLs and applicability notes. These are basic
isotropic elastic reference constants, not certified design allowables or
complete plastic/thermal models. The titanium modulus is explicitly the
midpoint of the source range. Verify constants and unit consistency for the
actual analysis.

The shared **VIEW** toolbar switches between **Color: Part** and
**Color: Material** (default). The same material name always uses the same
base color across parts; swatches appear in the material selector. Unassigned
elements are gray; missing/ambiguous material references or competing group
materials are pink. Names remain the authoritative identity, since colors can
be similar. Selection/hover highlights and active result contours take visual
priority; clearing a contour restores the current material colors.

## Supported file formats

| Direction | Format | Current behaviour |
|---|---|---|
| Input | HEC-MW `.msh` | Reads mesh topology, groups, materials, sections, contact pairs, and `!EQUATION` data represented by the current model. |
| Input | `hecmw_ctrl.dat` | Resolves and loads the referenced `.msh` and `.cnt` files together. |
| Input | FrontISTR `.cnt` | Reads the setup subset represented by the current UI, including solver settings, BCs, loads, materials, sections, and contact behaviour. |
| Input | Gmsh `.msh` | ASCII MSH 4.x revision 4.1 or newer; physical groups are preserved. Binary MSH is rejected. |
| Input | Gmsh `.geo` | Runs the external `gmsh` command with `-3 -format msh41`, then loads the generated mesh. |
| Input | STEP `.step` / `.stp` | Uses Gmsh to generate a first-order tetrahedral mesh from one solid. Preview and refine the mesh before using it or exporting a FrontISTR project. |
| Input | Abaqus/CalculiX `.inp` | Reads `*NODE`, `*ELEMENT`, `*NSET`, and `*ELSET`; unknown element types remain marked unsupported. |
| Result | FrontISTR `.res.<rank>.<step>` | Native ASCII v1/v2.0 nodal and element data. MPI owners can be joined using the control file, partitioned meshes, and results from all ranks. |
| Result | CalculiX `.frd` | Reads nodal scalar/vector fields and derives vector magnitude or von Mises values where applicable. |
| Result | VTK XML `.vtu` / `.pvtu` | Opens standalone geometry with inline ASCII point and cell fields; detects sequences. Single- and multi-piece PVTU keep local IDs separate without welding unmarked overlaps. Binary, base64, appended arrays, changing topology and unsupported cell types are rejected. |
| Output | FrontISTR project | Writes `hecmw_ctrl.dat`, HEC-MW `.msh`, and FrontISTR `.cnt`. |

Gmsh conversion currently covers line, triangle, quadrilateral, tetrahedron, hexahedron, and prism families, including the supported quadratic variants. A `.geo` import requires the Gmsh executable to be available on `PATH`.

## HEC-MW element coverage

The following element codes are currently recognized, visualized, and written back to HEC-MW mesh files:

| Family | HEC-MW codes |
|---|---|
| Rod / truss | `111`, `112`, `301` |
| Plane triangle / quadrilateral | `231`, `232`, `241`, `242` |
| Tetrahedron | `341`, `342` |
| Prism | `351`, `352` |
| Hexahedron | `361`, `362` |
| Connector / interface | `511`, `541`, `542` |
| Beam | `611`, `641` |
| Shell | `731`, `732`, `741`, `743`, `761`, `781` |

Unknown HEC-MW element codes are retained as unsupported elements but do not have generated topology for normal visualization or export.

## Typical workflow

1. On Model, use **Open Model** for a STEP or mesh file, **Add Part** to add to the current assembly, or **Open Project** for `hecmw_ctrl.dat`.
2. Position assembly parts and check clearance where necessary.
3. Create or review groups with the viewport selection tools.
4. Define contacts and MPC equations.
5. Apply BCs, loads, materials, and sections.
6. Configure the analysis and solver on Solve.
7. Export the project, then run FrontISTR directly or through MPI from the Solve page (or run it externally).
8. Open the generated result on Results for contour, deformation, and animation inspection.

## Viewport controls

| Input | Action |
|---|---|
| Right drag | Orbit |
| Middle drag | Pan |
| `Shift` + right or middle drag | Orbit and snap to standard views |
| Mouse wheel | Zoom at the cursor in the viewport or scroll the sidebar |
| `F` | Focus the current selection |
| View cube | Snap to axis-aligned or corner views |
| `Enter` | Apply the focused exact numeric value |
| `Esc` | Cancel/restore the focused draft; otherwise clear selection |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo analysis-setup changes |

Tool-specific hints are shown beside the relevant controls. Assembly, contact, BC/load, MPC, and material operations use explicit preview/draft states so an accidental click does not silently become solver input.

## Workspace layout

| Crate | Responsibility |
|---|---|
| `app` | Application entry point and Bevy composition |
| `fem_core` | Mesh, topology, setup, result, contact, and MPC data models |
| `hecmw` | HEC-MW/FrontISTR mesh, control, setup, result, validation, and export I/O |
| `gmsh` | Gmsh CLI bridge and ASCII MSH 4.1+ conversion |
| `interaction`, `picking`, `selection`, `box_select` | Viewport interaction and topology selection |
| `camera` | Orbit/focus camera and navigation cube |
| `visualization` | FEM geometry, highlights, glyphs, material colors, contours, and color bar |
| `ui` | Page workflows and exact numeric editors implemented with `bevy_ui` |

## Current limitations and direction

- Cluster schedulers, remote-job cancellation, structured iteration progress, and solver-error localization in the viewport are not integrated yet. The current runner targets local workstation MPI (`mpiexec` / `mpirun`) and shows text output; exit code 0 alone is not a convergence or model-validity check.
- The UI does not yet expose all FrontISTR analysis types and keywords. Unsupported data may not round-trip through the editable setup model.
- STEP meshing requires Gmsh on `PATH` and supports one solid per file with first-order tetrahedra. Import multiple solids as separate parts.
- Open Results runs file parsing in the background. VTU/PVTU supplies its own geometry; RES suggests a nearby MSH/project and asks for confirmation, or lets you choose a matching MSH. Manually opened results have independent read-only geometry: switching to Model returns to the unchanged editable model.
- Manual RES opening targets a single mesh or flattened assembly. Complete native MPI results are supported through the Solve handoff, not by opening one rank file. Multi-piece PVTU loading does not reconstruct global ownership or remove unmarked partition overlaps. Probe IDs must be interpreted together with the piece/part number.
- VTK XML support is limited to inline ASCII point/cell data and supported cell types, with fixed piece order/count and geometry across a sequence. Ghost support is limited to duplicate/hidden flags; other flags are rejected. Binary/appended VTK and global-ID-based partition welding remain unsupported.
- Probe histories use recorded time/load-factor spacing when finite and strictly increasing, and frame order otherwise. Missing values break the line. Up to four probes can share a comparison plot, and CSV export saves the pinned probe. Interactive clipping remains planned.

The long-term goal is to make the full FrontISTR workflow accessible without returning to a dialog-heavy pre/post interface, while preserving explicit numeric confirmation and valid solver input.

## Build & run

Prerequisites:

- A Rust toolchain supporting edition 2024
- Native build tools: Windows MSVC requires the C++ build tools and Windows SDK
  (including `rc.exe` for the embedded icon); Linux requires Bevy's native development libraries
- A graphics adapter/backend supported by Bevy/wgpu
- Optional: `gmsh` on `PATH` for `.geo` meshing
- FrontISTR installed separately to solve exported projects (`fistr1` on `PATH`, selected in Solve, or named by `FRONTISTR_EXECUTABLE`)
- Parallel execution requires `hecmw_part1` and an MPI launcher compatible with the installed FrontISTR. PMETIS and KMETIS require METIS support.

The Ubuntu 24.04 CI installs these build dependencies:

```sh
sudo apt-get update
sudo apt-get install -y g++ pkg-config libx11-dev libasound2-dev libudev-dev libxkbcommon-x11-0 libwayland-dev libxkbcommon-dev
```

Windows and Ubuntu package builds/tests pass in CI. Installation, startup, version
display, and the icon have also been checked on Windows; Linux GUI operation has
not yet been verified on a desktop.

Development run:

```text
cargo run --package bevyistr
```

Optional execution overrides are `FRONTISTR_LAUNCH_MODE=mpi`,
`FRONTISTR_MPI_RANKS=<N>` (1–4096), `FRONTISTR_MPI_LAUNCHER=<path-or-name>`,
`FRONTISTR_PARTITIONER=<path-or-name>`, and `FRONTISTR_RUNTIME=inherit`.
They are platform-neutral; normal use can select Direct/MPI and the rank count
from the Solve page instead.
Solver output stays inside Solve; a separate terminal is not required.

Open an HEC-MW/Gmsh mesh or FrontISTR project directly at startup:

```text
cargo run --package bevyistr -- path/to/model.msh
cargo run --package bevyistr -- path/to/hecmw_ctrl.dat
```

Passing `hecmw_ctrl.dat` at startup loads its mesh together with the BCs,
loads, materials, sections, and solver settings represented by the current
command-line readers. Passing a mesh loads it without a separate `.cnt`, as
with **Open Model**. The GUI's **Open Project** path additionally restores the
contact and MPC data represented by the current HEC-MW reader.

Build a release executable:

```text
cargo build --release --package bevyistr
```

Run the workspace checks:

```text
cargo check --workspace
cargo test --workspace
```

## References

- [FrontISTR source documentation](https://source-docs.frontistr.com/)
- [FrontISTR source repository](https://gitlab.com/FrontISTR-Commons/FrontISTR)
- [FrontISTR tutorials](https://gitlab.com/FrontISTR-Commons/FrontISTR/-/tree/master/tutorial?ref_type=heads)
- [Gmsh](https://gmsh.info/)

## License

Copyright (c) 2026 Michio Ogawa (michioga).

Licensed under the [MIT License](LICENSE).
