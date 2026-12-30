# bevyistr 0.9.0

## Prepare and review a model

- Resize or collapse the side panes. The next session restores the layout and window size.
- Select a node, face or element to see the applicable constraint and load editors. Review missing settings, warnings and errors in the workflow.
- Cancel MSH and CNT loading without losing the current model. Undo and redo store changes. Export edits before closing or replacing a project.

## Run FrontISTR

- Configure hyperelastic, viscoelastic and creep materials, dynamic contact and frequency response.
- Define transient heat conduction, convection, radiation and heat flux. Use temperature results for thermal stress, including partitioned results.
- Resume supported thermal and nonlinear structural analyses. Check the selected Direct or MPI launch mode and review solver errors before opening results.
- Unsupported global control cards and conflicting mesh bindings block re-export to prevent silent changes. Keep the original project files.
- Toggle constraints in Results and inspect boundary conditions at the displayed deformation scale.

## Installation

On Windows x86_64, verify the MSI against `SHA256SUMS.txt` before installing. To build from crates.io, run `cargo install bevyistr --version 0.9.0 --locked`. FrontISTR, MPI, and Gmsh are separate installations. Existing results can be viewed without a solver. [Japanese manual](https://michioga.github.io/bevyistr/) · [Limitations](https://michioga.github.io/bevyistr/limitations.html)
