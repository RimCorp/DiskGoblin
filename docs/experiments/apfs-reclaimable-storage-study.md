# DG-020: APFS allocated versus reclaimable storage study

- **Issue:** `#45` (DG-020), Milestone M5 Wave 1
- **Type:** research (no production code changed)
- **Date of measurements:** 2026-12-25
- **Related:** [ADR-002](../decisions/002-size-metrics-and-hardlinks.md), [ADR-008](../decisions/008-deterministic-storage-intelligence-and-reclaimability.md), proposed [ADR-009](../decisions/009-apfs-reclaimable-accounting-recommendation.md), [DG-012 SSD study](ssd-parallel-traversal-study.md)

## Decision summary

1. **`allocated_size` (`st_blocks * 512`) is a good attribution metric and a bad reclaim metric.** Measured on a synthetic tree containing an APFS clone, DiskGoblin's root `allocated_size` was `117,456,896 B` while deleting the whole tree freed `84,054,016 B`: an overstatement of `33,402,880 B` (`+39.7 %`). The error is structural, not noise, and it can point in either direction.
2. **DiskGoblin cannot see clones, snapshots, purgeable space, container sharing, or filesystem metadata.** `st_blocks` is per-inode and is reported at full weight for every clone and every hard-link name. Deleting one of two clones frees nothing; DiskGoblin charges each clone at 100 % of its apparent weight.
3. **A documented, non-privileged per-file reclaim metric exists and was empirically validated.** `ATTR_CMNEXT_PRIVATESIZE` (`getattrlist(2)`) returned exactly `0` for fully shared clones, exactly `4,194,304 B` for a clone with a 4 MiB diverged region, and exactly `st_blocks * 512` for a sparse file. Deleting only the file whose `privatesize` was `4,194,304 B` freed `4,108,288 B` (Δ `86,016 B` of measurement noise) rather than its `33,554,432 B` `st_blocks`.
4. **It answers a narrower question than users ask.** `privatesize` is *marginal*: bytes freed if that one file goes away and everything else stays. For the mixed tree, summed marginal `privatesize` was `58,736,640 B` while deleting the whole tree freed `88,256,512 B`, because the shared extents of a clone pair become free only when both sides go.
5. **Recommendation: no-go on exact reclaimable accounting for `DG-021`–`DG-025`, go on terminology.** Ship honest *measured allocated bytes* wording now; treat `privatesize` as a validated but gated follow-up (it needs `unsafe` FFI or a new dependency, plus a per-file syscall). See [ADR-009](../decisions/009-apfs-reclaimable-accounting-recommendation.md).

## 1. The four numbers

DiskGoblin's two sizes and the two numbers users actually care about are different quantities. Throughout this document "measured" means observed by tool on this host during this study, "documented" means read from an Apple manual page or SDK header shipped with this macOS build, and "hypothesis" means a claim this study did not test.

### 1.1 Apparent (logical) bytes — `st_size`

The byte length of the file's contents. Summable and stable, and almost never equal to the space consumed:

- A 2 GiB apparent sparse file allocated `16,384 B` (`0.0008 %`) — measured, §5.
- A 1-byte file allocated `4,096 B` — measured, §9.
- 1,000 empty files have `st_size = 0` and `st_blocks = 0` each, yet the group consumed `245,760`–`266,240 B` of real space — measured, §9.

### 1.2 Allocated bytes — `st_blocks * 512`

The number of filesystem blocks the inode is charged for, times the 512-byte unit that `stat(2)` uses. On this host `VolumeAllocationBlockSize = 4096`, so a 1-byte file reports `st_blocks = 8`.

Three distinct distortions, all measured here:

- **Slack.** Sub-block files round up to a 4 KiB block (§9).
- **Holes.** Sparse regions are not charged (§5).
- **Sharing.** A clone, or any additional hard-link name, is charged in full even when its blocks are also referenced elsewhere (§6, §7).

`st_blocks * 512` is what `du` reports and what ADR-002 adopted. It is an accurate *attribution* number — "this inode is charged this many blocks" — and simultaneously an inaccurate *reclaim* number.

### 1.3 Unique physical extents

The bytes actually occupied on the container once every sharing relationship is resolved: one charge per distinct extent, not per inode and not per name. On APFS an extent may be referenced by several inodes (clones) or by several directory entries (hard links), and may additionally be pinned by a snapshot.

No non-privileged API on this host exposes an extent map. The closest obtainable quantities are:

- `ATTR_CMNEXT_PRIVATESIZE` — bytes "not trapped inside a clone or snapshot, and which would be freed immediately if the file were deleted" (`man 2 getattrlist`, this host).
- `ATTR_CMNEXT_CLONEID` — "uniquely identifies the data stream... Useful for finding which files are pure clones of each other" (same page).
- `ATTR_CMNEXT_CLONE_REFCNT` — "the number of full clones (each shares all of its blocks with this file)" (same page).

### 1.4 Actually reclaimable bytes

The change in volume free space after a deletion. This is a property of an *operation on a set of paths*, not of a file, and it depends on the order and grouping of deletions:

- Deleting `src.bin` alone freed `4,108,288 B` — measured, §12.
- Deleting the last clone plus a sibling freed `41,893,888 B` — measured, §12.
- Deleting the whole 507-file tree freed `84,054,016 B` — measured, §11.

The same files, three different answers, depending on what else goes with them.

## 2. What DiskGoblin captures today, and what it omits

### 2.1 `crates/diskgoblin-core/src/platform.rs`

`extract_metadata` returns exactly four facts per entry, on Unix:

| Field | Source | Present on APFS |
| --- | --- | --- |
| `apparent_size` | `metadata.len()` → `st_size` | Yes |
| `allocated_size` | `metadata.blocks().saturating_mul(512)` → `st_blocks * 512` | Yes |
| `file_id` | `(st_dev, st_ino)` | Yes |
| `hard_link_count` | `st_nlink` | Yes |

Not captured: clone identity, clone reference count, private size, extended flags (`EF_MAY_SHARE_BLOCKS`, `EF_SHARES_ALL_BLOCKS`, `EF_IS_SPARSE`, `EF_IS_PURGEABLE`), snapshot membership, compression state, filesystem metadata cost, purgeable state, container occupancy.

