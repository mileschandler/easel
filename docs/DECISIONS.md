# Decisions

Log each decision as it is made: date, decision, why, who.

| Date | Decision | Why | By |
|---|---|---|---|
| 2026-12-06 | Start in Rust with the four-crate workspace from the handoff | Handoff recommends Rust; to be confirmed with Miles before M3 | Handoff |
| 2026-12-06 | Windows is the primary dev platform | Rex has no Windows client yet; build and test on Windows from M1 | Handoff |
| 2026-12-06 | Test Kitty graphics on Windows with WezTerm; defer Ghostty | Ghostty has no official Windows build; WSL setup not worth it for M0 | Miles |
| 2026-12-06 | Windows Terminal + Sixel is the Windows pixel path; half-blocks everywhere else on Windows | M0: ConPTY in WezTerm 20240203 drops Kitty and Sixel sequences | M0 spike |
| 2026-12-06 | WezTerm is not a requirement: no WezTerm checks in M0, no WezTerm adapter required in M5 (the spike's split code may stay) | Miles doesn't use it; on Windows it can't show images anyway (ConPTY) | Miles |
