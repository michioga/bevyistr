# bevyistr 0.7.0

## FrontISTR solver settings

- Choose GPBiCG, CR, PipeCG, GroppCG, or DIRECTmf in **Solve → Solver Settings**.
- Configure ML AMG, SA-AMG, and Block ILU preconditioners. The editor preserves blank values and explicit zeros in the position of each field when reading and writing the CNT option rows.
- Set the diagnostic log level, condition estimate period, residual recomputation period, fallback solver, and contact degree-of-freedom elimination. [Solve manual](https://michioga.github.io/bevyistr/solve/index.html)

## Meshes and results

- Display and select shell faces at solid interfaces, pick rendered beam elements, and inspect beam section axes.
- View sections through mixed meshes and open uncompressed raw appended VTK results, including FrontISTR `BIN_VTK` output.
- Model, Solve, Results, and shared controls now use more of Bevy's scene-based UI. [Japanese manual](https://michioga.github.io/bevyistr/)

## Windows x86_64

Verify the MSI against `SHA256SUMS.txt` before installing. The installer adds shortcuts for the current user. FrontISTR and its optional MPI runtime are separate installations. Gmsh is needed for STEP meshing. [Installation and migration](https://michioga.github.io/bevyistr/getting-started.html)