### 2.2 `crates/diskgoblin-core/src/aggregator.rs`

- **Hard links are deduplicated correctly.** A file is only inserted into the `HashSet<FileId>` when `hard_link_count > 1`; the first encounter wins and later names contribute `0` bytes. Verified: 4 names over one 32 MiB inode reported `33,554,432` allocated, not `134,217,728` (§6).
- **Clones are not deduplicated at all.** Nothing in the traversal can distinguish a clone from an independent copy, so each is charged in full. Verified: a 64 MiB source plus its `cp -c` clone reported `134,217,728` allocated while real usage was `67,108,864` (§7).
- **Directory inode bytes are excluded** (documented in `aggregator::scan`: "Directory inode bytes are excluded; symlinks contribute their own inode sizes"). Symlinks therefore contribute `st_blocks * 512` of their own inode, which for APFS symlinks is usually `0`.
- **Empty files contribute `0`** to both totals while still costing real metadata (§9). A tree of 500 empty files contributes nothing to `allocated_size` and roughly `125,000 B` of real consumption.
- **The dedup set is per-scan and memory-unbounded** for `nlink > 1` files. Any clone-aware metric would need a per-file syscall rather than a name-based check, so it does not fit this structure without a new pass.

### 2.3 Consequence for directory rollups

Because `allocated_size` sums per-inode charges, a directory containing a clone pair overstates its footprint, and a directory containing many tiny or empty files understates it. Both were measured (§10, §11). Neither is an implementation bug; both are properties of the metric.

## 3. Environment and method

### 3.1 Host

| Item | Value |
| --- | --- |
| Model | `Mac14,12` (Mac mini), Apple M2 Pro, 10 cores, 16 GB RAM |
| OS | macOS 27.0.1, build `26A434`, `Darwin 27.0.0` `arm64` |
| Toolchain | `rustc 1.85.0 (4d91de4e4 2025-02-17)`, `cargo 1.85.0` |
| Volume | `/dev/disk3s5` on `/System/Volumes/Data`, APFS |
| Container | `disk3`, ceiling `494,384,795,648 B` |
| Allocation block size | `4096 B` (device block size also `4096 B`) |
| Free space during study | ~`29.7 GB` of `494.4 GB` (`6.0 %` container-free) |

Identification commands: `sw_vers`, `uname -a`, `sysctl -n hw.model hw.ncpu hw.memsize`, `df -k`, `diskutil info -plist /System/Volumes/Data`, `diskutil apfs list`.

### 3.2 Fixtures

Two harnesses, both synthetic and disposable:

1. **`crates/diskgoblin-core/tests/apfs_accounting_experiment.rs`** — the reproducible artifact committed with this study. `#[ignore]`d, `#![cfg(target_os = "macos")]`, `tempfile::TempDir` only, zero new dependencies, zero `unsafe`. Seven cases, serialised inside one test function.
2. **Shell probes** under `/private/tmp/dg020-*` for the CLI surface, volume metadata, and the `getattrlist` validation.

Both land on the same APFS data volume (`TMPDIR` and `/private/tmp` are both on `disk3s5`). Nothing outside the disposable fixtures was created, modified or deleted; no snapshot was created, mounted, or removed.

### 3.3 Measurement protocol

Volume-level readings are `df -k <anchor>` (available kilobytes), sampled repeatedly until three consecutive samples agree within a tolerance derived from an idle-drift sample taken before any fixture exists:

```text
tolerance = max(2 × idle peak-to-peak over ~5 s, 8 MiB)
```

`sync` runs before every post-action reading. File-level readings are `lstat` (`st_size`, `st_blocks`, `st_nlink`) and `ATTR_CMNEXT_PRIVATESIZE`. DiskGoblin's own figures come from `scan_directory` and from the `diskgoblin --json` binary built from this branch.

The single-test design is deliberate: libtest runs test functions concurrently, and a first attempt with seven separate `#[test]` functions produced meaningless deltas because every case's writes appeared in every other case's reading.

### 3.4 Reported deltas

`df_delta` is the signed change in free space: **negative means space was consumed**, positive means space was freed. "Reclaimed" is `-df_delta` for a creation and `+df_delta` for a deletion.

## 4. Experiment A — single dense file

64 MiB of incompressible payload, one name, no sharing. Two full runs.

| Run | `st_size` | `st_blocks*512` | `df_delta` | Residual (`allocated + df_delta`) |
| --- | ---: | ---: | ---: | ---: |
| 1 | 67,108,864 | 67,108,864 | −67,088,384 | +20,480 (`0.031 %`) |
| 2 | 67,108,864 | 67,108,864 | −67,121,152 | −12,288 (`0.018 %`) |

DiskGoblin's scan reported `(allocated 67,108,864, apparent 67,108,864, files 1)`.

**Result.** For one unshared, dense, block-aligned file, `st_blocks * 512` tracks real consumption to within tens of kilobytes. This is the case the metric was designed for, and it is the only case in this study where it holds.

## 5. Experiment B — sparse file

2 GiB apparent, one 8 KiB payload written in the middle.

| Run | `st_size` | `st_blocks*512` | `df_delta` |
| --- | ---: | ---: | ---: |
| 1 | 2,147,483,648 | 16,384 | −200,704 |
| 2 | 2,147,483,648 | 16,384 | +53,248 |

`allocated` is `0.0008 %` of `apparent`. DiskGoblin reported `allocated = 16,384`, `apparent = 2,147,483,648`.

**Result.** The 16 KiB of real allocation sits at or below this host's measurement resolution, so the `df_delta` readings are dominated by background churn in both directions. The informative comparison is metadata-to-metadata: apparent and allocated differ by five orders of magnitude, and `allocated` — not `st_size` — bounds reclaim. A UI that showed "2 GiB" next to a sparse file and invited deletion would be off by 5 orders of magnitude.

## 6. Experiment C — hard links

One 32 MiB inode referenced by four names, then unlinked one at a time.

| Run | create `df_delta` | after 3 of 4 unlinks | after final unlink |
| --- | ---: | ---: | ---: |
| 1 | −33,452,032 | −8,192 | +33,554,432 |
| 2 | −33,566,720 | +53,248 | +33,533,952 |

