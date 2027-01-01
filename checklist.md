# BACH2 Bring-up Checklist — things to look out for

Purpose: prevent errors/problems during Phase A (kernel-only boot from p30, early console to fbcon). Use this before every build, flash, and boot test. Mark each item before proceeding.

Device state (as of last audit): stock p30/Android, Magisk root active, bootloader unlocked, serial `J5JNU18917103668`, `enter_recovery=0` (normal power-on loads p30).

---

## 1. Before any device state change (flash / wipe / reboot)

- [ ] Battery ≥ 25% (last seen 75%); USB connected; screen awake.
- [ ] `adb get-state` returns `device`; `su -c id` returns uid 0 (Magisk root).
- [ ] Full partition backups exist with sha256 in `backups/<date>/manifest.json` (gitignored, never committed):
  - p20 misc, p27 erecovery_kernel, p30 kernel, p31 ramdisk, p32 recovery_ramdisk, p34 dts, p35 dto, p41 vbmeta, p48 bootfail_info, p49 rrecord (+ GPT copy).
  - NOTE: the earlier pull to `C:\Users\Usernom\AppData\Local\Temp\bach2_backup/` was cleaned by Temp — re-run `m5tool phone backup` before the next device-state change; partition geometry facts (p30 LBA 901120, p27 LBA 753664, p48 LBA 1998848) are still recorded in NOTES.md.
- [ ] Stock p30 dump verified (sha256 recorded) so you can restore if custom p30 hangs.
- [ ] p48 `bootfail_info` zeroed after backup (`dd if=/dev/zero bs=4096 count=512`, readback all-zero, sha256 recorded). XNU clears p48 header each boot; a full counter latches LK to p27 (~20 failed boots).
- [ ] Fastboot restore path proven: `fastboot flash kernel stock_p30.img` → reboot Android → confirm boot + p30 sha256 equals stock. Do this **before** the first custom p30 flash.
- [ ] TWRP candidate check before Step 3: stock p30 + TWRP on p32 → boot recovery → confirm TWRP UI + `adb shell`; restore stock p32 if unusable.
- [ ] Never flash/write: bootloader, fastboot, nvme, oeminfo, persist, splash, patch, reserved, preload partitions. Only p30 (Phase A), p27 tail ring, p32 (after backup, Step 3 gate), p57 (after backup + explicit wipe approval, Step 3).
- [ ] `fastboot boot` / `fastboot flash boot` / `fastboot flash ramdisk` are **not** used on BACH2. Only `fastboot flash kernel` (p30) or rooted `dd`.

---

## 2. Image build & verify (m5tool)

- [ ] `cargo build --release` in `tools/m5tool/` passes (warnings OK; `cargo test` has a pre-existing stale payload.rs failure — ignore).
- [ ] `m5tool image verify IMG --partition p30` passes ALL gates:
  - `ANDROID!` boot image v0, page 2048, `kernel_addr=0x480000`, `ramdisk_size=second_size=0` (no attached ramdisk).
  - gzip → flat arm64 Image (`ARMd` at +56, `text_offset=0x80000`, flags LE + 4K).
  - `SWEETXNU` v1 payload at image offset `0x80000` (physical `0x500000`), `phys_base=0x88000000`, `mem_size=0x40000000` (1 GiB).
  - ADT: root `device-tree`, compatible `hisilicon,hi6250`, `/chosen` dram-base/size match payload, `/bach2-fbcon` `0x5D000000` 1200×1920 stride 4800, 8 CPU nodes.
  - **cmdline contains every critical arg** (hard-gate, rejects missing): `debug=0xc serial=3 -enable_kprintf_spam cpus=4 rd=sdhcroot0 emmcroot=userdata emmcprobe=1 emmcwrite=1 rootrw=1 emmcstats=1 pralog=1 praloglba=794623 wdt=-1 wdt_test=no_user_checkin bootfailclear=1`.
  - Rejects `cpus=8` and `emmcmulti=1`.
  - Size ≤ 25,165,824 B (24 MiB) for p30; ≤ 20,971,008 B for p27 (ring tail starts at p27 byte 20,971,008).
