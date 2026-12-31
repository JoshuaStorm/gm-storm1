# 2026-12-29 — Independent Test-Environment Inspection (Qwen agent)

**Purpose:** Findings from an independent read-only inspection of the flashed firmware
(`build/dist_stage6/`, `CRC32=0xa13f0f3a`), `notes/20261230.md`, and the CI/test pipeline,
for the owner agent to assess. **Nothing in the repo was modified.** Inspection ran
2026-12-29 ~22:15 EST at HEAD `f61e6d6` (docs-only commit on top of `6a08bb5`).

**Context observed:** the working tree at inspection time contained uncommitted WIP
(`tests/e2e/test_mn103_arm_cosim.py` +96 lines: `test_live_hud_disp_cycle_stock_yield_and_dial_passthrough`;
`tools/cosim/gm1_cosim.py` +38 lines: live-`0x40212957` edge hook install + `press_live_edge()`).
All findings below are stated against that state; several Q-findings are already being
addressed by that WIP.

**Diagnostics executed (all read-only or to `/tmp`, cleaned up):**
- `python3 tools/patcher/build_fw.py --stage 6 --out-dir /tmp/…` → byte-exact repro of the verified flash
- `.venv/bin/python tools/bringup/gm1_bringup.py preflight` → exit 1 (see Q1)
- `.venv/bin/python tools/bringup/gm1_bringup.py stage-sd <tmp> --fw build/dist_stage6/… --dry-run` → exit 0
- `.venv/bin/python -m unittest discover -s tests` → 123 tests, OK, 0 skipped, ~100 s

---

## Verified Facts

1. **The last silicon-verified flash is `build/dist_stage6/GM1__V11.bin`** (built Dec 29 21:27;
   SHA-256 `31223bd37d3727896084bf3c0906019ee06d06132e1b0dfd1e9aa67ed828150d`, CRC32 `0xa13f0f3a`).
   Rebuilt from HEAD `f61e6d6` with `--stage 6`: **byte-exact identical image and manifest**
   (only the absolute `output_file` path differs). Manifest: payload `407,232 / 450,560 B` (90.4%),
   boot copy end patched to `0x0033fe84`, 2 armcode hooks (`cold_boot_init` `0x00005d68`,
   `ipc_register_0x8013_poller` `0x00007fb0`), MN103 stage 3b/4a/4b/6 stubs, e-shutter PCM
   `3,840 B` from untracked `codHitmarker.wav`.
2. **`build/dist/GM1__V11.bin` is stale** (Dec 27; CRC32 `0xc58bd248`; payload `374,500 B`
   SHA `5c09bf97…`; `"hooks": []`; manifest predates the `arm_only`/`mn103_bridge` keys).
   It is `build_fw.py`'s `DEFAULT_OUT_DIR` **and** the bringup CLI's hardcoded `DIST_FW`.
3. **`gm1_bringup.py preflight` exits 1 today** on the default image:
   `[FAIL] Built GM-STORM1 GM1__V11.bin: Build manifest, firmware or current ARM payload mismatch. Rebuild the package.`
   (`verify_build` requires manifest `arm_payload.sha256` == current `build/gm1-payload.bin`
   = `3a64e9dc…`; the stale dist manifest pins `5c09bf97…`.) Explicit
   `--fw build/dist_stage6/GM1__V11.bin` **works** (dry-run verified, receipt path computed).
4. **Container layout:** stock v2 container has 6 components; the builder emits 4 —
   `other` (3.67 MB, `DYC0` sensor tables) and `eep` (384 KiB, `Pana` EEPROM) are omitted
   (intentional: user EEPROM / NOR state preserved on flash). Stock `program` is `0x900000`
   with `0x880000..0x900000` 100% `0xFF` (user LUT bank) — the `0x880000` truncation is
   sound, but **undocumented** in `build_fw.py` (see Q6).
5. **Local Python suite:** 123 tests pass, 0 skipped, ~100 s (firmware + venv present locally).
   Public CI skips the firmware-dependent subset by design (`tests/_artifacts.py`).
