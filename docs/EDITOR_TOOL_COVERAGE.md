# Editor tool coverage

The machine-readable audit maps all 206 requested operation names to the current native catalog or a coverage gap. Aliases describe capabilities of validated parameters and can map several requested operations to one tool. The JSON also includes the full native tool catalog and per-operation permission, schema, and evidence fields. [Operation inventory](verification/advanced-ai-editing/editor-tool-coverage.json)

| Count | Result |
| --- | ---: |
| Requested operations | 206 |
| Registered native tool entries | 96 |
| Entries with an active handler | 69 |
| Requested operations with an active AI route, including aliases | 73 |
| Requested operations with controlled evidence | 45 |
| Requested operations verified against a live agent or its follow-up | 4 |
| Identified GUI operations with no compatible AI route | 40 |
| Unsupported requests | 69 |
| Blocked provider-dependent requests | 24 |

These counts describe this audit's operation mapping. A working timeline mutation does not establish full preview and export coverage. GUI support is based on the implemented controls, with interactive verification tracked separately. Several existing catalog entries still use permissive object schemas. The keyframe, speed, mask, and effect instance operations received more specific input schemas.

The inventory generator reads `--nle-tools` from a native executable using isolated XDG directories. Current availability accounts for missing handlers and local FFmpeg analysis dependencies. The native render dialog remains the route for starting and cancelling export. The planned direct agent export, generic redo, LUT application, and several model-backed routes report unavailable.

The new controls write the same typed clip state read by the existing inspector, Canvas compositor, and exporter. Manual editing still uses timeline autosave in parts of the inspector. Unified manual/AI command validation and undo are unresolved.
