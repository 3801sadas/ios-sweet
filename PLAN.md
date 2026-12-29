# iOS 16 on the Huawei MediaPad M5 Lite 10 (BAH2-W19, hi6250) — full port workflow

Status: **Commit 0 done** (`dc982e8`, m5tool bootstrap + docs) on `3801sadas/ios-sweet@main`. Step 1 (kernel baseline / BACH2 target / image pipeline / debug) is in progress on the host. **Nothing has been flashed, wiped or written to the device** (only read-only adb preflight and ring pull); no tracker writes yet.
Scope: boot the iPhone X iOS 16.7.16 (20H392) userland on the **HUAWEI MediaPad M5 Lite 10, BAH2-W19**, board **BACH2 / hi6250**, Kirin 659, using the `ios-sweet` fork `3801sadas/ios-sweet` and the proven `Kamion008/ios-pra` (PRA-LX1) techniques.

---

## 1. Target device — verified facts

| Item | Value | Evidence |
|---|---|---|
| Device / board | HUAWEI MediaPad M5 Lite 10, **BAH2-W19**; board codename **BACH2**; SoC `hisilicon,hi6250` (Kirin 659) | live `ro.*`, live FDT, vendor DT dir `.../hi6250/lcdkit/bach2/` |
| CPU | 8× Cortex-A53 (`CPU part 0xd03`), 4+4 clusters: cpu0–3 max **1.709 GHz**, cpu4–7 max **2.362 GHz**; arch timer **1.92 MHz** | `/proc/cpuinfo`, cpufreq sysfs, live FDT `cpu-map` |
| RAM | 4 GB: `0x00400000..0x80000000`, `0x80000000..0xE0000000`, `0x100000000..0x120000000` (4092 MiB); 32 KiB hole at `0x87B00000` | live FDT `memory@0`, `ddr-training2@0x87B00000` |
| GPU | **Mali-T830 MP2** (Midgard v5, `arm,malit6xx`), MMIO `0xE8970000` +0x4000, IRQ 258/259/260 | live FDT `mali@E8970000` |
| LPM3 / GPU power | HiIPCV230 mailbox `ipc@e896b000` (`0xE896B000`, 0x1000, 21 mailboxes), `lpm3-board-type = 1` — **same IP/address as PRA** | live FDT |
| Display | 10.1" **1200×1920** (`0x4b0×0x780`) BOE/INX `NT51021H` video panel (`boe_nt51021h_10p1_1200p_video`), `lcd-bl-ic-name = hw_lp8556`, backlight `hw_lp8556` at I2C bus 2 addr `0x2c`; DSS `0xE8600000`; framebuffer carveout **`0x5D000000` + 0x3000000** | live FDT + `/sys/bus/i2c/devices/2-002c` |
| Storage | eMMC 64 GB, Arasan SDHCI `0xFF390000` +0x10000, IRQ 137 (0x89) | live FDT `sdhci@FF390000` |
| Touch | **Elan KTF `ekth5512c`**, project `BACH70020`, via Huawei `ts_kit`; `ts_kit/touchscreen@10`, adapter on `FFD73000` (Linux i2c-0), main client `0-0070 name=huawei,ts_kit`. **NOT CYTT21403** | live FDT `ts_kit`, live i2c sysfs, vendor `drivers/devkit/tpkit/3_0/panel/elan/` |
| Power / PMIC | HI6555 PMIC at `0xFFF34000`, power key `ponkey@b1` (`hisi_on`); charger HI6523 at i2c-2 `0x6b` | live FDT + live input devices |
| Audio | Hi6402 codec controller `0xE82B9000`; smartPA TAS2560 on `FDF0C000` (i2c-1) addrs `0x4C–0x4F` | live FDT |
| USB | HiSilicon USB OTG `0xFF100000` +0x40000, IRQ 159 (0x9f); USB2 PHY `0xFE000000` | live FDT `usb@fe000000/hisi_usb@ff100000` |
| Connectivity | Hi1102 Wi-Fi/BT over SDIO (`mmc2:0001:1`) | live dmesg/FDT |
| GIC / UART | GICv2 dist `0xE82B1000`, CPU `0xE82B2000`; PL011 UART0 `0xFDF02000` IRQ 74 (`serial0`) | live FDT |
| Current OS | Android 10 PHH Treble GSI over EMUI 8.0 vendor (`213(OCEC636)`), stock kernel 4.4.23+, **Magisk root active** (`su` uid 0), bootloader unlocked (`flash.locked=0`, ORANGE) | live shell |

Reserved memory below/around the XNU window (live FDT): `graphic 0x31000000 +0x1A40000`; `logo-buffer 0x5D000000 +0x3000000`; `hisicma 0x48000000 +0x10000000`; `ddr-training2@0x87B00000 +0x8000`; `lpmx-core@0x34900000`; `bl31-s@0x35E00000`; `secureos-s@0x36200000`; `sensorhub-s@0x36000000`; `cma_align2M 0x5C000000 +0x1000000`; `bbox-mem 0x34000000`; `pstore-mem 0x34800000`; `fka-mem 0x34A00000`; `isp-boot@34B00000`; `hifi-*` at `0x34F00000/0x35300000/0x35400000`.
**`0x88000000..0xC8000000` (1 GiB) is free on M5 Lite**, exactly like PRA's chosen window (the only nearby hole, `0x87B00000`, is below it).