6. **Firmware key routing in the verified image (HEAD):** MN103 `stage6_key_filter`
   (hooked `0x4014e707` + `0x40212957`): in `hud_mode` (`shell_active==2`) only
   DISP (cycles density), Q.MENU (→1), Playback (→0, immediate) are special-cased;
   **MENU/SET (0x07), D-pad (0x03–0x06), dials pass through with `shell_active` staying 2**.
   ARM `stage6_poll_step` `shell_active==2` branch consumes **only DISP (9)**; the
   yield-to-stock block (`write_volatile(mbox, 0)` + `clear_live_plane_transparent`) exists
   only in the `shell_active==1` (Quick Menu) path. All OSD gates (`osd_notify_helper`,
   `osd_flip_helper`, `emit_shell_gate` draw/swap) suppress on `shell_active != 0`.
   ARM cold start zeroes the 64 B stage-6 mailbox, so boot AVIO init is not suppressed
   (the `0x88a6488f` class is fixed); boot splash writes `shell_active=3` only after
   `read_live_osd_plane()` sees the plane descriptor.

---

## Findings (proposals — assess, then action or file)

### Q1 — Stale `build/dist` breaks the documented flash path (highest impact)
- **Evidence:** facts 2 + 3. `docs/BRINGUP.md` baseline step 2 runs `build_fw.py` with no
  `--stage` (no-hooks image) into `build/dist/`; the bringup CLI then refuses to stage it
  once the Rust payload has moved on (current state). The known-good image lives in a
  per-stage dir the tooling never references by default.
- **Proposal:** establish a canonical "last verified flash" pointer, e.g.
  `build/last_verified.json` (stage, build commit, image SHA-256 + outer CRC32,
  silicon-verified date, verification summary) that `preflight`/`stage-sd` default to,
  written by `build_fw.py` (or a bringup `mark-verified` subcommand) after a
  silicon-verified flash; update `docs/BRINGUP.md` to match. Decision needed: also change
  `build_fw.py`'s default `--out-dir` per stage (`build/dist_stage6`)?

### Q2 — `codHitmarker.wav`: untracked, un-ignored build input with a silent skip
- **Evidence:** `build_fw.py` applies `patch_eshutter_sound` only `if hitmarker_wav.is_file()`
  at the repo root — no warning, no manifest record when skipped. A fresh-clone `--stage 6`
  build silently produces a different image (stock shutter sounds, different CRC) and
  `verify_build`-style provenance cannot detect the missing feature. The file is **not** in
  `.gitignore` (accidental `git add -A` could commit copyrighted audio — AGENTS.md forbids it).
- **Proposal:** implement the `--eshutter-wav <path>` CLI flag (P5 in `20261230.md`),
  print a loud warning + record `"stage6_eshutter_sound": {"skipped": "missing wav"}` in the
  manifest, and add `*.wav` (or `codHitmarker.wav`) to `.gitignore`.

### Q3 — No golden-flash regression pin
- **Proposal:** a `tests/_artifacts`-gated (local-qualification-only) test asserting the
  current `--stage 6` build equals the last silicon-verified pin (Q1's
  `build/last_verified.json`), failing with an explicit "re-qualify on hardware" message
  when the source has legitimately moved. This converts the Dec 29 `0x88a6488f` lesson
  (flash-then-discover) into a CI-caught divergence before SD staging.

### Q4 — Cosim coverage of the `0x88a6488f` incident class
- **Evidence:** `test_stage6_osd_draw_swap_flip_suppression_real_am33_cpu` loops only
  `shell_active ∈ {0, 1}`; no test drives the `hud_mode` branch of `stage6_key_filter` or
  the first-boot `SetGfxDisplaySource` / `ChangeGfxDisplayAddress` non-suppression (P3
  guardrail in `20261230.md`).
- **Status:** the WIP `test_live_hud_disp_cycle_stock_yield_and_dial_passthrough` already
  covers HUD DISP cycling, dial passthrough, and the live-edge path — good.
- **Proposal (after WIP lands):** extend the draw/swap/flip gate loop to `{0, 1, 2, 3}`
  and add a cold-boot scenario asserting the first `SetGfxDisplaySource`/flip pass through
  while `shell_active==0`, then are gated once the splash writes 3.

