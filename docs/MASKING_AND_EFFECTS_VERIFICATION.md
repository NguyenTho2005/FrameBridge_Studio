# Masking and effects verification

| Operation | Result |
| --- | --- |
| Create ellipse, add rectangle, change only the first mask's feather and inversion, remove one mask | PASS on persisted state |
| Combined rectangle and ellipse alpha | PASS for three FFmpeg pixel locations. The exporter now multiplies each shape against the existing alpha. Canvas clips each shape in sequence, in transformed clip coordinates. |
| Invalid width and oversized path input | Invalid width is rejected. This mask tool rejects path editing. |
| Chroma control | Implemented in the transaction API for key color, tolerance, softness, spill and enablement. End-to-end foreground preservation is UNVERIFIED. |
| Effect intensity, stack order, enable/disable, removal | PASS on stable effect instances. |
| Every advertised effect and animated effects | UNVERIFIED. Catalog presence alone provides no evidence that a specific parameter changes both preview and exported output. |
| Feathered preview, polygon/Bézier render geometry, animated masks, track matte, tracking | Preview and export coverage is incomplete. Polygon/Bézier currently fall back to bounding geometry in the exporter. Feather is preview-limited. |

The tested mask overlay uses intersection for multiple active masks. Color grading, legacy transition fallbacks, and FFmpeg filter options are covered separately where evidence exists. [Operation-level inventory](verification/advanced-ai-editing/editor-tool-coverage.json)