The M5 Lite image/board is a twin of PRA's: same `hi6250`, same GIC, eMMC, GPU, framebuffer base, LPM3 mailbox, and the same 24 MiB `erecovery_kernel` at LBA 753664. Differences that matter: 4 GB RAM (adds a high 512 MiB bank at `0x100000000`), 8 cores, 1200×1920 panel, **Elan** touch (not CYTT), Hi6402 audio, Hi1102 SDIO Wi-Fi, and the current boot state is **normal (`enter_recovery=0`), not latched into recovery**.

---

## 2. What `Kamion008/ios-pra` proved (and what we must not repeat)

### 2.1 PRA boot chain — the single most important lesson

- PRA's XNU runs from **p27 `erecovery_kernel`**, not p30. That only works because the phone is latched: LK sets `enter_recovery=1` by itself and loads **p27**, never reaching p30. When p27 held a log instead of a boot image → `Error! Func NO: 11 (recovery image) Error NO: 2 (load failed)`.
- **M5 Lite is NOT latched today** (`enter_recovery=0`; live `/proc/cmdline` `androidboot.mode=normal`, `last_bootup_keypoint=32`). A plain power-on loads **p30 `kernel`**, not p27. Therefore we must not assume PRA's p27 route works on day 1.
- Blame for PRA's "ERROR MODE" was a **boot-failure counter in p48 `bootfail_info`** (2 MiB, LBA 1998848, header `XIFB`):
  - header sector: `XIFB`, `u32 max records = 0x14 (20)`, `u32 index = 8` (M5 live; stock dump `7`), `u32 slot size = 0x1000`;
  - records are in slots 1..20 (each 4096 B, starting with a timestamp); the M5 Lite ring is full of historical records (last timestamps 2026-12-16/17) but recent boots were **successful**, so `enter_recovery=0`.
  - XNU never reports boot success. After ~20 failed XNU boots LK latches `enter_recovery=1` and switches to p27. Zeroing p48's header (or the whole 2 MiB) is Huawei's standard bootloop reset; PRA proved it from TWRP. PRA also discovered the latch can survive p48 zeroing once already latched (state unknown, maybe rrecord/oeminfo), so **do not rely on clearing to unlatch**; only rely on it to prevent reaching the latch.
- The recovery kernel comes from **p30** (`kernel`), always. `recovery_ramdisk` (p32) is ramdisk-only (stock `kernel_size=0`), so TWRP/stock recovery only boots while **stock p30** is installed. With our custom loader in p30, Vol+ recovery boots our loader, not TWRP.
- `fastboot boot` is blocked on PRA; `fastboot flash kernel` (p30) is allowed and was used. Restoring the stock p30 dump restored TWRP/Android every time. Fastboot allowlist strings in the M5 Lite stock `fastboot.img` include `flash:kernel`, `flash:ramdisk`, `flash:recovery_ramdisk`, `flash:vbmeta`, `flash:recovery_vbmeta` — **no** `flash:erecovery_kernel`; p27 is written by `dd` from root/TWRP only.
- PRA's early mistake: loader selected its Linux branch whenever an initrd was attached; ordinary Android boots also attach an initrd → wrong branch. Fix was requiring the exact token `enter_recovery=1`, and later PRA abandoned p30. **For BACH2 we remove the Linux branch entirely** (we don't need PRA's staged-Linux experiment): the loader always boots the embedded XNU payload, regardless of initrd or recovery token.
- PRA's other mistake: putting the 4 MiB ring at the *start* of p27 destroyed the boot image. The final layout is at the **tail** of p27 (LBA 794623), so image and ring coexist.

### 2.2 PRA image format (what "the image" is)

