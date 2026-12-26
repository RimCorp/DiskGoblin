# DG-025 manual macOS smoke test

Automated verification: fixture-driven Vitest exercises grouped findings, disjoint
measured totals, filters/reset, metric changes, selection, Locate, Reveal guards,
keyboard handlers and ARIA attributes. Existing HTTP/Tauri tests remain unchanged.
The production frontend and headless desktop backend are also checked.

Manual packaged UI status: **pending**. The computer/browser access host was
unavailable in the implementation environment; no visual viewport or Finder
interaction result is claimed.

On macOS:

1. Run `npm run package:macos` here and open
   `dist-macos/DiskGoblin.app`. Use a disposable synthetic directory containing
   known storage patterns (for example `Library/Caches/Google/GoogleUpdater/crx_cache`)
   and ordinary unmatched files. Keep all actions read-only.
2. At 1440×900, scan that directory. Confirm Folders is selected by default,
   treemap drill-down and breadcrumbs work, and Files remains scoped to the viewed
   folder. Check progress, Cancel, rescan and the error drawer.
3. Open Insights. Confirm the whole-scan scope, measured-byte caveat, category
   sections and confidence/review badges. Change Allocated/Apparent and check row
   sizes, group subtotals and order without rescanning.
4. Filter to no matches and reset. Collapse a section. Tab to a finding, use
   ArrowUp/ArrowDown across visible rows, Enter/Space to select and Escape to clear.
5. Select a finding and inspect its complete path, owner, evidence, lower-bound
   warning, guidance, caveats and read-only workflow text. Locate its directory
   (or file parent) in the treemap. Verify a finding beyond loaded tree depth
   explains why Locate is disabled. Reveal a concrete existing fixture path in
   Finder; aggregates, excluded paths and virtual views must disable Reveal.
6. Repeat at 1100×720. Filter controls must wrap, inspector content must scroll
   within its bounded height, and treemap and footer must remain usable.
7. Check a scan with no matches and, when available, an explicit virtual-device
   root and excluded device mount. Unknown confidence must remain neutral;
   mount omissions must be separate from scan errors.
8. Repeat a representative scan via the existing `--ui` HTTP bridge and compare
   with the packaged host. No cleanup or command-execution action should exist.

Record macOS version, application build/commit, both viewport results and any
remaining host-specific differences before marking the manual check complete.
