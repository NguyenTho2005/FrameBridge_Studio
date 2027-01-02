# Translucent surfaces for FrameBridge Studio

## User scenarios

- Switch among the five workspaces in either theme. The active tab is easy to find, and its highlight follows the selected tab.
- Open a menu, dialog, or AI chat while working. Text stays legible, with soft transitions and a subtle translucent tint.
- Edit the timeline, play the preview, or change motion preferences. Timeline markers, footage colors, playback controls and existing preferences behave as before.

## Requirements

- Use the supplied Cream, Lavender, Lime, Pink and Ink palette for workspace surfaces and accents. Preserve separate semantic colors for clip types and status.
- Preserve ink outlines, rounded panels and offset shadows. Limit blur to small navigation and floating controls. Keep the timeline, media preview and text inputs opaque.
- Use CSS for visual transitions. Measure tab position only when selection or layout changes. Respect both the application's motion settings and the system's reduced-motion preference.
- Keep project state, persistence, transport, keyboard actions, engines, jobs and Tauri IPC unchanged.

## Verification

- Build and run frontend tests. Confirm the diff is limited to presentation and this specification.
- Capture the actual desktop app in Light and Dark. Check all workspaces, a compact window, menu and dialog placement, and tab motion with motion on and off.
- Verify a fixture video still plays and its controls remain reachable.
