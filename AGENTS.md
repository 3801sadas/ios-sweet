# Working on ios-sweet

- Read `NOTES.md` before starting; it contains the project goal, hardware facts,
  current blocker, local artifact locations and the next concrete action.
- The user switches agents frequently. Update the active handoff in `NOTES.md`
  after each milestone and before stopping. Record commits, CI run IDs, exact
  build/boot results and unfinished work. Distinguish observations from guesses.
- Commit completed changes. Use `gh` for GitHub Actions kernel builds and logs.
  Local single-file cross-compiles are useful before spending a CI run.
- Device bring-up uses temporary `fastboot boot` images. Preserve the Android
  installation and partition backups. The user approved (2026-10-15) using
  internal UFS for iOS and said Android may be deleted: the iOS root goes
  into the existing `userdata` partition (no GPT changes). Keep bootloaders,
  recovery, modem, persist and the backups intact, and confirm each
  destructive step with the user before running it.
- Keep device dumps, serial numbers and downloaded Apple artifacts out of git.

---

## BACH2 port (Huawei MediaPad M5 Lite 10, BAH2-W19, hi6250 / Kirin 659)

This fork (`3801sadas/ios-sweet`) is being adapted for **BACH2**. Read
`PLAN.md` first: it is the authoritative workflow (device facts, image format,
partition map, Phase A p30 boot route, p27 ring layout, recovery loop,
step-gated roadmap, risks and approvals).

Hard rules for this port:
- **Nothing is flashed, wiped, or changed on the device without an explicit
  user OK for that step.** A general "approved the plan" does not authorize
  flashing; show the exact command and image hash first.
- **Do not blindly copy PRA's p27 boot route.** M5 Lite is not latched into
  recovery (`enter_recovery=0`): normal boot loads p30 `kernel`. Phase A puts
  the XNU image in p30 via rooted `dd` or `fastboot flash kernel`; stock p27
  stays intact except for the ring tail (header LBA 794623, 4 MiB).
- **Never touch** bootloaders/fastboot/nvme/oeminfo/persist/splash/vbmeta
  (p41, p38)/patch/reserved partitions. p57 `userdata` is untouched until
  Step 3, after a verified full backup and a separate explicit wipe OK.
- **Recovery kernel always comes from p30.** With a custom p30 installed,
  TWRP/Android recovery is unreachable until stock p30 is restored via
  fastboot (`fastboot flash kernel stock_p30.img`). Prove the fastboot
  restore path and the TWRP candidate before relying on them.
- **Bootfail bookkeeping:** XNU never reports boot success. Back up and zero
  p48 `bootfail_info`, and keep `bootfailclear=1` in the cmdline so XNU clears
  its header each boot. After ~20 failed boots LK latches into recovery.
- **Never boot blind:** the cmdline must keep `pralog=1 praloglba=794623`
  and the other critical PRA-derived args (see PLAN.md). Build and flash
  tools hard-gate them.
- XNU window is **1 GiB at 0x88000000..0xC8000000**; framebuffer
  **0x5D000000**, 1200x1920, stride 4800. Never map reserved carveouts as
  general RAM (`0x31000000` GPU memory in particular).
- Keep build success, on-screen output and runtime behavior as separate
  claims; label VERIFIED (file:line/command) vs INFERRED vs UNKNOWN.

### Language and tooling rules
- **Rust first**: all new host, packaging, flashing, logging and on-device
  tooling is Rust (`tools/m5tool`, crates.io libraries first).
- Import/wrap `akshaynexus` crates and tools where useful: OneiOS
  `tools/oneios-tool/crates/*`, runtime crates, `op10tool`
  (`cargo install --git https://github.com/akshaynexus/iOSPlus10 op10tool`),
  `oneios-tool` (`cargo install --git https://github.com/akshaynexus/OneiOS
  oneios-tool`).
- **No Python in shipped or on-device code.** C/C++ is limited to XNU kernel
  C/C++ and the minimal proven bare-metal loader entry/jump glue where Rust
  cannot go; add Rust alternatives where practical.
- Do not commit vendor firmware/dumps, stock partition images, Apple
  artifacts, device serials, keys, backups, `refs/`, `cli.mjs` or
  `TRACKER_QUEUE.md`. Serials live in the environment or untracked `.env`.

## iOSOnAnd tracker

This port's per-phone status is on the iOSOnAnd tracker
(https://hackios.appaiproxy.com/device/huawei-mediapad-m5-lite-10), repo
`3801sadas/ios-sweet`, phone `huawei-mediapad-m5-lite-10`.
Follow the `iosonand-tracker` skill (`.claude/skills/iosonand-tracker/SKILL.md`;
latest at https://hackios.appaiproxy.com/SKILL.md):
- keep `cli.mjs` outside the repo (`~/.local/share/iosonand/cli.mjs`) and
  read/verify its sha256 before running;
- ask the user once how tracker updates and release posts should go (`auto`,
  `ask`, `off` in `~/.config/iosonand/agent-prefs.json`); saved preference for
  this repo/phone: updates `ask`, posts `ask` (asked 2026-12-17) — show the
  exact commands and details and run them only after a yes;
- always ask and show the file and caption before uploading any image or video
  (`--photo`, `media-upload`, `update` with files), even when updates are set
  to `auto`;
- never include personal data, vendor files or keys, and only claim what a log,
  capture or pushed doc shows.

## BACH2 working notes / handoff

- `PLAN.md` — full workflow and approved gates (keep current).
- `REFS.md` — reference repositories, commits and research sources.
- `NOTES.md` — original ios-sweet (SM7150) history; still useful for generic
  XNU/shim mechanics, but its device-specific `fastboot boot` workflow does
  not apply to this Huawei LK.
- Update this section or a dated `docs/bach2-*.md` handoff after each
  milestone with commits, CI run IDs, image sha256 and verified results.
