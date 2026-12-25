# ADR-009: APFS Reclaimable Accounting — Measurement-Only Positioning

- **Status:** Accepted
- **Date:** 2026-12-25
- **Deciders:** Principal Architect, Product Owner
- **Related:** [ADR-002](002-size-metrics-and-hardlinks.md), [ADR-003](003-symlinks-mounts-and-errors.md), [ADR-004](004-result-model-and-streaming.md), [ADR-008](008-deterministic-storage-intelligence-and-reclaimability.md)
- **Evidence:** [DG-020 APFS reclaimable storage study](../experiments/apfs-reclaimable-storage-study.md)
- **Supersedes:** nothing. ADR-002's size definitions stand unchanged.

> **Decision Record (2026-12-25):** Accepted by Product Owner and Principal Architect for Milestone `M5` (`DG-021`–`DG-025`). Option D (measurement-only positioning + shared `MEASURED_BYTES_CAVEAT` constant in `diskgoblin-core`, keeping `unsafe_code = "forbid"` and zero numeric reclaimable-bytes fields) is adopted. Marginal `ATTR_CMNEXT_PRIVATESIZE` (§Decision 5) remains deferred behind its four explicit gates.

## Context

ADR-002 defines two per-entry metrics: `apparent_size` (`st_size`) and `allocated_size` (`st_blocks * 512`), with hard-link deduplication by `(st_dev, st_ino)`. ADR-008 then requires that storage findings separate *measured bytes* from *what the user might reclaim*, and forbids any "guaranteed reclaimable space" headline.

`DG-020` measured how far apart those two ideas actually are on APFS. The results that force a decision:

1. **`st_blocks * 512` cannot distinguish shared extents.** A 64 MiB file plus a non-privileged `cp -c` clone reports `134,217,728` allocated bytes; deleting the tree frees `67,108,864`. On a realistic mixed tree, DiskGoblin's root `allocated_size` was `117,456,896 B` against `84,054,016 B` of real reclaim — an overstatement of `39.7 %`. Overwriting inside a clone changes real usage while `st_blocks` stays identical, so the error is not a constant factor.
2. **Two smaller errors point the other way.** Empty files report `st_blocks = 0` yet cost `245`–`393 B` each of filesystem metadata; 1,000 one-byte files cost `4,096 B` each. Nothing in the metric reports that.
3. **A validated alternative exists but is narrower and gated.** `ATTR_CMNEXT_PRIVATESIZE` via `getattrlist(2)` returned exactly `0` for fully shared clones, exactly `4,194,304 B` for a clone with a 4 MiB diverged region, and predicted marginal reclaim to within measurement noise. But it is *marginal*: summed over a mixed tree it gave `58,736,640 B` where whole-tree deletion freed `88,256,512 B`. It also requires `unsafe` FFI or a new dependency, both currently forbidden.
4. **Snapshots and purgeable space are invisible.** This host had no snapshots (negative result), and the three available-capacity figures for the same volume spread by `41 %` (`29.7 GB` vs `33.6 GB` vs `17.5 GB`). No per-file metric can express either effect.

The question for this ADR is therefore narrow: **what should DiskGoblin claim about reclaimable space in `DG-021`–`DG-025`, and does it ever add a reclaim number?**

## Decision

### 1. No-go: no reclaimable-bytes field in `DG-021`–`DG-025`

`ScanReport`, `DirSummary`, `FileEntry`, `MeasuredSize` and `StorageFinding` gain **no** reclaimable-size field in this milestone. The measured error is `+39.7 %` on a realistic tree, its sign and magnitude vary with the clone and small-file mix, and no correction factor exists. Shipping a number with that error under a cleanup label would violate ADR-008 §2 more seriously than shipping no number.

`allocated_size` remains the default ranking and display metric (ADR-002 §2 is unchanged) and is relabelled in presentation as **measured allocated bytes**.

### 2. Hard-link deduplication is confirmed and unchanged

The existing `(dev, ino)` deduplication in `aggregator.rs` was validated against real reclaim (4 names over one 32 MiB inode: `33,554,432 B` reported, and removing non-final names freed `0 B`). No change.

### 3. Terminology contract for all insight surfaces

CLI human output, `--json`, the HTTP/Tauri transports, and the desktop inspector must use one vocabulary:

| Quantity | Required label |
| --- | --- |
| `allocated_size` | "Allocated (measured)" |
| `apparent_size` | "Logical size" |
| Free space, if shown at all | "Container free space" (never "free space on this volume") |
| A finding's bytes | "Measured allocated bytes" |

Prohibited in every surface: "free up", "reclaimable", "guaranteed", "will free", and any sentence pairing a finding's bytes with a predicted free-space gain.

The APFS caveat is a single shared constant in `diskgoblin-core` (for example `platform::MEASURED_BYTES_CAVEAT`) rather than per-rule prose, so `DG-022`, `DG-023` and `DG-024` cannot drift apart. Suggested text, to be finalised by the architect:

> Measured allocated bytes. macOS may release less than this if the data is shared with a copy-on-write clone or an APFS snapshot, or if part of it is already counted as purgeable.

