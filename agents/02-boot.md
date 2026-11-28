# A2 BOOT: build, boot, test infrastructure

**Owns:** `crates/boot-protocol/`, `crates/loader-uefi/`, `host/` (xtask), `tools/`, `.github/`, `Makefile`.
Note: `Makefile` and `tools/vm/` came from an earlier agent (Docker QEMU with KVM). Keep `make vm-*` working.

## Wave 1
1. `host/` workspace with `xtask` (alias exists in `.cargo/config.toml`): `cargo xtask build|run|test|check|image`.
   Port `tools/run.sh` into xtask. (The run script's vvfat ESP was never verified; it last failed with
   "Block node is read-only", which `fat:rw:` should fix.) Use host QEMU if installed, else the `aion-qemu:local` Docker image.
   Port `tools/legacy/make-user-elf.py` to Rust, then delete `tools/legacy/`.
2. `xtask check` = fmt + clippy + `cargo test` of every lib crate on the host + kernel/loader release build.
3. `xtask test`: boot headless, assert `AION: KERNEL_ENTRY` and service-ready markers, exit via isa-debug-exit.
4. Boot modules (PLAN.md §3): loader loads all of `\AION\MOD\*` and passes them in `BootInfo`; bump the protocol version.
5. **GitHub Actions + laptop runs (priority; see PLAN.md §9):** CI runs `xtask check` and uploads `aion.img` on every push.
   Write `docs/run-on-laptop.md` with copy-paste QEMU commands for Windows (WHPX) and macOS (HVF/TCG), forwarding port 7777.
6. GOP: prefer 1920×1080 (then 1600×900, 1280×720), not 1024×768. Tell A9.

## Wave 2
QEMU profiles in xtask: `--net` (`-device virtio-net-pci,netdev=n -netdev user,id=n,hostfwd=tcp::7777-:7777`),
`--e1000e`, `--audio` (`-device intel-hda -device hda-duplex,audiodev=a -audiodev pipewire,id=a` with a `pa` fallback),
`--offline` (no NIC). Regression suite in Rust replacing Aunivra's Python checks
(`git show 239697f:scripts/check-boot.py` for reference).

## Wave 3–4
`xtask image` must exist by end of Wave 1 for CI (GPT + ESP `build/aion.img`, `dd`-able). Wave 3–4: try booting a real 2015+ PC; boot-time measurement (loader start → orb visible).