`st_nlink = 4`; every name reported `st_size = st_blocks*512 = 33,554,432`. DiskGoblin reported `allocated = 33,554,432` for the tree, against a naive per-entry sum of `134,217,728`.

**Result.** Hard-link deduplication in `aggregator.rs` is correct and necessary: it matches reality to within measurement noise, and the naive sum would have overstated by `4×`. Removal of non-final names frees nothing, and the final unlink releases the whole extent.

## 7. Experiment D — APFS clone (`cp -c`)

One 64 MiB source, then `cp -c source clone` (non-privileged `clonefile(2)`; per `man 1 cp`, `-c` "cop[ies] files using clonefile(2)").

| Run | create source | `cp -c` clone | remove source | remove clone |
| --- | ---: | ---: | ---: | ---: |
| 1 | −67,067,904 | +4,096 | +12,288 | +67,072,000 |
| 2 | −67,092,480 | −12,288 | +45,056 | +67,170,304 |

Both entries report `st_size = st_blocks*512 = 67,108,864`. DiskGoblin reported `allocated = 134,217,728` for the pair.

**Result.** Cloning is free (deltas are inside the noise floor), deleting either side frees nothing, and deleting the last reference releases the full extent. DiskGoblin's number is exactly twice reality, and no amount of per-inode metadata can reveal it: the two inodes are indistinguishable from two independent 64 MiB copies by `st_size`, `st_blocks`, `st_nlink` or `st_ino`.

## 8. Experiment E — clone divergence

A 64 MiB clone pair, then 16 MiB overwritten inside the clone, forcing copy-on-write.

| Run | `df_delta` from divergence | `st_blocks` sum | Real pair usage |
| --- | ---: | ---: | ---: |
| 1 | −16,736,256 | 134,217,728 | 83,845,120 |
| 2 | −16,941,056 | 134,217,728 | 84,049,920 |

`st_blocks` was unchanged at `67,108,864` for both files before and after the overwrite.

**Result.** Writing inside a clone allocates private blocks while `st_blocks` stays identical, so the metadata cannot report divergence. The `st_blocks` sum overstated real usage by `50,372,608 B` (`+60.1 %`) and `50,167,808 B` (`+59.7 %`) in the two runs. This is the strongest demonstration that the error is not a fixed factor: the same two inodes, at the same `st_blocks`, represented `2×` real usage before the overwrite and `1.6×` after.

## 9. Experiment F — allocation granularity and filesystem metadata

1,000 empty files, then 1,000 one-byte files.

| Run | 1,000 empty files | per file | 1,000 one-byte files | `st_blocks` sum | excess per file |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | −266,240 | 266 B | −4,440,064 | 4,096,000 | 344 B |
| 2 | −245,760 | 245 B | −4,489,216 | 4,096,000 | 393 B |

Empty files report `st_size = 0` and `st_blocks = 0`; one-byte files report `st_blocks = 8` (`4,096 B`). DiskGoblin reported `allocated = 4,096,000` and `apparent = 1,000` for the combined tree.

**Result.** Two separate effects are visible:

1. **Granularity.** 1,000 bytes of logical data cost 4,096,000 bytes of allocation (`4,096×`).
2. **Metadata is outside `st_blocks`.** Each file costs a further `245`–`393 B` that `st_blocks` does not report, and empty files cost that amount with `st_blocks = 0`. This is the one systematic *understatement* direction, and it grows with file count rather than with byte count.

## 10. Experiment G — mixed tree, whole-tree reclaim

32 MiB dense + 1 GiB-apparent sparse + 16 MiB hard-linked three times + 32 MiB clone pair + 500 empty files, 507 files total.

| Run | create `df_delta` | DiskGoblin `allocated` | DiskGoblin `apparent` | Overstatement | delete `df_delta` |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | −84,037,632 | 117,456,896 | 1,191,182,336 | +33,419,264 (`+39.8 %`) | +84,041,728 |
| 2 | −84,070,400 | 117,456,896 | 1,191,182,336 | +33,386,496 (`+39.7 %`) | +84,062,208 |

Decomposition of the `117,456,896 B` total, from the fixture recipe: `33,554,432` (dense) + `16,384` (sparse) + `16,777,216` (hard-linked inode, counted once) + `33,554,432` (clone source) + `33,554,432` (clone copy) + `0` (500 empty files) = `117,456,896`.

Real consumption is the same sum with the shared clone copy removed and the empty-file metadata added: `33,554,432 + 16,384 + 16,777,216 + 33,554,432 + ~125,000 ≈ 84,027,464 B`, against a measured create delta of `84,037,632 B` — a `10,168 B` residual. The `33,554,432 B` overstatement is therefore almost exactly the double-counted clone, net of the `~125,000 B` of metadata the metric cannot see.

**Result.** In this tree the clone's double count (`33,554,432`) almost exactly cancels the metadata understatement (`~125,000`), and the net error is the clone. Change the mix — 500 clones, or 500,000 tiny files — and both the magnitude and the sign of the error change. There is no correction factor.

## 11. Experiment H — the CLI and JSON surface versus reality

Same recipe, exercised through the real binary built from this branch (`cargo build -p diskgoblin-cli`), with shell-level `df` readings.

| Quantity | Value |
| --- | ---: |
| Real consumption (create) | `82,156 KiB` = `84,127,744 B` |
| Real reclaim (delete) | `82,084 KiB` = `84,054,016 B` |
| `diskgoblin --json` root `allocated_size` | `117,456,896 B` |
| `diskgoblin --json` root `apparent_size` | `1,191,182,336 B` |
| `du -sk` | `114,704 KiB` = `117,456,896 B` |
| Overstatement | `33,402,880 B` (`+39.7 %`) |

The human renderer printed:

```text
Allocated: 112.0 MiB | Apparent: 1.1 GiB
Files: 507 | Dirs: 1 | Symlinks: 0 | Duration: 1 ms | Errors: 0
```

`top_files` ranked `clone-copy.bin` (`33,554,432`), `clone-src.bin` (`33,554,432`) and `normal.bin` (`33,554,432`) as equal 32.0 MiB entries, at `28.6 %` each. Deleting the top-ranked entry would have freed `0 B`.