### 4. Uncertainty is `Option`, never a guess

If any future field estimates reclaim, it must be `Option<u64>` accompanied by a `basis` enum with at least `MeasuredAllocated`, `MarginalPrivate` and `Unavailable`. `None` is the default for every rule that has not been measured. `MeasuredSize.has_scan_errors` continues to mark a lower bound and must not be replaced by a second confidence channel.

`ReclaimabilityKind` (ADR-008) remains qualitative. `SharedOrUncertain` is the correct value for clone-heavy or blob-shared content; it carries no number.

### 5. Conditional go (deferred, requires a new ADR): marginal `privatesize`

A later issue **may** add a macOS-only, opt-in `marginal_reclaimable_size` computed from `ATTR_CMNEXT_PRIVATESIZE`, but only if all four gates are cleared:

1. **Architect decision on `unsafe`/dependency policy.** `getattrlist` needs `unsafe` FFI (currently `unsafe_code = "forbid"`) or a crate such as `libc`/`rustix` (currently forbidden without escalation). This ADR does not grant either.
2. **A benchmark of the extra syscall.** One `getattrlist` per file, or `getattrlistbulk` per directory, on top of the existing `lstat`. Not measured by DG-020; DG-012 measured only `lstat`-based traversal.
3. **Marginal semantics documented everywhere.** The value means "bytes freed if this file is deleted and everything else stays". It must never be summed into a directory total, because summed marginal values understate whole-tree reclaim whenever a clone crosses the boundary (`58,736,640 B` vs `88,256,512 B` measured).
4. **Non-APFS and non-macOS degrade to `Unavailable`**, and capability detection must attempt the call rather than trusting `VOL_CAP_FMT_CLONE_MAPPING` — that bit was **not** advertised on the test volume even though `PRIVATESIZE` and `CLONE_REFCNT` returned correct values.

Even when cleared, the value stays `Option`, stays per-finding, and is never aggregated into a headline.

### 6. Free-space reporting, if any

Any free-space figure must come from a container-level source (`df`, `statfs`, or `APFSContainerFree`) and be labelled container-wide, because `man 1 df` documents that all APFS volumes on one partition report identical available space. `VolumeSize` and `FreeSpace` from `diskutil` are `0` on APFS and must never be used as a fallback.

## Consequences

### Positive

- No surface can promise a reclaim figure that measurement shows to be wrong by ~40 %.
- The terminology decision is cheap, ships inside `DG-021`, and needs no new API, dependency, or `unsafe`.
- ADR-002's metrics are explicitly validated as attribution metrics, which is what they are good at.
- The validated-but-gated path to real accounting is documented with its four gates, so a future issue does not re-litigate the research.

### Negative

- DiskGoblin still cannot answer "how much will I actually get back?" — the question users most want answered. This ADR accepts that gap deliberately rather than papering over it.
- "Measured allocated bytes" is less satisfying copy than "free up 2 GB", and users may still infer a reclaim promise. Mitigation: the shared caveat constant plus `SharedOrUncertain` on clone-heavy findings.
- If the architect later approves `privatesize`, the marginal-vs-set distinction will be a permanent source of support questions, because the honest answer to "what does emptying this folder free?" is still unavailable.

### Neutral

- ADR-002 and ADR-008 are unchanged; this ADR adds constraints on presentation, not on storage.
- The `getattrlist` findings are recorded in the DG-020 study even though no code uses them, so the research is not lost if the gates are never cleared.

## Alternatives considered

| Option | Verdict |
| --- | --- |
| **A. Ship `privatesize` accounting now** | Rejected. Needs `unsafe`/a dependency, is unbenchmarked, and is marginal per file, so it would create a directory-total bug immediately. |
| **B. Apply a correction factor to `st_blocks`** | Rejected. The measured error ranges from `+39.7 %` on a clone-heavy tree to a metadata-driven understatement on a tiny-file tree; the factor is not stable. |
| **C. Detect clones by comparing file contents or sizes** | Rejected. Content hashing is I/O-proportional and cannot detect sharing, only equality; two independent identical files are not clones, and two clones may differ. |
| **D. Terminology-only, no numeric change (this ADR)** | **Recommended.** Zero risk, ships in `DG-021`, and leaves the door open. |
| **E. Keep the status quo and say nothing** | Rejected. §11 of the study shows the CLI already prints "Allocated: 112.0 MiB" with no caveat and ranks a free-to-remove clone as the top file. Silence is already misleading. |

## Open questions for the reviewer

1. Approve or reject the shared-caveat wording in §Decision 3, and confirm it belongs in `diskgoblin-core` rather than per rule.
2. Is `unsafe` FFI ever acceptable in `diskgoblin-core` for a macOS-only feature, or must any `privatesize` work wait for an approved crate dependency?
3. Should a future marginal metric be scoped to *file-level findings only* (where it is correct) and explicitly withheld from directory findings?
4. Does the architect want a "container free space" line in the CLI banner at all, given it is container-wide rather than per-scan-root?
