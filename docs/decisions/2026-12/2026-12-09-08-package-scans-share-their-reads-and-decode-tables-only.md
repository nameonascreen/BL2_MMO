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

- The global fallback (`PackageStore::find_global`) reads a candidate file's export hashes from its tables alone,
  memoized per process; the whole package is loaded only for a file that may hold the path, and its `find_export`
  decides, as before. The global-fallback load counts (tests) are unchanged.
- `class_index` (the install's class index) is memoized per process for the same file list and stamps.
- `DefStore::exports_of_class_in(root, class)`: exports of a class under one outermost object, read from the files
  the global index lists for that root. The menu figure's default head uses it instead of the whole-install index.
  It gives the same "menu scene" lines in a Menumap start.

- `Package::find_export` (sensitive crate) builds a per-package index of export paths once, on its first call
  (`PathIndex`). The index gives the old linear walk's answer: the first match, or the error of the first export
  whose path does not build when it comes before any match. Material reading spent most of its time in that walk,
  through import resolution. `PathIndex` takes no part in `Package` equality.
- The global index build's table read also files the global fallback's per-file export hashes, and the census
  listing's read also files the holder index, so each file's tables are read once.
- The world build prints its step end times (`world <map> phases`), for diagnosing loads on the maintainer's machine.

- A level load starts the world build on its thread first (`WorldLink::start`, then `PendingWorld::wait`) and reads
  the placed particle systems on a thread of their own, while the scene loads on the level thread. Both used to run
  one after another. The particle store and the scene store are now open at the same time; they were kept apart
  before for this machine's memory.

- `Package::load_tables` reads only the file ranges the header decode needs. These are the summary with its
  compression table, plus the chunks whose decoded bytes start before the header's end
  (`ow_container::chunks::partial_ranges`, sensitive crate). The file's other bytes are zeros at the full length,
  so the decode's own checks run unchanged. Files of 256 KiB or less, and files whose plan does not read, are read
  whole. The maintainer's Windows run spent 10.4 s on the first scans at start and 18 s in the Menumap world's set-up.
  This machine's file cache hides both, so whole-file reads are the suspected cause (UNVERIFIED). New synthetic
  test `partial_ranges_read_only_what_the_decode_needs`.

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

- A windowed Menumap start with a scripted travel to Glacial_P (xvfb, Linux, 2 cores), before → after:

  | Step | Before | After |
  |---|---|---|
  | Travel read on the level thread | 59.1 s | 23.2 s |
  | Glacial_P materials and lights | 26.5 s | about 13 s |
  | Menu head lookup | 13.6 s | 0.4 s |
  | First frame at start | 34 s (after the scan fixes) | about 29.5 s |

- After the `find_export` index: Glacial_P materials and lights 14.3 s → 4.9 s; the travel read 28.1 s → 19.7 s
  (same xvfb run, Linux, 2 cores).
- The ranged read: `load_tables` still matches `load` on all 552 `.upk` files (names, imports, exports, every
  `path_of`).
- Overlapping the world build: the travel 18.0 s → 15.7 s here (2 cores; the particle thread gives nothing more
  on 2 cores, 16.9 s, within noise; more cores are expected to gain, UNVERIFIED).
- Windows (the maintainer's run of the previous build): the travel to Glacial_P took 27.4 s, against 109.7 s before
  these changes. The Menumap world still took 19.2 s there, against 2.1 s here; the local install has no DLC folders.
- `cargo test -p ow-container -p ow-package -p ow-defs -p ow-host -p ow-world` passes.

**UNVERIFIED / not yet.**

- Windows timings are not measured; the maintainer's run will say.
- A corrupt chunk past the header now fails only when the package is fully loaded, not during a scan. The scans used
  to refuse such a file outright; now it is listed.
- Memo entries are never evicted; they hold only paths and names (no package bytes).
- The materials and lights step (30 s in the Windows travel) and the unlogged rest of a travel are not yet profiled.