- [ ] `debug=0xc serial=3 -enable_kprintf_spam` all present — DEVELOPMENT build mutes `kprintf()` without all three:
  - `debug=0xc` sets `DB_KPRT` (0x8) → `disable_serial_output=false`.
  - `serial=3` = SERIALMODE_OUTPUT|INPUT → `console_is_serial()` true → `gc_enable(FALSE)` cannot set `disableConsoleOutput`.
  - `-enable_kprintf_spam` → `disable_kprintf_output=false` (PE state is DEVELOPMENT).
- [ ] `m5tool image build` prints sha256; record it. Verify embedded cmdline ≤ 512 bytes before flashing (current cmdline is 461 bytes — OK, but check after edits).
- [ ] Do **not** use stale `shim/bach2/outxnu/bach2-xnu.img` (old `debug=0x8 serial=0...`, 10,240 bytes) — it's a test artifact only.

---

## 3. Flashing p30 (explicit user OK required first; show command + sha256)

- [ ] p30 start LBA = 901120 (= 440 MiB exactly).
- [ ] Route A (preferred for test cycles, allows immediate readback): rooted `dd`
  ```
  su -c "dd if=IMAGE.img of=/dev/block/mmcblk0 bs=1048576 seek=440 conv=notrunc"
  su -c "dd if=/dev/block/mmcblk0 of=/tmp/readback.img bs=4096 skip=112640 count=1479"
  # compare sha256 of readback vs image
  ```
- [ ] Route B (guaranteed restore path): `fastboot flash kernel IMAGE.img`
- [ ] Readback sha256 matches image sha256 **before** reboot. Mismatch → no reboot, restore stock p30.
- [ ] p48 re-zeroed just before flashing custom kernel.
- [ ] Reboot only after `--reboot`/confirm.
- [ ] If custom p30 hangs before XNU: force fastboot (Vol- + Power), `fastboot flash kernel stock_p30.img`, reboot Android or Vol+ to TWRP.
- [ ] After ~20 failed boots LK latches `enter_recovery=1` → loads p27 (still stock eRecovery). Restore stock p30 before reaching the latch.

---

## 4. CI / kernel build (hosted macOS runners were capacity-starved Dec 29–31 2026 — retry daily; Jan 1 run succeeded)

- [x] CI run triggered on push to `main` touching `xnu/patches/**` or `.github/workflows/xnu.yml` (needs explicit user OK). Push `e4dea59` landed as run **52526311929** → **failed runner acquisition only** ("job was not acquired by Runner of type hosted"), no build steps.
- [x] Failed dispatch runs (all runner acquisition only, 15m timeout): `52461988968`, `52537495204`, `52542581615` (macos-26), `52542785554` (macos-15-intel), `52649444462`, `52665565624`, `52717103045`, `52755786164`, `52887572889`. Not code failures.
- [x] If a push run stalls, dispatch manually: `gh workflow run xnu.yml -R 3801sadas/ios-sweet`. Green dispatch: **`53095735642`** (defaults macos-15 / xnu 13.5 / DEVELOPMENT / BACH2, build 8m16s, success).
- [x] Only valid built artifact: run **`53095735642`** `kernel.development.bach2` sha256 `9a5bef3239b9aa22981dd613f647953dd4e813caa930900cd2d109beccf1d1bc` (matches SHA256SUMS) — contains 0225, 0226 and 0227. Older artifact `52331564936` lacks the fixes; do not use.
- [x] After green CI: download `kernel.development.bach2` + `SHA256SUMS`, verify sha256 matches, inspect symtab/disassembly for:
  - 0225 pmap low-VA reservation fix (`max(default, (1+fb_blocks)*ARM_TT_L2_SIZE)`, 12 MB BACH2/PRA) — verified: `_a5_active` MISSING, `_a5_disabled`/`_a5_started`/`_a5_fb` present.
  - 0226 `fbcon_initialized` guard in `fbcon_init()` (`pexpert/arm/pe_serial.c`) — verified: `_fbcon_init.fbcon_initialized` @`0xfffffff008886890`.
  - 0227 assertf diagnostic — verified: composed format `%s:%d Assertion failed: %s : size=%llu kmflag=%d tag=%u caller=%p` @`0xfffffff0070862a5`, `align==0` branch in `dt_kmem_alloc_aligned_tag` calls `_panic` with `dtrace_glue.c` + `align != 0` strings.
