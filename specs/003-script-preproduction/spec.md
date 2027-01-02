# Script Studio pre-production

The v1.9.0 Master Prompt is the release acceptance contract. Build on the existing Script Studio, Agent Runtime, Media Manager and Audio Studio.

- Save the production brief and scene metadata with the existing document. Preserve old projects, scene IDs and storyboard cards. Reject stale writes.
- Use the selected FrameBridge agent for Script Studio proposals. Show the result before replacing user content. Keep renders and source edits outside this operation.
- Give scenes stable IDs and editable planning information. Store references to shared assets and measured audio. Keep text-based timings visibly estimated.
- Preserve explicit script snapshots in SQLite. Export a versioned manifest rooted in the current project and hand it to Video Studio for review.
- Use the existing FrameBridge design tokens, keyboard controls and language support. Keep releases below Stable until native live workflows, upgrade, soak and package checks are complete.
