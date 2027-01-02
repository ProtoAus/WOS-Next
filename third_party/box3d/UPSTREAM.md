# Box3D

- Upstream: https://github.com/erincatto/box3d
- Revision: `29bf523ce7bc4590aba9f17c9db791cdc5c4397e` (Fixes 02, 2026-07-02)
- License: MIT. Include `LICENSE` with distributions that include Box3D.

`include/`, `src/` and `LICENSE` were copied from the upstream subset in
`ftequakers/engine/thirdparty/box3d` at `0bde7fe19b6ef8c950132db938526e199bdf1288`.
The optional desktop `box3d` feature compiles the C sources directly in single
precision. No upstream CMake, downloads, samples or engine wrapper are needed.

Portability: `src/timer.c` includes `windows.h` in lowercase for cross-builds.

Local change: `src/block_allocator.c` copies free-list pointers with `memcpy`.
Contact elements can have a stride that is not a multiple of pointer alignment;
UBSan reported a misaligned `void *` store while freeing such an element.
