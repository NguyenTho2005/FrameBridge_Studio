# Tasks

- [x] Locate the 300-second wall-clock timer and duplicate HTTP timeout.
- [x] Implement progress-aware timeout and profile policy.
- [x] Verify deadline behavior, cancellation and existing regression suites.
- [x] Complete project and media lifecycle and production workflow changes.
- [x] Run authenticated native matrix, package, verify and apply the Stable gate.

## Additional acceptance

The first five tasks record prior work. The following checks apply to the revised source. See [evidence](../../docs/verification/v1.5.4/refinement/README.md).

- [x] Neutral tokens, workspace chrome, clip palette and responsive empty preview.
- [x] Persist session identity early, constrain HTTP reconnect and detect partial responses.
- [x] Verify both themes, languages, seven sizes and performance against the same native workload.
- [ ] Continuous authenticated production, failure matrix, soak and release gate on updated code.

## Concurrent production
- [x] Reproduce opening a second project during an SQLite write lock in isolated native profiles.
- [x] Separate project admission, cancellation, render events and progress from the visible workspace.
- [x] Verify parallel activity, resource limits, output ownership, native progress and soak before replacing packages.

- [x] Verify resource queuing and overlapping native renders with isolated CLI projects.
- [x] Verify distinct downloaded images, Vietnamese speech and final exports through controlled RPC.
- [x] Validate atomic NLE revisions and explicit rejection of stale writes.
- [ ] Verify authenticated multi-turn production across providers, including interruption recovery (live `agy` + `gemini` concurrent single-turn PASS; `claude`/`xkiro` account-blocked; full parallel `agy`+`opencode` 30s video run not completed).
- [x] Verify optional Remotion install, native template render and playback following download consent.
- [x] Verify repair and removal in a disposable profile.
- [x] Verify long-run memory recovery on the release candidate before packaging (30-min soak exit `0`, `0` orphans, Rust PSS `+12.02 MiB`, `WebKitWebProcess` `+94.75 MiB` post-warmup — classified **Release Candidate**, 120-min soak `UNVERIFIED`).

## Project & media deletion ownership fix + final RC packaging
- [x] Fix root cause of missing managed projects classified as `External` (`classify_project_path` + `normalize_path_via_existing_ancestor`).
- [x] Enable all 3 deletion modes for managed projects, opt-in safe external physical deletion, active Agent/Render/TTS blocking, accurate disk/reclaimable stats, and Media Library / NLE parity.
- [x] Native E2E `verify-project-deletion-native.py` 17/17 PASS (`sqliteIntegrity: "ok"`).
- [x] Build, optimize, canonicalize, audit, multimedia-verify, and `v6 -> v7` upgrade-verify `DEB`, `RPM`, and `AppImage` (`v1.5.4` Release Candidate).
- [ ] Resolve residual `WebKitWebProcess` monotonic growth (`+94.75 MiB` / 30 min) and complete 120-min soak + unblocked live providers before promoting to `Stable`.

## 26 December follow-up · v1.5.4

- [x] Page history by timestamp and rowid. Exercise equal timestamps and unknown cursors.
- [x] Scale local speech timeout after admission, preserve cancellation and keep the online deadline.
- [x] Reject unsupported commercial claims and avoid treating a repository license as proof for every image.
- [x] Exercise Antigravity and OpenCode together on separate projects and verify second-turn codes.
- [x] Reproduce chat-only routing after plan confirmation and confirm five approved downloads after the fix.
- [x] Verify package startup and schema 6 migration with an uncheckpointed WAL marker.
- [ ] Complete the open production and memory gates in docs/verification/v1.5.4/master/README.md.
