# FrameBridge 1.5.4 stabilization

The attached master specification governs the release. The first acceptance slice is the agent runtime (§05–09, §33, §47). Existing profiles with the default 300-second value use Adaptive, and existing explicitly configured durations remain effective as Custom. Standard allows 30 minutes, Extended allows two hours, and Adaptive selects Extended for Generate/Edit and Standard for other turns. Unlimited leaves the inactivity watchdog and Stop intact. Active signals come from normalized agent events. Stderr and unstructured diagnostic logs do not reset inactivity. The runtime preserves partial output and the provider session identifier when a deadline expires.

Verify continuous progress past five minutes, a stalled connection, inactivity after progress, the absolute deadline, and user cancellation. Run the same paths on live OpenCode and Antigravity before counting the native acceptance cases as passed.

The remaining release slices cover asset discovery and insertion (§11–23), project and media lifecycle (§24–31), review and recovery (§09, §32), and native E2E, performance, packaging and upgrade (§34–61). Only the complete acceptance gate authorizes Stable and removal of previous package artifacts.

## 1.5.4 addenda
Use neutral chrome in both themes across all five workspaces. Keep primary actions lime, selections lavender and clips semantic. Empty preview layout must be independent of playback geometry. Preserve project-scoped provider identity across turns, checkpoint early, reconnect only before delivery is certain to have occurred, and surface interrupted output honestly. Never replay ambiguous writes.