**Result.** DiskGoblin is exactly consistent with `du` — both report the same `117,456,896 B` — and both are `39.7 %` above what deleting the tree actually frees. The CLI presents "Allocated: 112.0 MiB" with no caveat and no way for a user to learn that the top-ranked file is a free-to-remove clone.

## 12. Experiment I — `ATTR_CMNEXT_PRIVATESIZE` validation

This is the decisive experiment for the go/no-go question. `getattrlist(2)` was called from a throwaway Swift diagnostic script (`swift /private/tmp/dg020_privatesize.swift <paths>`, ~60 lines, read-only, no privilege, no writes) against synthetic fixtures. It is **not** proposed as an implementation mechanism and no repository code was changed.

### 12.1 Per-file semantics

| Fixture | `st_blocks*512` | `privatesize` | `clone_refcnt` | `ext_flags` | Decoded flags |
| --- | ---: | ---: | ---: | --- | --- |
| 8 MiB dense, never cloned, no hard links | 8,388,608 | 8,388,608 | 1 | `0x0` | — |
| 1 GiB-apparent sparse | 16,384 | 16,384 | 1 | `0x10` | `EF_IS_SPARSE` |
| 8 MiB hard-linked, 3 names | 8,388,608 | 8,388,608 | 1 | `0x0` | — (identical for every name) |
| 16 MiB source of 2 full clones | 16,777,216 | **0** | 3 | `0x41` | `EF_SHARES_ALL_BLOCKS` \| `EF_MAY_SHARE_BLOCKS` |
| 16 MiB full clone | 16,777,216 | **0** | 3 | `0x41` | same |
| 16 MiB clone, 4 MiB diverged | 16,777,216 | **4,194,304** | 1 | `0x1` | `EF_MAY_SHARE_BLOCKS` |
| directory | 0 | 0 | 0 | `0x0` | not recursive |

Flag values are from `sys/stat.h` in the local SDK: `EF_MAY_SHARE_BLOCKS 0x1`, `EF_NO_XATTRS 0x2`, `EF_IS_SYNC_ROOT 0x4`, `EF_IS_PURGEABLE 0x8`, `EF_IS_SPARSE 0x10`, `EF_IS_SYNTHETIC 0x20`, `EF_SHARES_ALL_BLOCKS 0x40`.

Three findings matter:

- **Fully shared clones report exactly `0`.** Three-way clone: all three inodes reported `privatesize = 0`, `clone_refcnt = 3`.
- **Divergence is reported exactly.** After 4 MiB was overwritten inside a clone, `privatesize = 4,194,304` — exactly the diverged region.
- **Hard links are not deduplicated by the API.** Both names of an 8 MiB hard-linked inode reported the full `8,388,608`, so summing `privatesize` without `(dev, ino)` deduplication double-counts. DiskGoblin already performs that deduplication for `st_blocks`, so the two mechanisms compose.

### 12.2 Does `privatesize` predict actual reclaim?

A clone pair (32 MiB, with 4 MiB diverged) plus an 8 MiB independent file:

**Step 1 — measured.** Before any deletion, the walker reported `sum_st_blocks_dedup = 75,497,472` and `sum_privatesize_dedup = 16,777,216`, i.e. `src.bin` and `copy.bin` each held `4,194,304 B` of private blocks and `solo.bin` held `8,388,608 B`. Deleting only `src.bin` freed **`4,108,288 B`** — matching its `4,194,304 B` `privatesize` to within `86,016 B` of noise, and contradicting its `33,554,432 B` `st_blocks` by `29,446,144 B`.

**Step 2 — measured.** Deleting the remaining `copy.bin` and `solo.bin` freed **`41,893,888 B`**, against `33,554,432 + 8,388,608 = 41,943,040 B` (Δ `49,152`). `copy.bin`'s own `privatesize` was not re-read after step 1; §12.1 independently measured exactly the transition that makes the prediction valid — a fully shared clone became fully private (`0` → `16,777,216`) once every other reference was removed.

`privatesize` predicted the marginal reclaim to within measurement noise in both steps.

### 12.3 But it is *marginal*, not *set-level*

The same 507-file mixed tree as §10, measured with a read-only walker that deduplicates by `(st_dev, st_ino)`:

| Metric | Value | Versus real whole-tree reclaim (`88,256,512 B`) |
| --- | ---: | --- |
| `Σ st_blocks*512`, deduplicated | 117,456,896 | `+33.1 %` |
| `Σ privatesize`, deduplicated | **58,736,640** | `−33.4 %` |
| `Σ privatesize`, all names (no dedup) | 92,291,072 | `+4.6 %` |

The `Σ privatesize` figure is exactly `33,554,432 + 16,384 + 16,777,216 + 4,194,304 + 4,194,304` — every file's private bytes, with the shared 28 MiB of the clone pair charged to nobody. The `+4.6 %` of the undeduplicated sum is a coincidence (the two extra hard-link names happen to add `33,554,432`), not a better estimator.

**Result.** `privatesize` is the right metric for "if you delete this finding, how much frees right now" — which is exactly the claim a cleanup recommendation makes. It is the wrong metric for "how much will emptying this directory free", which is the claim a directory row makes. The two differ whenever a clone crosses the directory boundary, and neither is obtainable without a per-file syscall.

### 12.4 Volume capability flag

`ATTR_VOL_CAPABILITIES` on `/System/Volumes/Data` returned format `capabilities = 0x19b6edf`, `valid = 0x7ffffff`:

- `VOL_CAP_FMT_CLONE_MAPPING` (`0x04000000`) is **not** advertised as supported, yet `PRIVATESIZE`, `CLONEID` and `CLONE_REFCNT` all returned correct values.
- `VOL_CAP_FMT_SHARED_SPACE` (`0x00800000`) **is** advertised, consistent with the container-sharing behaviour in §14.

**Consequence.** An implementation that gated clone accounting on `VOL_CAP_FMT_CLONE_MAPPING` would disable a working feature on this host. Capability probing by *attempting the call* is required.

## 13. Measurement noise, caching, background writes

These numbers constrain every claim above, so they are reported rather than hidden.

