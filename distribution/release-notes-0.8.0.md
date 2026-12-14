# bevyistr 0.8.0

## Set up a model from the viewport

- Choose **Model**, **Setup**, **Solve**, or **Results** on the left. Select geometry in the center and review the target and values on the right. **Quick Guide** walks through a first fixed constraint.
- Check the part name and face IDs before setting a fixed constraint, pressure, or contact, assigning material, or saving a named surface group. The initial material target is the whole part containing the selected faces. [Selection guide](https://michioga.github.io/bevyistr/operation.html)
- Review material coverage, constraints, loads, and contact pairs in the pre-analysis checklist. Follow input validation errors in **Solve** to the relevant settings.
- Export multi-part assemblies with named output groups. Missing or ambiguous node group references stop the export.

## Inspect a result series

- Preview one frame or load the full series. Choose a matching mesh for RES, follow progress, and cancel a load while keeping the previous display.
- Read RES and VTK series faster, check the current result and mesh names and MPI rank count, and use the left and right arrow keys to pause and step through frames. [Results guide](https://michioga.github.io/bevyistr/results/opening.html)

## Installation

On Windows x86_64, verify the MSI against `SHA256SUMS.txt` before installing. To build from crates.io, run `cargo install bevyistr --version 0.8.0 --locked`. FrontISTR, MPI, and Gmsh are separate installations. Existing results can be viewed without a solver. [Japanese manual](https://michioga.github.io/bevyistr/) · [Limitations](https://michioga.github.io/bevyistr/limitations.html)
