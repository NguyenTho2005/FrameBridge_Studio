# Implementation plan

1. Inventory transports, stored profiles and prior release evidence. Capture a native baseline with an isolated profile.
2. Apply deadlines in the shared runner. Keep adapter connection bounds and existing broker time limits. Persist profile policy in an additive SQLite column, separate from transport capabilities.
3. Use the current profile wizard controls and translations for the deadline policy.
4. Verify runtime regression with a virtual clock and run the existing suites. Record the remaining master-spec gates in the release evidence.

5. Capture existing native UI and bundle size. Update the shared palette and presentation in place.
6. Exercise session persistence and transport faults with isolated data. Verify new native build before any replacement of release packages.