- [ ] Local compile not possible (`clang`/`gcc` missing on host); only CI compiles XNU.

---

## 5. Early console debugging — what to expect & what it means

Screen shows loader text + XNU markers ("A5 XNU STAGE 1..20", two-digit stages). If silent, check in order:

- [ ] **Cmdline missing `debug=0xc serial=3 -enable_kprintf_spam`** → `kprintf()` muted (DEVELOPMENT). Fix: rebuild image with all three; `m5tool image verify` now hard-gates them.
- [ ] **`serial=3` absent or output bit clear** → `cons_ops_index` stays VC (video console), `gc_enable(FALSE)` at `startup.c:709` sets `disableConsoleOutput=TRUE`. Fix: ensure `serial=3` in cmdline.
- [ ] **Duplicate `fbcon_init()` clear wiped stage 19 / first kprintf line** → fixed by 0226 (`fbcon_initialized` guard). Verify artifact contains the guard.
- [ ] **`_a5_active` BSS-zero trap** (historical, fixed by loader zeroing audit) → `sweet_early_mark`/`putc`/`panic` return immediately. Verify loader does NOT zero early-console state incorrectly.
- [ ] **Second fb mapping at `PE_create_console()`** (~0x8CA000 via `ml_io_map_unmappable(0x5D000000)`, total early fb mappings 17,578,752 B) — inside 52 MB bootstrap io_map range, harmless, does not clear/draw.
- [ ] **`vcattach()` replay path skipped** (`gc_graphics_boot==TRUE`); `vc_progress` NULL without `-progress` — harmless.
- [ ] **`SweetFramebuffer::start()` does not clear FB** — early fbcon output unaffected; `sweet_console_muted` only after first userland swap.

Stage marker meanings (verify against `sweet_early.c` stages 1–20):
- Stages 1–7: early MMU/relocate setup.
- Stage 8: draw via low alias before relocate.
- Stage 9: draw via new high alias under new TTBR1.
- Stage 10+: high alias; `serial_init()` stage 16, `PE_init_kprintf()` inside STARTUP_SUB_KPRINTF.
- Stage 19: `kprintf("kprintf initialized\n")` via `PE_kputc=serial_putc_crlf`.
- Stage 20: `sweet_early_disable()` if `serial_exists`.

Last visible stage = hang point; add more A5 checkpoints or investigate `arm_vm_init` next.

---

## 6. Logs & ring

- [ ] Persistent 4 MiB PRALOG1 ring at tail of p27: header LBA 794623, data LBA 794624..802815. Offset inside p27 = `(794623 - 753664) * 512 = 20,971,008` bytes.
- [ ] `cmdline` needs `pralog=1 praloglba=794623` — without it there is no ring and every boot's evidence is lost.
- [ ] Pull: `m5tool boot-log pull --out ring.bin` (rooted Android via su, or TWRP with `--no-su`).
- [ ] Decode: `m5tool boot-log decode --file ring.bin --out ring.txt` — prints boot marks, exec/crash counts, newest text.
- [ ] Ring is empty until XNU reaches pralog flush; empty ring after a boot means XNU didn't get that far.
- [ ] p27 ring never overlaps stock p27 image or any Phase B image ≤ 20.0 MiB.

---

## 7. Common failure modes & fixes