1. **Flat arm64 Image** (`ARMd` magic at +0x38, `text_offset=0x80000`, `image_size`, flags `0x0a`):
   - EL1 loader linked at `0x480000` (PRA `shim/pra`: `start.S`, framebuffer console, `boot_main.c`, `xnu_jump.S`; no Cache/MMU enabled, x0 = LK's live DTB);
   - loader padded to `__payload_start = 0x500000`, then the **SWEETXNU v1 payload** appended (magic `SWEETXNU`, nsegs, virt_base, entry_va, ADT offset/size, phys_base, mem_size, cmdline[608], segment table).
2. **gzip(Image)** placed at offset **0x800** after an **Android boot image v0** header (`ANDROID!`, page 2048).
3. M5 Lite stock p30 header values to use: `page_size=2048`, `kernel_addr=0x480000`, `ramdisk_addr=0x08000000`, `second_addr=0x01300000`, `tags_addr=0x07e00000`, `os_version=0x10000137`, `header_version=0`, `kernel_size=len(gz)`, `ramdisk_size=second_size=dt_size=0`, cmdline our XNU cmdline. (PRA reused its stock 2 KiB header and changed only sizes/cmdline; boot v0 `id` is not verified by Huawei LK in unlocked state. Optionally reflash stock header as template, never commit vendor dumps.)
4. Loader copies payload segments into the XNU window at `phys_base`, places ADT and `boot_args` above the kernel, fills `Video`:
   - **BACH2 loader constants:** `RAM_BASE=0x88000000`, `RAM_END=0xE0000000`, `FB_BASE=0x5D000000`, `FB_WIDTH=1200`, `FB_HEIGHT=1920`, `FB_STRIDE_PX=1200`, depth 32, `v_display=1`.
   - Payload magic/format unchanged from PRA (`mkpayload.py` v1) so the proven loader flow carries over.
5. **ADT** (from PRA `tools/mkadt_pra.py`, ported to Rust in `m5tool`):
   - compatible `hisilicon,hi6250` + `AppleARM`; chosen `dram-base=0x88000000`, **`dram-size=0x40000000` (1 GiB first — PRA's 1408 MiB panicked in early VM init; 1024 MiB is proven)**;
   - 8 CPU nodes: cpu0–3 A53 1.709 GHz (MPIDR 0..3), cpu4–7 A53 2.362 GHz (MPIDR 0x100..0x103), timebase 1.92 MHz;
   - GIC dist `0xE82B1000`, CPU `0xE82B2000`; UART0 `0xFDF02000` IRQ 74;
   - `bach2-fbcon` node at `0x5D000000`, 1200×1920×4, stride 4800; `bach2-emmc` at `0xFF390000` size 0x10000 IRQ 137; `bach2-gpu` at `0xE8970000`+0x4000 IRQs 258/259/260; `bach2-gpu-mem` `0x31000000`+0x1A40000; touch node at I2C `0xFFD73000` (Elan, filled in Step 4);
   - unique chip-id / target name (e.g. `BACH2`, `chip-id 0x8015`), `display-scale 3` initially, security/crypto props copied from PRA.
6. **Size gates:** p30 image ≤ **25,165,824 B (24 MiB)**; p27 image (if used later) ≤ **20,971,008 B** so it never touches the ring.

### 2.3 PRA proven cmdline — do not "simplify" it

```
debug=0xc serial=3 cpus=4 keepsyms=1 rd=sdhcroot0 emmcroot=userdata emmcprobe=1
emmcwrite=1 rootrw=1 unentitled_ios_sim_launch=1 launchd_unsecure_cache=1
ignition_level=1 wdt_test=no_user_checkin wdt=-1 emmcstats=1 pralog=1
praloglba=794623 sweetfb_noconsole=1 a5fb_noconsole=1 a5fb_keep_on=1
sweetfb_hz=1 sweetsample=Setup
praexecskip=locationd,WirelessRadioManagerd,fairplayd.H2,bluetoothd,nanotimekitcompaniond,CommCenter
-enable_kprintf_spam
```

Add for BACH2: `bootfailclear=1` (XNU clears p48 header early every boot). Keep `sweetfb_*`/`a5fb_*` names because the shared XNU code reads them. Why each gate exists on PRA:
- `debug=0xc` + `serial=3` + `-enable_kprintf_spam`: the CI build is DEVELOPMENT, where `kprintf()` is muted by default. `debug=0xc` sets `DB_KPRT` (clears `disable_serial_output`), `serial=3` enables output+input serial console (`SERIALMODE_OUTPUT|SERIALMODE_INPUT`, keeps `console_is_serial()` true so `gc_enable(FALSE)` cannot set `disableConsoleOutput`), and `-enable_kprintf_spam` clears `disable_kprintf_output` (`pexpert/arm/pe_kprintf.c`). Without all three the early console stays silent.
- `cpus=4`: `cpus=1` hangs SMP boot; `cpus=8` panics on `pset0.sched_lock` (PRA has diagnostic patch 0204). Start 4 cores; revisit 8 cores after UI works.
- `wdt=-1 wdt_test=no_user_checkin`: without it the hardware watchdog reboots the panic off-screen.
- `pralog=1 praloglba=794623`: without it there is no ring and every boot's evidence is lost.
- `rd=sdhcroot0 emmcroot=userdata emmcprobe=1 emmcwrite=1 rootrw=1 emmcstats=1`: root device and eMMC driver behavior tuned on PRA (per-sector CMD17 default; do NOT set `emmcmulti=1`, it is an experimental CMD23 opt-in that caused floods).
- `unentitled_ios_sim_launch=1 launchd_unsecure_cache=1 ignition_level=1 ...`: launchd code-signing/unsealed-root path.
- `praexecskip=...`: skip daemons that hang early bring-up until their hardware works. Batch: the build tool **hard-gates** the critical args (like `pra_package.sh` / `pra_flash_skip.sh`) and refuses to flash an image missing them.

First BACH2 image is deliberately a **bring-up image without a root filesystem**: it must reach XNU, print loader + early-kernel progress to fbcon, flush the ring, and stop at "no root". The iOS UI only comes after Step 3 creates the HFS+ root in p57.

---

## 3. BACH2 boot & partition workflow (what gets flashed, when, how)

### 3.1 Partition roles

| Partition | LBA / sectors | Size | Role in this project |
|---|---|---|---|
| p20 `misc` | 507904 / 4096 | 2 MiB | live first bytes `bootonce-bootloader` (residue). Back up, do not touch in Phase A. Potential later test for `boot-erecovery` trigger only after backup. |
| p27 `erecovery_kernel` | 753664 / 49152 | 24 MiB | stock eRecovery kernel stays in place in Phase A. **Tail LBA 794623..802815 (8193 sectors = 1 header + 4 MiB ring) is our console ring from image #1.** Stock kernel (~10.5 MiB) ends far before the ring (ring starts at byte 20,971,008). Optional Phase B: XNU image at start, still ≤20.0 MiB. |
| p30 `kernel` | 901120 / 49152 | 24 MiB | **Phase A primary XNU boot target.** 24 MiB; holds boot.img v0. |
| p31 `ramdisk` | 950272 / 32768 | 16 MiB | stock Android ramdisk; keep untouched (loader ignores initrd). |
| p32 `recovery_ramdisk` | 983040 / 65536 | 32 MiB | stock recovery; only at Step 3 gate replace/verify with TWRP (`twrp.img` candidate, hi6250 ramdisk-only) after backup, so recovery works once Android userdata is gone. |
| p34 `dts`, p35 `dto` | 1081344 / 1142784 | 28 MiB / 4 MiB | read-only reference for panel/DT; do not flash. |
| p41 `vbmeta` | 1384448 / 8192 | 4 MiB | leave untouched; unlocked ORANGE state skips verification. AVB footer warnings on p30 flash are expected. |
| p38 `erecovery_vbmeta` | 1345536 / 2048 | 1 MiB | leave untouched. |
| p48 `bootfail_info` | 1998848 / 4096 | 2 MiB | back up, then zero before custom tests; XNU clears header each boot (`bootfailclear=1`). |
| p49 `rrecord` | 2002944 / 32768 | 16 MiB | live contents zero; back up; leave. |
| p57 `userdata` | 12320768 / 109821952 | 52 GiB f2fs | **untouched until Step 3**; then full raw backup to host, explicit wipe approval, HFS+ iOS root. |
| p4/p5/p7/p8/p16/p19/p47/p50/p51… | — | — | bootloader / fastboot / nvme / oeminfo / persist / splash / patch / reserved / preload: **never touch**. p51 is not used (PRA staged-Linux path removed). |

### 3.2 Route selection

**Phase A (default, safest, starts immediately): XNU in p30.**
- Flash p30 only, via one of two equivalent channels:
  1. **dd from rooted Android** (preferred for test cycles because it allows immediate readback):
     `m5tool phone flash kernel IMG --via dd` → push to `/data/local/tmp`, `su -c "dd if=... of=/dev/block/mmcblk0 bs=1048576 seek=440"` (p30 start LBA 901120 = 440 MiB exactly), read back `skip=901120 count=<sectors>` and compare sha256, then reboot. This is PRA's proven p27 dd method applied to p30.
  2. **fastboot**: `fastboot flash kernel IMG` (PRA-proven allowlisted; 24 MiB). Use this as the guaranteed restore path when the custom kernel hangs and Android cannot boot.
- p27 stays stock except the ring tail; p31 untouched; p57 untouched. No data loss.
- **Recovery/debug cycle while Android is still installed (before Step 3):**
  1. custom p30 boot ends in hang/panic/no-root (XNU has no adb);
  2. force to fastboot (Vol- + Power; verify combo during preflight), `fastboot flash kernel stock_p30.img` → reboot Android (Magisk root) or Vol+ to TWRP;
  3. `m5tool boot-log --pull` (root `dd` of p27 tail sectors 794623..802815) → decode locally;
  4. next custom image via `m5tool phone flash kernel`, readback, reboot.
- **After Step 3** Android userdata is HFS+ (Android no longer boots). Recovery becomes: fastboot → flash stock p30 → Vol+ boots TWRP from p32 → `adb shell` root `dd` pulls p27 ring (TWRP needs no userdata) → `adb reboot bootloader` → fastboot flash custom p30. **Gate:** verify TWRP boots with stock p30 and `adb` works *before* wiping p57; otherwise finish a USB live-log/panic transport first.
- Why Phase A is safe: loader has no Linux branch, so `enter_recovery`/initrd tokens cannot divert it; p48 is zeroed/cleared; if p30 hangs before XNU, ~20 failed boots eventually latch LK to p27, which is still stock eRecovery and recoverable; fastboot flash stock p30 always restores.

**Phase B (optional optimization later): XNU in p27, p30 stock.**
- Same layout as PRA, giving TWRP on Vol+ and one-keypress recovery. Requires a **proven** way to make M5 Lite LK select p27 on a normal boot. Candidates to test one at a time after Phase A works, each with full backups and explicit approval:
  1. `misc` command `boot-erecovery` (p20 currently holds `bootonce-bootloader`; stock fastboot strings contain `boot-erecovery`/`Boot into eRecovery`). Back up p20, write command, reboot, read live `/proc/cmdline`/behavior; restore p20 on failure.
  2. Deliberate boot-fail latch (only if needed) — slow and least preferred because XNU/loader failure accounting is not fully reverse-engineered.
- If Phase B is proven: write image to p27 start by root `dd` (fastboot does not allow p27), verify readback, ring stays at tail; p30 stock. Image ≤20,971,008 B.
- Until proven, **do not** put the only bootable image in p27.

### 3.3 Backups, preflight and gates (before the first custom flash; each needs user approval)

1. **Host backup manifest** (local, gitignored `backups/<date>/`, sha256 recorded):
   `p20 misc (2 MiB)`, `p27 erecovery_kernel (24 MiB)`, `p30 kernel (24 MiB)`, `p31 ramdisk (16 MiB)`, `p32 recovery_ramdisk (32 MiB)`, `p34 dts (28 MiB)`, `p35 dto (4 MiB)`, `p41 vbmeta (4 MiB)`, `p48 bootfail_info (2 MiB)`, `p49 rrecord (16 MiB)`; partition table/GPT copy (read-only), and stock dump copies are already available as a second source. p57 only in Step 3.
2. Battery ≥25% (last seen 75%), USB connected, screen awake; verify `adb get-state`, serial kept only in `.env`/environment, never in git.
3. **Zero p48** after backup (`dd if=/dev/zero bs=4096 count=512`, readback all-zero/hash), so each test starts with a clean failure counter. `m5tool phone flash` always re-zeroes p48 (if backup present) before flashing custom kernel.
4. **Fastboot dry-run (proves flash + restore path before any custom bytes):** `adb reboot bootloader` → `fastboot getvar` read-only as available → `fastboot flash kernel stock_p30.img` (exact stock bytes) → reboot Android; confirm boot and (if root/TWRP) p30 sha256 equals stock. Then repeat with `dd` of the same stock p30 from rooted Android + readback, to prove both channels. This is a state change and will be explicitly requested.
5. **TWRP candidate check before Step 3:** with stock p30, push `twrp.img` (11 MB hi6250 TWRP in `C:\d\root\huawei`, not yet verified on this unit) to p32 after backup, boot recovery with stock p30, confirm TWRP UI/adb shell; restore stock p32 if unusable. Never assume it works.

### 3.4 Per-flash verification gates (`m5tool` enforces all)

- image: boot v0 magic, page 2048, kernel gzip decompresses, decompressed Image has `ARMd`, loader size ≤0x80000, `SWEETXNU`, ADT `dram-size=0x40000000`, 1200×1920, critical cmdline args present, size ≤24 MiB (p30) or ≤20,971,008 B (p27), sha256 printed;
- device: adb/TWRP/root, battery ≥25%, correct partition LBA/size, backup file exists + hash, p48 zeroed;
- write + **readback sha256 over the exact sector range** before reboot; mismatch → no reboot, restore;
- reboot only after `--reboot`/confirm.

---

## 4. Debug architecture (in image #1, before screen bring-up)

1. **Console ring at tail of p27** (PRA 0140/0144/0156–0158 proven):
   - header sector LBA 794623 (`PRALOG1`: version, size=4 MiB, total, seq, channel), ring data LBA 794624..802815; console output copied into ring, flushed every 10 s and on panic with boot marks/backtrace; `pralog=1 praloglba=794623` must be in cmdline.
   - never overlaps stock p27 image or any Phase B image ≤20.0 MiB.
   - pull via `m5tool boot-log --pull` from Android/TWRP root; decode to text + boot milestones (loader, XNU mapped, GIC, timer, framebuffer, eMMC, mountroot, launchd, backboardd, SpringBoard, panic).
2. **Persistent multi-boot log slots** (iOSPlus10 `0367-negroni-bootlog` pattern): after Step 3's HFS+ root exists, reserve a small area at the **end of the HFS+ volume in userdata** (check HFS+ volume-end and CRC before write, never touch partition start); each boot writes a `NEGRBOOT` header + 4 MiB ring into its slot, with end marks (halt/restart/panic). This preserves the last N boots even without TWRP and becomes the primary long-term log.
3. **Panic hold + panic-over-USB** (iOSPlus10 `0360-negroni-panic-usb` protocol): panic path stays on screen (`wdt=-1`), copies ring, exposes a minimal USB control channel for `m5tool panic`, `m5tool ctl` (poweroff/reset), host-side `log --follow`. Hardware dependency: hi6250 USB OTG `0xFF100000`/PHY `0xFE000000`/IRQ 159; base `ios-sweet` already has USB device-mode/CDC-ECM/live-log patterns (0072–0077, 0081) as reference. This is a Step 1 sub-task gated on a working device-mode driver; **ring + panic flush are guaranteed from boot #1 and never depend on USB**. Once USB works it also enables live `log --follow` and the USB-ECM network fallback for Step 6.
4. **`m5tool`** — single Rust host CLI, workspace `tools/m5tool/` (crates.io first: `clap`, `serde`, `serde_json`, `anyhow`/`thiserror`, `sha2`, `flate2`, `hex`; wraps `op10tool` and `oneios-tool` installed via cargo git, imports reusable OneiOS crates/README patterns where useful):
   - `image build --kernel ... --out ...` — ADT builder + payload packer + loader/build integration + boot v0 header, all in Rust (no Python in shipped/on-device tooling);
   - `image verify IMG` — format/cmdline/size/sha256 gates above;
   - `boot-log pull|decode [--ring-file] [--slots]`, `panic decode [--ring-file] [--prefer-usb]`, `log --follow`, `ctl on|off|status|bootloader|poweroff`;
   - `phone preflight`, `phone backup`, `phone flash kernel IMG [--via fastboot|dd]`, `phone flash p27 IMG`, `phone flash recovery TWRP`, `phone restore stock`, `phone ring-pull`, `phone reboot [bootloader|recovery]`;
   - `phone` never flashes without the gates; prints exact sha256/LBA; never stores serials in repo.
5. Kernel debug patches adapted from PRA: 0140 ring, 0144 early/tail, 0156–0158 panic flush/backtrace, 0166/0169 milestone logs, plus BACH2 `bootfailclear` (zero p48 header sector at probe, gated by cmdline default on).

---

## 5. Step-by-step roadmap (each step = commits on `3801sadas/ios-sweet@main`, CI build, tracker update, then device test only after approval)

### Step 0 — Bootstrap commit (host only)
- `tools/m5tool/` Rust crate with subcommands skeleton + working `image verify`, `boot-log decode`, `phone preflight/backup/ring-pull`; `Cargo.lock`; README.
- `.claude/skills/iosonand-tracker/SKILL.md` (tracker skill in repo; **never** `cli.mjs`), `.gitignore` (`.env`, `.env.*`, `cli.mjs`, `TRACKER_QUEUE.md`, `refs/`, `backups/`, `*.img`, `*.dtb`, `*.bin` dumps, logs, `out/`), `AGENTS.md` (tracker rules + Rust/crates/language rules + privacy + approval gates), `REFS.md` (reference repos/commits: `Kamion008/ios-pra@e900e21`, `dipa-studio/ios-sweet`, a5xelte gracerlte, hi6250 kernel, iOSPlus10, OneiOS, UniXNU).
- Tracker (per prefs `ask`: show before each write): verify login, `repo-lineage`, `repo-add --branch main`, `gpu-set` Mali-T830 MP2, status note.
- Exit: clean repo, CI green on unchanged kernel, `m5tool --help` works.

### Step 1 — Kernel baseline, board target, image pipeline, debug (no device change until build verified)
- **Patch baseline:** keep our fork's 0001–0081 (79/81 identical to PRA; 5 local edits preserved). Import PRA's **0082–0124 A5XELTE/Cortex-A53/GICv2/4K/39-bit-VA foundation** and **0125–0215 PRA patches** (original headers/provenance, commit note, GPL/attribution intact) as the shared low-level baseline. BACH2 series **0216–0219** committed:
  - `0216-bach2-master-and-makeinc.patch`: `config/MASTER.arm64.bach2`, `makedefs/MakeInc.def` (`SUPPORTED_ARM64_MACHINE_CONFIGS ... BACH2`, `MACHINE_FLAGS_ARM64_BACH2 = -DARM64_BOARD_CONFIG_BACH2 -DARM64_BOARD_CONFIG_A5XELTE -mcpu=cortex-a53 -march=armv8-a+crypto`, arm64 guard)
  - `0217-bach2-pexpert.patch`: `pexpert/arm64/Makefile` (installs `BACH2.h`), `pexpert/arm64/BACH2.h` (`BACH2=1,SWEET=1,A5XELTE=1,GICv2,__ARM_PAN_AVAILABLE__ 0,HAS_GIC_V3 0,A5XELTE_VTIMER_INTID 27,A5_FB 0x5D000000/1200/1920/stride 4800,A5_BOOT_MPIDR 0,A5_KEYS_DEFAULT 0,A5_TOUCH_DEFAULT 0,PLATFORM_PANIC_LOG_DISABLED`), `board_config.h` include + `MAX_L2_CLINE/MAX_CPUS/MAX_CPU_CLUSTERS/CORE_NCTRS`
  - `0218-bach2-widen-guards.patch`: `KernelConfigTables.cpp` (platform-expert `hisilicon,hi6250`, display `hisilicon,hi6250-display`, PragueGPU for BACH2), `pe_serial.c` (`bach2-fbcon` lookup)
  - `0219-bach2-iokitbsdinit.patch`: `IOKitBSDInit.cpp` (PRA/BACH2 eMMC root path; suppress A5XELTE keys/touch/emmc under BACH2; keep PragueGPU guard for PRA only)
  - Series verified to apply cleanly on pristine `xnu-8796.141.3` + all PRA patches (0216–0219 apply after 0082–0215). Next: `0220+` bootfailclear p48 XIFB zero patch; `shim/bach2` loader; `m5tool` ADT/payload/packer.
- CI: `.github/workflows/xnu.yml` rewritten for BACH2 (modeled on PRA's 494-line workflow): `macos-15` runner, lowest-Xcode-15.x selection, `A5XELTE|PRA|BACH2` → cortex-a53 flags (`ARCHS=arm64 VALID_ARCHS=arm64 OTHER_CFLAGS='-mkernel -nostdinc -Wno-packed -mcpu=cortex-a53 -march=armv8-a+crypto'`), `bash build.sh > build.log`, derived apply/skip check for every `0216-*`/`0217-*`/`0218-*`/`0219-*` patch, LSE objdump check, artifacts `kernel.development.bach2` + `.lse.txt` + `SHA256SUMS` + build-log. YAML validated locally.
- Exit: CI green, image passes all gates, expected first boot = loader text on screen + early XNU log in ring ending at no-root/panic, p48 cleared.

### Step 2 — Screen (1200×1920, landscape, backlight)
- BACH2 framebuffer geometry: 1200×1920, stride 4800, rotation 90° (`ro.panel.hw_orientation=90`, Android uses landscape 1920×1200), `SweetFramebuffer` scanout from `0x5D000000`, progress bar/geometry/fbtime from PRA 0207, PRA 0141/0150 display-name/boot-arg fixes.
- Panel is left initialized by LK; first keep it alive (write logo-buffer) like PRA. Only if LK blanks it: port NT51021H DSI init from live DT / vendor `drivers/devkit/lcdkit/lcdkit1.0/include/bach2_boe_nt51021h_10p1_1200p_video.h` + `.../bach2/bach2_boe_nt51021h_10p1_1200p_video.dtsi`, and LP8556 backlight from `drivers/video/fbdev/hisi/dss/backlight/lp8556.c` (I2C bus 2 addr 0x2c).
- Exit: XNU boot text/panic visible at correct 1200×1920; orientation/scale correct for iPhone X UI (SweetFramebuffer presenter), screen stays on during test.

### Step 3 — Storage and iOS root (**DESTRUCTIVE: separate explicit approval + full p57 backup**)
- Port/validate PRA SDHCI driver for `0xFF390000` IRQ 137 (polled PIO first; per-sector CMD17; no `emmcmulti=1`); GPT + HFS+ root in p57 `userdata`.
- Pre-gate: verify TWRP p32 + stock p30 and ring pull after Android loss (see §3.3).
- Backup p57 raw 52 GiB to host (check free disk; chunked `adb exec-out dd`/`m5tool phone backup userdata`), verify sha256/readback; explicit user OK to wipe p57. Build/obtain iOS 16.7.16 20H392 root image (HFS+; Apple artifacts from the established ios-sweet build pipeline, never committed), write to p57, create persistent `NEGRBOOT` log slots at HFS+ tail per iOSPlus10 0367.
- Cmdline now real root args (`rd=sdhcroot0 emmcroot=userdata ... rootrw=1`); launchd/setup should reach iOS UI. First UI may be black/slow without GPU/touch.
- Exit: iOS Setup/lock screen on device; ring/decode shows launchd/backboardd/SpringBoard; rollback = raw p57 restore (Android returns with stock p30/p32 backups).

### Step 4 — Touch and buttons
- Port PRA I2C controller (patches 0181–0186, bus `0xFFD73000`, PRA used i2c2 numbering; M5 Linux names it i2c-0), HID pipeline (0193–0196, 0208), power-key pattern (0205).
- **Elan KTF driver** (new BACH2 code, not PRA's CYTT): use vendor source `drivers/devkit/tpkit/3_0/huawei_ts_kit_core.c` + `panel/elan/elan_ts.c` / `elan_ts.h` as protocol reference; live DT gives `ts_kit/touchscreen@10`, project `BACH70020`, chip `ekth5512c`, reset gpio `0x28c`, irq gpio `0x28d`, pinctrl 0/1, supplies `elan_vci/vddio`; live kernel binds `0-0070 name=huawei,ts_kit` while child config says slave 0x10 — resolve actual register protocol/address from vendor code and a read-only probe before writing the driver. Inject MT reports into SweetHID with 1200×1920 geometry.
- Power key: HI6555 PMIC PONKEY at `0xFFF34000` register 0x1b0/bank1, device `hisi_on` (PRA 0205 exact pattern); volume keys via gpio-keys/PMIC (live input `hisi_gpio_key`).
- Exit: touch swipe/tap and real power key wake/lock work in iOS UI; no panel firmware update, no writes to persist/nvme.

### Step 5 — GPU acceleration (Mali-T830 MP2, Midgard v5)
- First power G3D: port PRA 0213/0214/0215 LPM3 mailbox at `0xE896B000` (unlock `0x1ACCE551`, ch 13 CLOCK, ch 14 IP_REGULATOR, dst LPM3 bit 3, `IMASK=~BIT(3)`); verify ACK, read GPU_ID at `0xE8970000`. PRA built T40 but never flashed it; BACH2 gives the first live test.
- Then Panfrost (Mesa) **GLES**, not PanVK (Midgard v5 unsupported by PanVK). Port the Panfrost kernel driver/MMU support for XNU plus `IOAcceleratorES`/EAGL bridge from `egemengunel/ios-a5xelte@gracerlte` (`gpu/eagl/{eagl.m,gl_resolve.c,heroapp.c,…}`, NOTICE/licenses preserved); PRA `prague_gpu.c`/`PragueGPU.cpp` (patch 0171) is the register/MMIO starting point; `graphic` carveout `0x31000000`+0x1A40000.
- Tracker `gpu-issues`/`gpu-issue-add`/`gpu-set` records (later, after approval): black UI from failed Metal path; HEIC/VideoToolbox white widgets → `AppleVideoToolboxParavirtualizationDriver` backed by MediaCodec/OneiOS `oneencoder`; GPU fault/OOM recovery. Fallback if GPU stalls: software rasterizer (slow but proves UI), Metal stays absent.
- Exit: GPU_ID read, Panfrost triangle, then SpringBoard accelerated.

### Step 6 — Wi-Fi / network
- Native Hi1102: SDIO on `mmc2:0001:1`, vendor reference `drivers/connectivity/hi11xx/hi1102a/` (wifi/bfgx/platform/common) + `drivers/connectivity/hisi/wifi`; need SDIO host (mmc2 / DW MMC), firmware download, and an XNU `IO80211` integration replacing Linux cfg80211/mac80211; firmware blobs stay private/on-device. Research tracker `components-wifi` precedents; expect this to be long-pole.
- Parallel fallback using the same `bach2_usb` driver: bring up CDC-ECM gadget (ios-sweet 0075/0076/0077 proven on sweet) so the tablet gets host-shared networking (and live `m5tool log --follow`) even before native Wi-Fi. Exit: network up via USB ECM, then Hi1102 WPA connect.

### Step 7 — Audio
- Hi6402: codec controller `0xE82B9000`, vendor refs `sound/soc/hisilicon/hi6250_hi6402.c`, `hi6250_hi6555c.c`, `drivers/hisi/hi64xx/`, `drivers/hisi/hi64xx_dsp/`, `drivers/huawei_platform/audio/`, smartPA TAS2560 on I2C `0xFDF0C000` (`0x4C–0x4F`). Port minimal ASP/I2S DMA + codec bring-up + XNU audio device (research OneiOS/UniXNU audio components first). Exit: boot/UI sound to speaker, then headset route.

---

## 6. Risk register / hard rules

- **Never flash** bootloader/fastboot/nvme/oeminfo/persist/splash/vbmeta/patch/reserved partitions. Only p30 (Phase A), p27 tail ring (and start only in proven Phase B), p32 after backup (Step 3 gate), p57 after backup + explicit wipe approval (Step 3).
- **Fastboot restore path must be proven before any custom p30 image** (§3.3 dry-run). Keep stock p30/p32/p48/p57 backups with sha256; on any hang: fastboot → stock p30 → reboot.
- **Battery ≥25%**, USB connected; don't run long boots on low battery.
- **Memory:** 1 GiB XNU window `0x88000000..0xC8000000` only; never grow to 1408 MiB (PRA panic) or map reserved carveouts; GPU memory referenced separately at `0x31000000` (never use as general DRAM; `pragpu_pa=0x31000000` panicked).
- **p27 ring overlap:** image ≤20,971,008 B in p27; p30 ≤24 MiB. Ring header byte offset in p27 = (794623 − 753664) × 512 = 40,959 × 512 = **20,971,008**; the 4 MiB data ring follows it to the partition end. `m5tool image verify` gates the image size against this.
- **p48 latch:** zero before each test, XNU clears header each boot; if a custom p30 hangs before XNU, failure counter grows — restore stock before ~20 attempts.
- **Recovery kernel = p30:** TWRP/Android recovery unavailable while custom p30 installed; after Step 3 that means fastboot+TWRP loop only (hence TWRP gate).
- **Data loss:** Step 3 wipes p57; full backup first, explicit OK, restore procedure documented.
- **Privacy/commit hygiene:** never commit vendor firmware/dumps, serial numbers, Apple artifacts, keys, `cli.mjs`, `TRACKER_QUEUE.md`, backups, `refs/`, images/logs. Only claim what a log/capture shows.
- **Language:** Rust for all shipped/host/on-device tooling (crates.io first, OneiOS crates/tools wrapped); C/C++ only where Rust cannot go (XNU kernel C/C++, minimal proven bare-metal loader glue, later Rust where practical). No Python in shipped/on-device code.
- **Approvals:** tracker prefs are `ask` for updates/posts; every flash/wipe/device state change and every tracker write gets an explicit OK; ask before any image/video upload.

---

## 7. Immediate next actions after approval

1. **Commit 0** on `3801sadas/ios-sweet` `main`: `m5tool` crate, tracker skill, `.gitignore`, `AGENTS.md`, `REFS.md`; push; tracker `repo-lineage`/`repo-add --branch main`/`gpu-set` (shown to user before each per prefs).
2. **Step 1 host work:** import PRA patch baseline, add BACH2 board target + patches, port loader/ADT/packer, CI build; produce verified first image on host. No device writes.
3. **Ask before first device state change:** preflight backups + fastboot dry-run + p48 zero.
4. **Ask before first custom flush:** flash p30, readback, test, recover, pull ring, iterate.

Open items deliberately not assumed: live fastboot allowlist on this unit (preflight proves it), TWRP compatibility (Step 3 gate), exact p27-selection trigger for Phase B (optional experiments), Elan register protocol/address (Step 4 read-only probe), Hi1102 firmware path (Step 6), and whether the installed Magisk/root survives unattended (we will always re-check root/adb state per step).