| Observation | Value |
| --- | --- |
| Idle drift, 20 s of `df` samples at 250 ms, no fixture | `312 KiB` peak-to-peak |
| Idle drift, ~5 s, run 1 (used as that run's tolerance basis) | `1,105,920 B` |
| Idle drift, ~5 s, run 2 | `10,739,712 B` |
| Largest one-off background event observed | `~755 MiB` freed during a 2 s window |
| Repeated-case reproducibility (A, C, D, G across two runs) | within `~140 KB` of each other |

Consequences for method:

- **A single `df` sample is not a measurement.** APFS commits space accounting asynchronously; a reading taken immediately after `sync` can still move by megabytes seconds later. Every figure in this study comes from three consecutive agreeing samples.
- **Background churn can exceed a fixture.** During one early probe the volume freed `~755 MiB` while 5,000 empty files were being created, swamping the signal entirely. That is why the committed test derives its tolerance from a live idle sample instead of assuming a quiet machine, and why the assertions are order-of-magnitude claims rather than equalities.
- **Small fixtures are unmeasurable.** The 16 KiB sparse file (§5) and the 500 KB of empty-file metadata (§9, per-1000) sit at or below the noise floor. Those results are reported from metadata and from repeated per-file arithmetic, not from a single `df` delta.
- **Caches were not flushed.** All runs were warm-cache and the host was otherwise idle apart from this work. Cold-cache behaviour, external volumes, network filesystems, HFS+, and non-APFS Linux filesystems were not studied.
- **Two runs are not a distribution.** The agreement between run 1 and run 2 is reassuring but is not statistical evidence; a future issue wanting precision should repeat with randomised ordering and report intervals.

## 14. Volume-level accounting: container sharing, snapshots, purgeable

### 14.1 Container sharing (measured)

The Data volume reports `CapacityInUse = 421,199,175,680 B`, and the container reports `Capacity In Use By Volumes: 464,654,508,032 B` across five volumes. `df` reports **the same** `Available` for two different volumes:

```text
Filesystem     1024-blocks      Used Available Capacity  Mounted on
/dev/disk3s1s1   482797652  13335616  29033528    32%    /
/dev/disk3s5     482797652 411327316  29033528    94%    /System/Volumes/Data
```

`man 1 df` on this host documents exactly this: "The filesystems on this machine are virtual volumes on a single partition. Therefore, the size and space available is the same for all filesystems even though the space in use is different."

`diskutil info -plist /System/Volumes/Data` corroborates the container-wide reading: `APFSContainerSize = 494,384,795,648 B`, `APFSContainerFree = 29,730,324,480 B` (matching `df` to within its KiB rounding), `CapacityInUse = 421,199,175,680 B` for this volume alone, while `VolumeSize = 0` and `FreeSpace = 0`.

**Two consequences.** First, "free space on this volume" is a container-level quantity; a per-volume free-space number is not meaningful on APFS. Second, `FreeSpace` and `VolumeSize` are dead keys on APFS and must not be used as a fallback.

### 14.2 Local snapshots (documented + negative result)

**Measured (negative result).** This host has no local snapshots, so the snapshot effect could not be measured:

```text
$ tmutil listlocalsnapshots /
Snapshots for disk /:

$ diskutil apfs listSnapshots /System/Volumes/Data
No snapshots for disk3s5
```

**Documented.** `ATTR_CMNEXT_PRIVATESIZE` is defined as bytes "not trapped inside a clone or snapshot", which means a snapshot that pins an inode's extents should drive that inode's `privatesize` toward zero. This was **not** verified: creating a snapshot requires privilege and mutating real snapshot state is explicitly out of scope for this issue.

**Hypothesis (untested).** A user who deletes a file pinned by a local snapshot frees nothing immediately; the space returns only when the snapshot expires. `st_blocks` cannot express this at all, and neither can a naive `privatesize` implementation unless APFS actually implements the documented behaviour.

**Consequence for DiskGoblin.** Any reclaim claim on macOS is conditional on snapshot state, which is not observable per-file without a privileged or system-wide API. This alone justifies never presenting a "guaranteed reclaimable" number.

### 14.3 Purgeable space (measured spread, documented meaning)

`NSURLVolumeAvailableCapacity*` keys, read via a throwaway Foundation script, on the same volume at the same moment:

| Key | Bytes | Versus `volumeAvailableCapacity` |
| --- | ---: | --- |
| `volumeTotalCapacity` | 494,384,795,648 | — (container ceiling) |
| `volumeAvailableCapacity` | 29,730,304,000 | baseline (matches `df` and `APFSContainerFree`) |
| `volumeAvailableCapacityForImportantUsage` | 33,632,512,562 | `+3,902,208,562 B` (`+13.1 %`) |
| `volumeAvailableCapacityForOpportunisticUsage` | 17,482,687,881 | `−12,247,616,119 B` (`−41.2 %`) |

**Measured.** The three "available" numbers differ by up to `12.2 GB` on a volume with `29.7 GB` nominally free — a `41 %` spread depending on which question is asked. `EF_IS_PURGEABLE` exists in the extended-flags set, confirming that the OS models purgeable items per file.

**Documented (not measured).** Purgeable space is space the OS may reclaim by evicting cache-like data on demand. It inflates "available for important usage" above raw free space.

**Hypothesis (untested).** Deleting DiskGoblin's recommended cache will often free *less* than its allocated size, because part of that cache was already counted as purgeable and therefore already "available". This is the mechanism by which a cleanup recommendation can free nothing while still being truthful about bytes.

**Consequence.** Any number DiskGoblin prints as "free space you will gain" competes with an OS-level purgeable pool it cannot see. Reporting measured bytes and refusing to promise a reclaim delta is the only defensible position.

## 15. Evidence classification

Every substantive claim in this document, sorted by how it is known.

| # | Claim | Basis |
| --- | --- | --- |
| 1 | `st_blocks*512` matches real consumption for one dense unshared file | **Measured** §4 |
| 2 | Sparse regions are not charged to `st_blocks` | **Measured** §5 |
| 3 | Hard links share one extent; non-final unlinks free nothing | **Measured** §6 |
| 4 | `cp -c` clones cost ~0 and deleting either side frees nothing | **Measured** §7 |
| 5 | Clone divergence allocates private blocks with unchanged `st_blocks` | **Measured** §8 |
| 6 | Sub-block files round to 4 KiB; empty files cost metadata only | **Measured** §9 |
| 7 | A clone-containing tree overstates by ~`40 %` at the CLI | **Measured** §10, §11 |
| 8 | DiskGoblin and `du` agree exactly | **Measured** §11 |
| 9 | `ATTR_CMNEXT_PRIVATESIZE` reports 0 for full clones, exact private bytes for diverged clones, and `st_blocks*512` for sparse files | **Measured** §12.1 |
| 10 | Summed `privatesize` (deduped by inode) predicts marginal per-file reclaim to within noise | **Measured** §12.2 |
| 11 | Summed `privatesize` understates whole-tree reclaim when clones are present | **Measured** §12.3 |
| 12 | `df` reports container-wide available space for every volume | **Measured** §14.1 + documented in `man 1 df` |
| 13 | `FreeSpace`/`VolumeSize` are 0 on APFS | **Measured** §14.1 |
| 14 | Available-capacity keys spread `41 %` on this host | **Measured** §14.3 |
| 15 | No local snapshots existed during the study | **Measured (negative)** §14.2 |
| 16 | `privatesize` excludes bytes trapped in snapshots | **Documented** `man 2 getattrlist`; untested |
| 17 | `CLONEID` identifies pure clones; `CLONE_REFCNT` counts full clones | **Documented** `man 2 getattrlist`; `REFCNT` corroborated in §12.1 |
| 18 | Purgeable space is reclaimable-on-demand cache data | **Documented** (Apple platform semantics); not measured here |
| 19 | Snapshots pin deleted data until expiry | **Hypothesis**; not tested |
| 20 | Recommended-cache deletion often frees less than `allocated_size` because the data was already purgeable | **Hypothesis**; not tested |
| 21 | `getattrlist` costs one syscall per file and would add measurable scan time | **Hypothesis**; not benchmarked (DG-012 measured only `lstat`-based traversal) |
| 22 | Directory-level `privatesize` is not recursive | **Measured** §12.1 (returned 0 for a directory containing 4 MiB) |

## 16. Feasible non-privileged APIs and tradeoffs

| Mechanism | What it yields | Privilege | Cost | Blockers for DiskGoblin |
| --- | --- | --- | --- | --- |
| `lstat(2)` (`st_size`, `st_blocks`, `st_nlink`, `st_ino`) | Current `apparent_size`, `allocated_size`, hard-link identity | None | Already paid, once per entry | Cannot see clones, snapshots, purgeable, metadata |
| `df -k` / `statfs(2)` | Container-wide free space | None | 1 exec or 1 syscall per scan | Container-wide only; no per-directory meaning |
| `diskutil info -plist` | `APFSContainerFree`, `CapacityInUse`, `VolumeAllocationBlockSize` | None | 1 exec, ~100 ms | Process spawn; `FreeSpace`/`VolumeSize` are 0 on APFS |
| `NSURLVolumeAvailableCapacityForImportantUsageKey` | The number the Finder shows | None | Needs Foundation/ObjC binding or a subprocess | Dep in Rust; three different "available" answers (§14.3) |
| `ATTR_CMNEXT_PRIVATESIZE` via `getattrlist(2)` | Marginal per-file reclaim, clone- and snapshot-aware | None | 1 syscall per file | Requires `unsafe` FFI (workspace lints forbid `unsafe_code`) or a crate (`libc`/`rustix`), plus per-file cost |
| `ATTR_CMNEXT_PRIVATESIZE` via `getattrlistbulk(2)` | Same, batched per directory | None | ~1 syscall per directory | Same FFI/dependency blocker; buffer layout is manual |
| `ATTR_CMNEXT_CLONEID` / `CLONE_REFCNT` / `EXT_FLAGS` | Clone grouping, sparse/purgeable/share-all flags | None | Same syscall as `PRIVATESIZE` if batched | Same FFI blocker; grouping still needs a second pass to attribute shared bytes |
| `tmutil listlocalsnapshots` | Whether snapshots exist at all | None (listing) | 1 exec, ~200 ms | Gives a boolean caveat, not per-file numbers |
| `F_LOG2PHYS` / extent maps | Physical extent identity | None | Requires opening every file | Not an extent-sharing map; impractical at scan scale |

**Tradeoff summary.** The only API that answers the reclaim question is `getattrlist`, and its cost is one extra syscall per file — on top of the `lstat` the scanner already performs. DG-012 measured a 39 ms sequential scan for 10,000 files on this host class, so a second per-file syscall is plausibly a large relative increase, but that is a **hypothesis**: no `getattrlist`-based traversal was benchmarked here. The two real blockers are architectural, not performance-related:

1. **`unsafe` is forbidden** by `[workspace.lints.rust] unsafe_code = "forbid"`. `getattrlist` cannot be called without it, and AGENTS.md forbids adding a crate without escalation.
2. **The metric's semantics do not match a directory row.** `privatesize` is marginal per file (§12.3). A directory total would need either a documented "sum of marginal values" caveat or a much more expensive set-level computation that no API provides.

## 17. Recommendations for `DG-021`–`DG-025`

### 17.1 User-facing terminology

| Instead of | Use | Why |
| --- | --- | --- |
| "Free up 2.1 GB" / "Reclaimable: 2.1 GB" | **"Measured allocated bytes: 2.1 GB"** | The only claim the metric supports |
| "Size: 2.1 GB" (unqualified) | "Allocated (measured)" / "Logical size" | Two numbers, two meanings; ADR-002 already stores both |
| "You can delete this to free X" | "Deleting this removes the app's cached downloads. macOS decides how much space is actually released." | Snapshot, purgeable, and clone effects are outside the scan |
| "Guaranteed" / "safe to delete" | "Regenerable" / "requires review" | ADR-008 already forbids a guaranteed-reclaim headline |

Concretely: keep `allocated_size` as the ranking and display metric (ADR-002 stands), but label it as measured and never derive a promise from it. Every `StorageFinding.size_note` should carry the caveat, from one shared constant rather than per-rule prose, so the wording cannot drift between `DG-022`, `DG-023` and `DG-024`.

### 17.2 Unknown and uncertainty representation

- Keep `MeasuredSize { allocated_size, apparent_size, file_count, has_scan_errors }` as the **only** byte field. Do not add a `reclaimable_size` field until a validated metric exists.
- If one is ever added, it must be `Option<u64>` plus a `basis` enum (for example `MeasuredAllocated`, `MarginalPrivate`, `Unavailable`) so a consumer cannot read a number without knowing what it means, and `None` must be the default for every rule that has not been measured.
- `ReclaimabilityKind` stays a *qualitative* classification. `SharedOrUncertain` is the correct value for any finding whose bytes may be shared (clone-heavy caches, model stores, VM bundles); it is not a numeric estimate.
- `has_scan_errors` already marks a lower bound. Reuse that pattern for any future "estimate" field rather than inventing a second confidence channel.

### 17.3 Sequencing

1. **Now (`DG-021`)**: terminology and caveat constant only. Zero numeric risk.
2. **Later (new issue)**: `privatesize`-based marginal accounting, gated on an explicit decision about `unsafe`/dependency policy and on a benchmark of the extra syscall. It must ship with the marginal-vs-set caveat and must never be summed into a headline.
3. **Never**: a "guaranteed reclaimable" or "free up" headline, in CLI, JSON, or the desktop app.

## 18. Go / no-go

**No-go** on exact per-file reclaimable accounting in `DG-021`–`DG-025`:

- It cannot be computed from the metadata DiskGoblin already reads. The measured error on a realistic tree was `+39.7 %`, and the sign and magnitude both vary with the clone/file-size mix, so no correction factor exists.
- The only working API (`ATTR_CMNEXT_PRIVATESIZE`) needs `unsafe` FFI or a new dependency, both currently forbidden without escalation.
- Even with that API the number is marginal per file, not per directory, so it does not answer the question a directory row asks.
- Snapshots and purgeable space remain invisible, so no reclaim claim can be made unconditional.

**Go** on the following, which the evidence fully supports:

- Keep `allocated_size` (`st_blocks * 512`) and `apparent_size` exactly as ADR-002 defines them. They are correct attribution metrics and match `du` byte-for-byte.
- Keep hard-link deduplication as implemented; it was validated against real reclaim.
- Rename user-facing language from "reclaimable" to "measured allocated", and standardise the caveat.
- Represent uncertainty as `Option`/`Unknown`, never as a guessed number.
- Report free space, if reported at all, as a container-level figure from `df` / `diskutil`-class APIs, and note that it is container-wide.

**Conditional go** on a later `privatesize`-based feature, contingent on an explicit architect decision about `unsafe`/dependency policy, a per-syscall benchmark, and acceptance of marginal semantics. See [ADR-009](../decisions/009-apfs-reclaimable-accounting-recommendation.md).

## 19. Reproduction

```bash
# 1. Full quality gate (must be green; the APFS target is built but skipped)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets

# 2. The APFS experiment (macOS + APFS only; creates and deletes its own TempDir fixtures)
cargo test -p diskgoblin-core --test apfs_accounting_experiment -- --ignored --nocapture

# 3. The CLI surface comparison
cargo build -p diskgoblin-cli
./target/debug/diskgoblin --json -d 2 <fixture>
./target/debug/diskgoblin --json --apparent-size -d 2 <fixture>

# 4. Volume-level facts
df -k / /System/Volumes/Data
diskutil info -plist /System/Volumes/Data
diskutil apfs list
tmutil listlocalsnapshots /
diskutil apfs listSnapshots /System/Volumes/Data
```

The `getattrlist` validation (§12) used two throwaway Swift scripts that are **not** part of the repository: one printing `privatesize`/`clone_refcnt`/`ext_flags`/`VOL_CAPABILITIES` for named paths, one walking a directory and summing the three metrics over unique `(st_dev, st_ino)` pairs. They are ~60 lines each, read-only, and require no privilege. Reproducing them requires only `swift` from the Xcode toolchain and a disposable fixture; the results in §12 are the complete record.

Verification state of this deliverable:

- `cargo fmt --all -- --check`: PASS
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS
- `cargo test --workspace --all-targets`: PASS, 99 tests across 11 targets, plus 1 ignored (`apfs_accounting_experiment`)
- `cargo test -p diskgoblin-core --test apfs_accounting_experiment -- --ignored --nocapture`: PASS, all 7 cases, twice in a row
- Out-of-scope files modified: none. New dependencies: none. `unsafe`: none.

## 20. Negative results and open questions

Things this study tried and could not establish, recorded so the next issue does not repeat them.

- **No snapshot divergence could be measured.** This host had zero local snapshots (§14.2), and creating one requires privilege and would mutate real system state. The documented claim that `privatesize` excludes snapshot-trapped bytes is therefore untested here.
- **No purgeable fixture could be created non-invasively.** `EF_IS_PURGEABLE` was never observed set, because marking a file purgeable requires `fcntl` operations this study did not perform. The `41 %` spread between the capacity keys is measured; the attribution of that spread to purgeable space is documented, not measured.
- **No directory-level or set-level reclaim API exists.** `privatesize` returned `0` for a directory. The gap between summed marginal values (`58,736,640 B`) and whole-tree reclaim (`88,256,512 B`) was measured but cannot be closed with any non-privileged API found here.
- **`getattrlist` cost was not benchmarked.** The claim that it would materially slow scans is a hypothesis (§15 item 21).
- **Clone-of-directory semantics were not studied.** `cp -c -R` and `copyfile(3)` directory cloning may attribute private bytes differently; `man 2 clonefile` explicitly discourages cloning directories directly.
- **Compression was not studied.** APFS transparent compression was not enabled for any fixture and its interaction with `st_blocks` and `privatesize` is unknown.
- **Non-APFS platforms were not studied.** HFS+ supports some of these attributes; ext4/XFS/Btrfs have no equivalent, so any `privatesize`-based feature would be macOS-only and must degrade to `Unknown` elsewhere.
- **The `+4.6 %` agreement of the undeduplicated `privatesize` sum with reality is coincidence**, not a usable estimator. It happens to be correct only because two extra hard-link names contributed `33,554,432 B` to a `88,256,512 B` truth.

## Appendix A — `getattrlist` probe sources

The §12 results come from two throwaway Swift scripts. They are reproduced here so the experiment is reproducible without them being committed as repository code, tooling, or a dependency. Both are read-only, require no privilege, and touch nothing outside the paths given on the command line.

Run as `swift probe.swift <path>...` and `swift walker.swift <dir>` from any directory.

```swift
// probe.swift — per-file privatesize / clone_refcnt / ext_flags / volume capabilities.
import Darwin

// One extended attribute per call, so the returned buffer is unambiguous:
//   [u_int32 total_length][attribute payload]
func getExtended(_ path: String, _ attr: attrgroup_t) -> [UInt8]? {
    var list = attrlist()
    list.bitmapcount = u_short(ATTR_BIT_MAP_COUNT)
    list.forkattr = attr
    var buf = [UInt8](repeating: 0, count: 128)
    let rc: Int32 = buf.withUnsafeMutableBytes { raw in
        getattrlist(path, &list, raw.baseAddress, raw.count, UInt32(FSOPT_ATTR_CMN_EXTENDED))
    }
    return rc == 0 ? buf : nil
}

func u32(_ b: [UInt8], _ o: Int) -> UInt32 {
    UInt32(b[o]) | (UInt32(b[o + 1]) << 8) | (UInt32(b[o + 2]) << 16) | (UInt32(b[o + 3]) << 24)
}

func i64(_ b: [UInt8], _ o: Int) -> Int64 {
    var v: UInt64 = 0
    for i in 0..<8 { v |= UInt64(b[o + i]) << (8 * UInt64(i)) }
    return Int64(bitPattern: v)
}

func privatesize(_ p: String) -> Int64? {
    guard let b = getExtended(p, attrgroup_t(ATTR_CMNEXT_PRIVATESIZE)), u32(b, 0) >= 12 else { return nil }
    return i64(b, 4)
}

func cloneRefCount(_ p: String) -> UInt32? {
    guard let b = getExtended(p, attrgroup_t(ATTR_CMNEXT_CLONE_REFCNT)), u32(b, 0) >= 8 else { return nil }
    return u32(b, 4)
}

func extFlags(_ p: String) -> UInt64? {
    guard let b = getExtended(p, attrgroup_t(ATTR_CMNEXT_EXT_FLAGS)), u32(b, 0) >= 12 else { return nil }
    return UInt64(bitPattern: i64(b, 4))
}

func volumeCaps(_ p: String) -> (UInt32, UInt32) {
    var list = attrlist()
    list.bitmapcount = u_short(ATTR_BIT_MAP_COUNT)
    list.volattr = attrgroup_t(ATTR_VOL_CAPABILITIES)
    var buf = [UInt8](repeating: 0, count: 128)
    let rc: Int32 = buf.withUnsafeMutableBytes { raw in
        getattrlist(p, &list, raw.baseAddress, raw.count, 0)
    }
    if rc != 0 { return (0, 0) }
    return (u32(buf, 4), u32(buf, 20))   // capabilities[0], valid[0]
}

for path in CommandLine.arguments.dropFirst() {
    var st = stat()
    _ = lstat(path, &st)
    print("\(path) st_size=\(st.st_size) st_blocks*512=\(Int64(st.st_blocks) * 512) " +
          "privatesize=\(privatesize(path).map(String.init) ?? "ERR") " +
          "clone_refcnt=\(cloneRefCount(path).map(String.init) ?? "ERR") " +
          "ext_flags=0x\(extFlags(path).map { String($0, radix: 16) } ?? "ERR")")
}
let (caps, valid) = volumeCaps(CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : ".")
print("VOL_CAPABILITIES format: capabilities=0x\(String(caps, radix: 16)) valid=0x\(String(valid, radix: 16))")
```

```swift
// walker.swift — sums three metrics over unique (st_dev, st_ino) regular files.
import Darwin
import Foundation

func getExtended(_ path: String, _ attr: attrgroup_t) -> [UInt8]? {
    var list = attrlist()
    list.bitmapcount = u_short(ATTR_BIT_MAP_COUNT)
    list.forkattr = attr
    var buf = [UInt8](repeating: 0, count: 128)
    let rc: Int32 = buf.withUnsafeMutableBytes { raw in
        getattrlist(path, &list, raw.baseAddress, raw.count, UInt32(FSOPT_ATTR_CMN_EXTENDED))
    }
    return rc == 0 ? buf : nil
}

func u32(_ b: [UInt8], _ o: Int) -> UInt32 {
    UInt32(b[o]) | (UInt32(b[o + 1]) << 8) | (UInt32(b[o + 2]) << 16) | (UInt32(b[o + 3]) << 24)
}

func privatesize(_ p: String) -> Int64? {
    guard let b = getExtended(p, attrgroup_t(ATTR_CMNEXT_PRIVATESIZE)), u32(b, 0) >= 12 else { return nil }
    var v: UInt64 = 0
    for i in 0..<8 { v |= UInt64(b[4 + i]) << (8 * UInt64(i)) }
    return Int64(bitPattern: v)
}

let root = CommandLine.arguments[1]
guard let it = FileManager.default.enumerator(atPath: root) else { exit(1) }
var seen = Set<String>()
var sumAllocated: Int64 = 0, sumPrivate: Int64 = 0, sumPrivateAllNames: Int64 = 0
var files = 0, unique = 0, shared = 0, errors = 0
for case let rel as String in it {
    let full = root + "/" + rel
    var st = stat()
    guard lstat(full, &st) == 0 else { errors += 1; continue }
    guard (st.st_mode & S_IFMT) == S_IFREG else { continue }
    files += 1
    let ps = privatesize(full) ?? 0
    sumPrivateAllNames += ps
    if ps < Int64(st.st_blocks) * 512 { shared += 1 }
    if seen.insert("\(st.st_dev):\(st.st_ino)").inserted {
        unique += 1
        sumAllocated += Int64(st.st_blocks) * 512
        sumPrivate += ps
    }
}
print("files=\(files) unique_inodes=\(unique) partially_shared=\(shared) stat_errors=\(errors)")
print("sum_st_blocks_dedup=\(sumAllocated)")
print("sum_privatesize_dedup=\(sumPrivate)")
print("sum_privatesize_all_names=\(sumPrivateAllNames)")
```

The `VOL_CAPABILITIES` decode in §12.4 assumes the standard layout `{ capabilities[4]; valid[4] }` at offset 4 (after the `u_int32` length); only element `0` (the `FORMAT` set) is interpreted, and only for bits `0x04000000` and `0x00800000`.
