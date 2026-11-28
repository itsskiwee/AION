#!/usr/bin/env bash
# Build AION and boot it under QEMU + OVMF (UEFI, x86-64).
# Usage: tools/run.sh [--headless] [--timeout SECONDS] [-- extra qemu args]
# Uses host qemu-system-x86_64 when installed, else the aion-qemu:local
# Docker image (make vm-setup). Serial goes to stdout; every kernel line
# starts with "AION: ".
set -euo pipefail
cd "$(dirname "$0")/.."

headless=0 timeout_s=0 extra=()
while (($#)); do
    case $1 in
        --headless) headless=1 ;;
        --timeout) timeout_s=$2; shift ;;
        --) shift; extra=("$@"); break ;;
        *) echo "unknown option $1" >&2; exit 2 ;;
    esac
    shift
done

cargo build --release -p aion-kernel --target x86_64-unknown-none
cargo build --release -p aion-loader-uefi --target x86_64-unknown-uefi

esp=build/esp
rm -rf "$esp" && mkdir -p "$esp/EFI/BOOT" "$esp/AION"
cp target/x86_64-unknown-uefi/release/aion-loader-uefi.efi "$esp/EFI/BOOT/BOOTX64.EFI"
cp target/x86_64-unknown-none/release/aion-kernel "$esp/AION/KERNEL64.ELF"
python3 tools/legacy/make-user-elf.py --output "$esp/AION/INIT.ELF" >/dev/null
[[ -d build/modules ]] && cp -r build/modules/. "$esp/AION/"

accel=tcg cpu=max
[[ -r /dev/kvm && -w /dev/kvm ]] && accel=kvm cpu=host
display=(-display none)
((headless)) || display=(-display gtk)

if command -v qemu-system-x86_64 >/dev/null; then
    ovmf=""
    for f in /usr/share/edk2/x64/OVMF_CODE.4m.fd /usr/share/edk2/x64/OVMF_CODE.fd \
             /usr/share/qemu/edk2-x86_64-code.fd /usr/share/OVMF/OVMF_CODE.fd; do
        [[ -f $f ]] && ovmf=$f && break
    done
    [[ -n $ovmf ]] || { echo "OVMF not found: install edk2-ovmf" >&2; exit 1; }
    qemu=(qemu-system-x86_64) esp_path=$PWD/$esp
else
    ((headless)) || { echo "No host QEMU: using Docker, headless only" >&2; display=(-display none); }
    ovmf=/usr/share/qemu/edk2-x86_64-code.fd esp_path=/esp
    dev=(); [[ $accel == kvm ]] && dev=(--device /dev/kvm)
    qemu=(docker run --rm -i --user "$(id -u):$(id -g)" "${dev[@]}" --network none
          --mount "type=bind,source=$PWD/$esp,target=/esp" aion-qemu:local)
fi

args=(-machine q35,accel=$accel -cpu $cpu -smp 4 -m 4G -no-reboot
      -drive if=pflash,format=raw,readonly=on,file=$ovmf
      -drive format=raw,file=fat:rw:$esp_path
      -serial stdio -device isa-debug-exit,iobase=0xf4,iosize=0x04
      "${display[@]}" "${extra[@]}")

if ((timeout_s > 0)); then
    timeout --foreground "$timeout_s" "${qemu[@]}" "${args[@]}" || true
else
    exec "${qemu[@]}" "${args[@]}"
fi
