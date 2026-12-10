## 2026-12-09: Package scans share their reads and decode tables only

AI-assisted (Claude Code).

**Why.** The maintainer reported slow game starts and level loads; the real game reaches its main menu in about 28 s
from launch. A Windows log showed the travel to Glacial_P taking 110 s (scene 5.8 s, world 26.7 s, materials 30.1 s,
the rest unlogged) and the start spending 17 s on the actions alone. A stack-sampled headless start (gdb, every 1-2 s)
put most busy samples in LZO decoding under `Package::load`, and `strace` showed every one of the install's 555
packages opened 7-13 times (4134 opens in one Menumap start). Each store scanned the whole install again (global
index roots, census listings, holder indexes), decoding every package fully to read only its tables.

**What changed.**

- `ow_container::decode_package_upto` / `chunks::decode_partial_upto` (sensitive crate): a partially compressed
  package stops decompressing chunks once the decoded bytes cover a limit. Every table entry is still checked, and so
  are the trailing bytes. Undecoded chunks come back as zeros at the full decoded length, so the export table's bounds
  checks see the same length. New synthetic test `partial_package_decodes_up_to_a_limit`.
- `Package::load_tables` (sensitive crate): decodes up to the summary's total header size (the third word), which
  holds the name, import and export tables. It is used only for listings, never for an export's body, and never
  shared.
- `Package::load` hands out a package already loaded and still alive (weak references, keyed by normalised path plus
  file size and modification time). It never keeps a package alive.
- Process-wide memos, keyed the same way, for the three per-file scan results: `roots_of` (ow-package global index),
  `list_file` (ow-defs census), `FileIndex` (ow-defs holder index). Each is a pure function of the file's bytes.
  The holder-index prefetch now loads a candidate package only when it holds the path asked for.

**Verified.**

- `Package::load_tables` against `Package::load` on all 552 `.upk` files of the local install: same names, imports
  and exports, and the same `path_of` for every export, in every file (a throwaway local comparison program, not
  committed).
- A headless Menumap start (`--play-script`, Linux, 2 cores) gives the same log apart from timings. Before → after:

  | Step | Before | After |
  |---|---|---|
  | Actions | 8.9 s | 3.8 s |
  | Scene | 10.2 s | 2.9 s |
  | World | 16.1 s | 2.4 s |
  | Package opens | 4134 | 1704 |

- `cargo test -p ow-container -p ow-package -p ow-defs` passes.

**UNVERIFIED / not yet.**

- Windows timings are not measured; the maintainer's run will say.
- A corrupt chunk past the header now fails only when the package is fully loaded, not during a scan. The scans used
  to refuse such a file outright; now it is listed.
- Memo entries are never evicted; they hold only paths and names (no package bytes).
- The materials and lights step (30 s in the Windows travel) and the unlogged rest of a travel are not yet profiled.
