# Source Revision & Conflict Verification (`v1.3.0`)

## Implementation

- Table `studio_source_revisions` (schema v3 additive): id, project_id, parent_id, label, source_digest, manifest JSON (snapshotDir, files[{path,sha256,size}], fileCount, totalBytes), created_at.
- `compute_source_digest` walks project root skipping `node_modules`, `.git`, `out`, `dist`, `renders`, `artifacts`, `review` (RAEA render output), `.raea`, `.hyperframes`, `target`, `__pycache__`, `.framebridge`, `.next`, `.cache`, `.turbo`, `coverage`; skips symlinks, hidden dirs, non-allowlisted extensions, files >1 MiB, total >8 MiB, >600 files, binary/non-UTF8 content. Digest hashes sorted `relative_path + file_sha256`.
- Snapshots copied to app data (`<data_dir>/studio-review/projects/<id>/revisions/<rev>/source`), never inside project or git; large media never duplicated. Creating a checkpoint reuses existing revision when digest matches (except forced result snapshots).
- Diffs use `git diff --no-index --text --unified=3` per changed/added/deleted file with rewritten project-relative `a/` `b/` headers, truncated at 200 KiB; fallback reports file change without invented line diff.
- Restore (`restore_source_revision`) checks current working digest against latest recorded revision; refuses with `SOURCE_CONFLICT` when manual edits exist, preserves unrelated user/media files, removes only tracked source files added by later revisions, copies target snapshot atomically, verifies restored digest, and records a new linear revision.
- Refinement plan creation refuses stale report digest (`SOURCE_CONFLICT`); applying a plan refuses changed source; revert refuses if manual edits occurred after refinement.

## Verification results

| Check | Test / evidence | Status |
| --- | --- | --- |
| Media binaries, node_modules, build outputs excluded; snapshots outside project | `studio_tool_registry_and_custom_engine_artifact_registration` (asserts `color.txt`/`index.html` included, `.bin`/`.mp4` excluded; snapshot dir in app data not project) | PASS |
| RAEA `review/goal.json` excluded from source digest | live RAEA test (regression found: first run source_conflict; fixed by excluding `review`/`.raea`/`.hyperframes`; second live run passed) | PASS |
| Linear source revisions before/after agent edit + unified diff | `studio_refinement_agent...` test + live RAEA evidence JSON (`sourceDiff` shows `compositions/main.tsx`) | PASS |
| Restore reverts source to base byte-identically | fake-agent test + live RAEA (`sourceRestoredToInitial=true`) | PASS |
| Manual edit after revert triggers `SOURCE_CONFLICT` and preserves manual file | fake-agent test (`color.txt` stays `0x112233`) | PASS |
| Stale plan/report rejected after source change | NLE tests (`REVISION_CONFLICT`) + Studio `create_studio_refinement_plan` digest check + live initial regression | PASS |
| Lightweight storage (no media duplication) | manifest totals source-only; snapshots text files only | PASS |

## Limitations

- Snapshots are full source-file copies per unique digest (text-only, bounded 8 MiB) rather than delta chains; media assets are never duplicated.
- Concurrent manual edits made simultaneously with a running coding agent cannot be perfectly attributed; post-run conflicts are detected by digest before restore/apply, and live agent sandboxing remains workspace-scoped.