### Q5 — P4 guardrail is half-implemented in the verified image (firmware bug; your WIP is the first-failing-behavior record)
- **Evidence (fact 6):** in the current firmware, pressing **MENU/SET or D-pad while the
  Live View HUD (`shell_active==2`) is open** passes the key to stock (stock menu state
  opens) but **`shell_active` stays 2**: ARM's HUD branch only consumes DISP, so it never
  clears. All stock OSD draw/swap/flip/AVIO gates stay suppressed → **the stock menu is
  invisible** (frozen GM-STORM1 HUD) until the user presses Playback (MN103 clears
  immediately) or Q.MENU (→ shell 1, where the ARM-side yield exists). Same root cause as
  0x88a6488f root-cause-2 (permanent `shell_active=2` blocking Playback/**MENU**), and the
  same gate feeds the notes' open "no visible selection highlight" UX gap (stock AE
  popups suppressed while `shell_active==2`).
- **Status:** your WIP test asserts the full guardrail (SET/D-pad → `shell_active==0` +
  plane cleared + `stock_draw` on the next vsync, on both raw-key and live-edge paths,
  while dials keep the HUD up). It will **fail against the current firmware** — exactly
  AGENTS.md's "record the failing behavior before applying the fix".
- **Decision needed:** implement the yield (a) ARM-side in the `shell_active==2` branch
  (one ~20 ms poll later: writes 0 + clears plane — matches existing shell-1 pattern;
  worst case one gated frame) or (b) MN103-side in `hud_mode` like Playback (immediate,
  zero transient). Note (a) for dials must be **excluded** (dials must keep the HUD, per
  verified hardware behavior + WIP test).
- **Issue rule (AGENTS.md):** fix is in the current task → no GitHub issue now; if any
  residue is deferred, file it (search existing issues first).

### Q6 — Minor / hygiene
1. `build_fw.py` never documents why `other`/`eep` are omitted or what `0x880000..0x900000`
   of `program` means (fact 4) — add a docstring note + record omitted components in the
   manifest so future readers don't "fix" the 27.4 MB vs 32 MB size delta.
2. `.github/workflows/formal-verify.yml` uploads `build/e2e_failures/**`, but no code writes
   that path (the harness writes `build/ui-workflow/<case>/`) — dead upload path; wire or drop.
3. Public CI silently skips the firmware-dependent Python tests; consider echoing the skip
   count in the workflow log so the coverage asymmetry with local runs is visible.
4. `build/` accumulates 20+ full 27 MB `dist_*` trees (~550 MB) — a small retention/cleanup
   step (keep latest per stage + last-verified) would help disk hygiene.
5. Manifests embed absolute paths (`output_file`, `stage6_eshutter_sound.wav`) — use paths
   relative to the repo root so manifests are portable/comparable across machines.

---

## Suggested Order (for the owner agent)

1. **Q5** — your WIP defines the target; implement the HUD yield decision (a vs b) and
   make `test_live_hud_disp_cycle_stock_yield_and_dial_passthrough` green, then Q4's
   `{0,1,2,3}` gate loop + boot-AVIO scenario.
2. **Q1 + Q3** together — `last_verified.json` pointer + golden-flash pin test (the pin
   makes the pointer enforceable).
3. **Q2** — `--eshutter-wav` flag + warning + gitignore (also completes P5).
4. **Q6** — batch as a cleanup commit.

## Reproduction Appendix (what the assessor can re-run)

```sh
python3 tools/patcher/build_fw.py --stage 6 --out-dir /tmp/repro   # expect CRC32=0xa13f0f3a
shasum -a 256 /tmp/repro/GM1__V11.bin build/dist_stage6/GM1__V11.bin   # equal?
.venv/bin/python tools/bringup/gm1_bringup.py preflight              # expect [FAIL] on build/dist
.venv/bin/python tools/bringup/gm1_bringup.py stage-sd /tmp/sd --fw build/dist_stage6/GM1__V11.bin --dry-run
.venv/bin/python -m unittest discover -s tests                       # 123 tests
.venv/bin/python -m unittest tests.e2e.test_mn103_arm_cosim -v       # WIP HUD test: expect FAIL vs current firmware
```
