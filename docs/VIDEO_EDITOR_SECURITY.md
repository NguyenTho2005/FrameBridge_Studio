# Video Editor Security & Isolation Model

1. **No Arbitrary Shell Execution**: AI-generated editing plans are parsed as strict typed JSON transactions (`schema_version: "1.0"`). Free-form shell strings from model output are never executed.
2. **No Direct SQLite Access**: Agents never receive database paths or SQL write interfaces. Every mutation routes through validated `editor.*` tools or atomic transactions.
3. **Path Containment & Media Allowlist**: `NleMediaTransport` binds exclusively to `127.0.0.1:0` with a random UUID capability prefix, validates `Host` header, canonicalizes paths, allows only registered NLE asset paths + NLE cache/project directories, and rejects unauthorized paths (e.g. `/etc/passwd`) with HTTP `403`.
4. **FFmpeg Filter Path Escaping**: Paths passed to `ass=` / `lut3d=` escape backslashes, colons, quotes, brackets, commas, and semicolons.
5. **Permission Enforcement**:
   - `read_only`: rejects all timeline/project mutations.
   - `confirm_before_apply`: requires explicit user confirmation before any commit.
   - `allow_routine`: allows non-destructive edits while gating destructive operations (`delete_clip`, `ripple_delete`, `remove_track`, `export_video`) behind explicit confirmation.
   - `session_auto`: session-scoped automatic edits; external file deletions/overwrites/uploads still require approval.
6. **Plugin Sandbox**: `plugin.json` manifest v1 enforces allowed kinds, allowed permission names, relative entry paths (no `..` or absolute paths), symlink refusal, and zero automatic code execution.
7. **Secrets & Privacy**: Existing `SecretStore` (0600 permissions) is reused narrowly by Rust only; secrets are never injected into NLE prompts or returned over IPC. Cloud AI uploads and voice cloning are strictly opt-in.
8. **Pre-Release Source Protection**: Original source media files are never overwritten or deleted when editing, clearing caches, or deleting projects.
9. **Disposable Auto-Onboarding Isolation**: Step 4 (`read_project`) and Step 5 (`reversible_edit`) compatibility probes always execute inside a temporary `__nle_onboarding_test_<uuid>` project with a RAII drop guard that deletes both database rows and project directory on exit, failure, or timeout.
10. **Honest Compatibility & Zero Credential Exposure**: Onboarding never labels an unverified or unavailable integration as compatible. Auto-generated skills (`Minimal` / `Contextual` / `Full`) never include API keys, credentials, HyperFrames/RAEA skills, or arbitrary filesystem paths. `export_video` transactions always require explicit confirmation even under `allow_routine`.
