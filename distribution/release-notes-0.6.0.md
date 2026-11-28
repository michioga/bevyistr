# bevyistr 0.6.0

## Flow and result sections

- Open one result frame or the full series using the same workflow for FrontISTR RES, VTU, and PVTU. Native MPI RES can be merged using the control file, distributed meshes, and results from all ranks.
- Inspect interpolated nodal results on a plane through a first-order tetrahedral mesh. Move or rotate the plane to inspect pressure, velocity, or other supported nodal fields inside the model.
- Read, re-export, and run the supported incompressible Newtonian setup in the FrontISTR cavity-flow example. Solve offers RCB, PMETIS, and KMETIS partitioning.

## Contact and nonlinear analysis

- Select node and surface groups by part in **Contact**, including locally refined groups generated from STEP. Choose augmented Lagrange or Lagrange multipliers for nonlinear static contact.
- Re-export multiple fixed-increment nonlinear static steps with their boundary, load, and contact group references. Inspect the sequence in **Solve**.
- Edit temperature-independent von Mises bilinear and multilinear hardening in **Materials**. Paste a two-column yield stress and plastic strain table for multilinear hardening.

## Windows x86_64

The MSI installs for the current user and creates desktop and Start menu shortcuts. Its Japanese wizard displays the MIT license. Verify the unsigned MSI against `SHA256SUMS.txt`. If moving from the 0.5.0 ZIP, copy your edited `materials.toml` to `%APPDATA%\bevyistr\` before installing. [Installation and migration (日本語)](https://michioga.github.io/bevyistr/getting-started.html#windowsでmsiを使う)

Install FrontISTR and optional MPI separately to solve a model. STEP meshing requires Gmsh on PATH. Existing results can be viewed without those tools. [Japanese manual](https://michioga.github.io/bevyistr/)
