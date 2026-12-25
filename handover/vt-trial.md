# Windows terminal engine trial

25 December 2026 · Windows x64 · Ryzen 5 5600G · Rust 1.100.1 · MSVC 2022 · release profile

Keep `alacritty_terminal` 0.26.0 in Burl. The `libghostty-vt` 1.1.0 prototype handled the PowerShell cases and accepted bytes faster. Converting each cell into Burl spans took more time, and saving the completed block held the grid for longer. Look at bulk row reads and dirty rows before considering a switch.

## Reproduce

Use PowerShell 7 on Windows x64 with stable Rust for MSVC, the Visual Studio C++ tools and Vim on PATH or in Git for Windows. From the repository root run

```powershell
pwsh -NoProfile -File crates/burl-term/src/trial/run.ps1
```

The [script](../crates/burl-term/src/trial/run.ps1) downloads the [official Windows package](https://lib.ghostty.org/vt/installing.html) to `target/vt-trial` on first use. The archive hash pinned in the script matched the [signed checksums](https://release.files.ghostty.org/libghostty-vt/1.1.0/SHA256SUMS). I verified the signature with the public key in the installation guide. The [upstream licence](https://github.com/ghostty-org/ghostty/blob/vt-1.1.0/LICENSE) is MIT. No third-party binaries are committed or bundled.

The script runs the existing [ConPTY cases](../crates/burl-term/tests/blocks.rs) on the usual engine first. It then builds an isolated test executable with `--cfg burl_vt_trial`, compares both engines in one process and runs the same ConPTY cases through the Ghostty adapter. Use `-SkipPty` for the in-process comparison alone. Normal Cargo builds need neither the archive nor a C compiler for this experiment.

## Checks

- Both engines passed 200 of 200 commands with exact command, folder, output and exit status under PowerShell 7. The test resizes during command 101 and includes a false end mark. Both passed masked input and Vim keyboard handoff.
- The [comparison suite](../crates/burl-term/src/trial/tests.rs) checks fragmented UTF-8, wide and combining cells, SGR colours and attributes, OSC 8 links, mouse, focus, paste and alternate-screen modes, scrolling, simple selection, progress overwrites and freezing. It sends nonce-sealed marks through the same recorder one byte at a time.
- The first ConPTY run stalled at startup. Routing cursor reports to the existing writer channel fixed it. The regression checks the exact reply after three printed characters and confirms an OSC 52 clipboard query gets no reply.
- The resize test starts with six rows at 18 columns and goes through 12, 24, 8 and 18 columns. At eight columns Alacritty moved two rows into history and Ghostty kept them visible. At the final width Alacritty had one historical row. Both saved the original two logical lines exactly.

## Measurements

Five rounds per engine with alternating order. Each round uses a new 120 × 36 grid, a 10,000-row history setting and about 16 MiB of repeated coloured build output in 16 KiB writes. The table shows medians. Frame time is the mean of 100 visible snapshots within each round. Freezing reads all retained rows once and trims trailing spaces and blank rows.

| Engine | Input (MiB/s) | Visible frame (µs) | Freeze (ms) | History rows retained |
|---|---:|---:|---:|---:|
| Alacritty | 57.91 | 84.07 | 31.52 | 10,000 |
| Ghostty adapter | 217.87 | 321.04 | 82.82 | 9,892 |

These timings include the respective adapters. Ghostty uses individual grid references through the [C bridge](../crates/burl-term/src/trial/bridge.c). Its scrollback is trimmed by pages. The measurements exclude PTY transport, GPUI painting and disk writes. They cannot predict keystroke latency or total application speed.

## Limits

The adapter is for these controlled tests only. It supports forward selection on one row, uses a fixed beam cursor shape, and has fixed buffers for 32 code points per cell and 512 bytes per link. Full selection, cursor styles, theme overrides, more device queries and platform packaging need work before a switch. The [research report](reference/research-report.md) suggested two days of real use before freezing an engine choice. That longer evaluation remains open. This trial made no release or default-engine change.
