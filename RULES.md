# RULES.md — iOS-on-And BACH2 Port Constraints

## General Principles
- **Never flash/wipe/change the device without explicit per-step user OK.** Show the exact command + image hash first.
- **Never claim what a log/capture/pushed commit does not show.** Label claims as VERIFIED (file:line/command), INFERRED, or UNKNOWN.
- **Keep device dumps, serial numbers, Apple artifacts, backups, and refs/*.img/*.dtb/*.bin out of git.**

## CI / GitHub Actions
- **Do not push `main` touching `xnu/patches/**` or `.github/workflows/xnu.yml` without user permission.**
- CI builds are dispatched manually by the user; do not trigger CI without explicit OK.
- After pushing to `main`, the user runs `gh workflow run xnu.yml` — I await the run result before proceeding.

## BACH2-Specific Device Rules
- **p30** (LBA 901120, 440 MiB): Custom XNU image goes here via `dd` or `fastboot flash kernel`. p30 LBA 901120 = 440 MiB; flash `dd if=<img> of=/dev/block/mmcblk0 bs=1048576 seek=440 conv=notrunc`.
- **p48** (LBA 1998848, 2 MiB): Contains vendor `XIFB` structure, not a panic log.
- **p27 ring** (header LBA 794623, 4 MiB): Expects `PRALOG1`; empty if no panic log captured. Do not modify unless analyzing a hang.
- **p57**: Stock Android recovery partition — do not touch until Step 3 after explicit wipe OK and full backup.
- **Recovery kernel**: Always comes from p30. With a custom p30 installed, TWRP/Android recovery is unreachable until stock p30 is restored via `fastboot flash kernel stock_p30.img`.
- **Bootfail bookkeeping**: XNU never reports boot success. Keep `bootfailclear=1` in cmdline so XNU clears its header each boot. After ~20 failed boots, LK latches into recovery.
- **Critical cmdline args**: `pralog=1 praloglba=794623` must remain. Build and flash tools hard-gate these.

## Partition & Memory Layout
- **XNU window**: 1 GiB at `0x88000000..0xC8000000`.
- **Framebuffer**: `0x5D000000`, 1200x1920, stride 4800.
- **Never map reserved carveouts as general RAM** (e.g., GPU memory at `0x31000000`).
- **Hardware**: 8xA53 (MPIDR 0..3, 0x100..0x103), 1 GiB RAM `0x88000000-0xC8000000`, UART0 at `0xFDF02000` IRQ 74, GIC at `0xE82B1000/2000`, timer 1.92 MHz.

## Flashing & Verification
- **Show sha256 before every flash.** User must explicitly approve the exact command.
- **Readback verify** after every `dd` flash: `dd if=/dev/block/mmcblk0 bs=4096 skip=<offset> count=<n> | sha256sum`.
- **Stock p30 backup** always available: `C:\Users\Usernom\AppData\Local\Temp\bach2_backup\kernel.img` (sha `f0f66ec7...`). Restore via `fastboot flash kernel`.

## On-Device & Host Tooling
- **No Python in shipped or on-device code.** C/C++ is limited to XNU kernel C/C++ and the minimal bare-metal loader entry/jump glue.
- Host flashing/tools are Rust (`tools/m5tool`, crates.io libraries first). Python scripts are throwaway.
- OCR/analysis Python is throwaway host-only (in `Temp\opencode`), not committed.

## Handoff & Documentation
- Update `NOTES.md` or a dated `docs/bach2-*.md` after each milestone with commits, CI run IDs, image sha256 and verified results.
- Keep `cli.mjs` outside the repo (`~/.local/share/iosonand/cli.mjs`) and verify its sha256 before running.
- Ask the user once how tracker updates and release posts should go (`auto`, `ask`, `off` in `~/.config/iosonand/agent-prefs.json`).
- Always ask and show the file and caption before uploading any image or video (`--photo`, `media-upload`, `update` with files), even when updates are set to `auto`.
- Never include personal data, vendor files or keys in any output.