| Symptom | Likely cause | Fix |
|---|---|---|
| CI run queued forever / cancelled 15 min | No macOS-15 runner | Wait for runner; or `gh workflow run xnu.yml` to re-dispatch. Not a code failure. |
| `m5tool image verify` fails "critical arg missing" | Cmdline lacks `debug=0xc`/`serial=3`/`-enable_kprintf_spam` | Add all three to `--cmdline`; re-build; re-verify. |
| Image > 24 MiB | Kernel + ADT + payload too large | Trim kernel config, or confirm p30 gate is 24 MiB (25,165,824 B). |
| Screen shows loader but no XNU markers | `serial=3` missing or `debug` not 0xc | Rebuild image with correct cmdline; re-flash p30. |
| Stage 19/first kprintf line wiped | Duplicate `fbcon_init()` clear | Confirmed fixed by 0226; verify artifact contains `fbcon_initialized`. |
| Boot hangs after stage mark | Last visible stage = hang point | Note the stage; add more A5 checkpoints or investigate `arm_vm_init`/pmap next. |
| Early console shows `dtrace_glue.c:672 Assertion failed: align != 0` before any `A5 XNU STAGE` marker | Unknown caller passing `align=0` into `dt_kmem_alloc_aligned_tag` (static disassembly: all 3 direct callers pass `align=8`) | 0227 assertf prints `size=… kmflag=… tag=… caller=0x…` next boot; map the caller address to a kernel symbol via symtab. |
| Custom p30 hangs, Android won't boot | p30 is custom, not stock | Force fastboot (Vol- + Power), `fastboot flash kernel stock_p30.img`, reboot. |
| ~20 failed boots | LK latches `enter_recovery=1` → p27 | Restore stock p30 before latch; p27 still stock eRecovery = recoverable. |
| p48 counter full | Boot-failure header not zeroed | Zero p48 after backup before each test; XNU clears header each boot (`bootfailclear=1`). |
| `cargo test` fails | Pre-existing stale `payload.rs` test | Ignore; `cargo build --release` passes. |

---

## 8. Approval gates (never skip)

- [ ] Push to `main` touching `xnu/patches/**` or `.github/workflows/xnu.yml` → explicit user OK first.
- [ ] Dispatch/rerun CI (`gh workflow run xnu.yml`) → explicit user OK first.
- [ ] Any flash/write/wipe to device → explicit user OK, exact command + image sha256 shown first.
- [ ] Step 3 (p57 wipe / iOS root) → full p57 backup + explicit wipe approval first; TWRP gate passed.
- [ ] Device serials, backups, `*.img`, `*.dtb`, `*.bin` dumps, Apple artifacts → **never committed to git**.

---

## 9. Repo state (reference)

- `origin/main` = local `main` = `1cee433` (docs) over `e4dea59` (0227 assertf diagnostic) over `b89a7a3`/`135567b` docs over `ccf788a` (checklist) over `6816bf1` (README docs) / `9018987` (0226) / `7b6ab6b` (console args) / `5562b06` (0225 pmap fix).
- Working tree clean after push.
- Green CI run: **`53095735642`** (workflow_dispatch on `main`=`e4dea59`, macos-15, build 8m16s, conclusion success). Push-triggered run `52526311929` failed runner acquisition only.
- Valid artifact: run `53095735642` `kernel.development.bach2` sha256 `9a5bef3239b9aa22981dd613f647953dd4e813caa930900cd2d109beccf1d1bc` — contains 0225 (`_a5_active` gone, `_a5_disabled/_started/_fb` present), 0226 (`_fbcon_init.fbcon_initialized` @`0xfffffff008886890`), 0227 assertf diagnostic (composed format `%s:%d Assertion failed: %s : size=%llu kmflag=%d tag=%u caller=%p` @`0xfffffff0070862a5`; `align==0` branch calls `_panic`).
- Boot image from that kernel: `xnu/out/bach2-xnu-boot.img` sha256 `80f5650e507ffcc0cd2b4d5c5aa965c1b3279a673587d8e11aeb147f1a4c649e` (6,057,984 B), `m5tool image verify --partition p30` PASS.
- Device: stock p30/Android (custom p30 panic restored), Magisk root active.
