#!/usr/bin/env python3
"""Pack the BIOS loader and flat x86-64/i686 kernels into a raw disk image."""
import argparse
import struct
import sys
from pathlib import Path

SECTOR = 512
STAGE2_SECTORS = 16
KERNEL_LBA = 1 + STAGE2_SECTORS
MAX_STAGED_KERNEL_BYTES = 0x80000 - 0x10000
KERNEL_PHYS = 0x200000
KERNEL_VIRT = 0xFFFFFFFF80000000
KERNEL32_VIRT = 0xC0000000
STACK32_OFFSET = 0x3F8000


def elf_sections(data: bytes):
    if data[:6] != b"\x7fELF\x02\x01":
        raise ValueError("expected little-endian ELF64")
    shoff = struct.unpack_from("<Q", data, 40)[0]
    shentsize, shnum, shstrndx = struct.unpack_from("<HHH", data, 58)
    sections = []
    for i in range(shnum):
        sections.append(struct.unpack_from("<IIQQQQIIQQ", data, shoff + i * shentsize))
    names_hdr = sections[shstrndx]
    names = data[names_hdr[4]:names_hdr[4] + names_hdr[5]]
    result = {}
    for section in sections:
        name_offset = section[0]
        end = names.find(b"\0", name_offset)
        name = names[name_offset:end].decode("ascii")
        offset, size = section[4], section[5]
        result[name] = data[offset:offset + size]
    return result


def flatten_kernel64(data: bytes):
    if data[:6] != b"\x7fELF\x02\x01":
        raise ValueError("64-bit kernel is not little-endian ELF64")
    entry = struct.unpack_from("<Q", data, 24)[0]
    phoff = struct.unpack_from("<Q", data, 32)[0]
    phentsize, phnum = struct.unpack_from("<HH", data, 54)
    segments = []
    for i in range(phnum):
        p_type, flags, offset, vaddr, paddr, filesz, memsz, align = struct.unpack_from(
            "<IIQQQQQQ", data, phoff + i * phentsize
        )
        if p_type == 1 and memsz:
            segments.append((paddr, offset, filesz, memsz))
    if not segments:
        raise ValueError("kernel ELF has no loadable segments")
    base = min(s[0] for s in segments)
    if base != KERNEL_PHYS:
        raise ValueError(f"kernel physical base is 0x{base:x}, expected 0x{KERNEL_PHYS:x}")
    end = max(paddr + memsz for paddr, _, _, memsz in segments)
    image = bytearray(end - base)
    for paddr, offset, filesz, memsz in segments:
        if offset + filesz > len(data):
            raise ValueError("truncated kernel load segment")
        image[paddr - base:paddr - base + filesz] = data[offset:offset + filesz]
    if not KERNEL_VIRT <= entry < KERNEL_VIRT + len(image):
        raise ValueError("kernel entry is outside the expected high-half window")
    return bytes(image), entry


def flatten_kernel32(data: bytes):
    if data[:6] != b"\x7fELF\x01\x01":
        raise ValueError("32-bit kernel is not little-endian ELF32")
    entry = struct.unpack_from("<I", data, 24)[0]
    phoff = struct.unpack_from("<I", data, 28)[0]
    phentsize, phnum = struct.unpack_from("<HH", data, 42)
    segments = []
    for i in range(phnum):
        p_type, offset, vaddr, paddr, filesz, memsz, flags, align = struct.unpack_from(
            "<IIIIIIII", data, phoff + i * phentsize
        )
        if p_type == 1 and memsz:
            segments.append((paddr, offset, filesz, memsz))
    if not segments:
        raise ValueError("32-bit kernel ELF has no loadable segments")
    base = min(s[0] for s in segments)
    if base != KERNEL_PHYS:
        raise ValueError(f"32-bit kernel physical base is 0x{base:x}, expected 0x{KERNEL_PHYS:x}")
    end = max(paddr + memsz for paddr, _, _, memsz in segments)
    image = bytearray(end - base)
    for paddr, offset, filesz, _ in segments:
        if offset + filesz > len(data):
            raise ValueError("truncated 32-bit kernel load segment")
        image[paddr - base:paddr - base + filesz] = data[offset:offset + filesz]
    if not KERNEL32_VIRT <= entry < KERNEL32_VIRT + STACK32_OFFSET:
        raise ValueError("32-bit kernel entry is outside the mapped high-half kernel window")
    if len(image) >= STACK32_OFFSET:
        raise ValueError("32-bit kernel is too large for the mapped kernel window")
    return bytes(image), entry


def patch_unique(blob: bytearray, marker: bytes, replacement: bytes, label: str):
    at = blob.find(marker)
    if at < 0 or blob.find(marker, at + 1) >= 0:
        raise ValueError(f"expected exactly one {label} marker")
    blob[at:at + len(replacement)] = replacement


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--loader", type=Path, required=True)
    parser.add_argument("--kernel64", type=Path, required=True)
    parser.add_argument("--kernel32", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()

    loader = elf_sections(args.loader.read_bytes())
    boot = bytearray(loader[".boot"])
    stage2 = bytearray(loader[".stage2"])
    if len(boot) != SECTOR or boot[510:512] != b"\x55\xaa":
        raise ValueError("BIOS boot sector must be exactly 512 bytes and end in 55 aa")
    if len(stage2) > STAGE2_SECTORS * SECTOR:
        raise ValueError("stage 2 exceeds its reserved disk sectors")

    kernel64, entry64 = flatten_kernel64(args.kernel64.read_bytes())
    kernel32, entry32 = flatten_kernel32(args.kernel32.read_bytes())
    sectors64 = (len(kernel64) + SECTOR - 1) // SECTOR
    sectors32 = (len(kernel32) + SECTOR - 1) // SECTOR
    for label, kernel, sectors in (("64-bit", kernel64, sectors64), ("32-bit", kernel32, sectors32)):
        if not sectors or sectors * SECTOR > MAX_STAGED_KERNEL_BYTES:
            raise ValueError(f"{label} kernel exceeds the BIOS loader's staging buffer")
    lba64 = KERNEL_LBA
    lba32 = lba64 + sectors64
    patch_unique(stage2, b"\x43\x53", struct.pack("<H", sectors64), "64-bit kernel sector count")
    patch_unique(stage2, b"\x33\x53", struct.pack("<H", sectors32), "32-bit kernel sector count")
    patch_unique(stage2, b"\x41\x55\x4e\x41\x42\x4c\x34\x36", struct.pack("<Q", lba64), "64-bit kernel LBA")
    patch_unique(stage2, b"\x41\x55\x4e\x41\x42\x4c\x32\x33", struct.pack("<Q", lba32), "32-bit kernel LBA")
    patch_unique(stage2, b"\x5a\x49\x53\x4b", struct.pack("<I", len(kernel64)), "64-bit kernel size")
    patch_unique(stage2, b"\x4b\x53\x32\x33", struct.pack("<I", len(kernel32)), "32-bit kernel size")
    patch_unique(stage2, b"\x41\x42\x59\x52\x54\x4e\x45\x4b", struct.pack("<Q", entry64), "64-bit kernel entry")
    patch_unique(stage2, b"\x41\x59\x52\x45\x4e\x54\x32\x33", struct.pack("<Q", entry32), "32-bit kernel entry")

    image = bytearray(2880 * SECTOR)
    image[:SECTOR] = boot
    stage_offset = SECTOR
    image[stage_offset:stage_offset + len(stage2)] = stage2
    kernel_offset = KERNEL_LBA * SECTOR
    image[kernel_offset:kernel_offset + len(kernel64)] = kernel64
    kernel32_offset = (lba32 * SECTOR)
    image[kernel32_offset:kernel32_offset + len(kernel32)] = kernel32
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(image)
    print(f"BIOS disk: {args.output} ({len(image)} bytes)")
    print(f"Stage 2: {len(stage2)} bytes")
    print(f"x86-64 kernel: {len(kernel64)} bytes ({sectors64} sectors at LBA {lba64}), entry 0x{entry64:016x}")
    print(f"i686 kernel: {len(kernel32)} bytes ({sectors32} sectors at LBA {lba32}), entry 0x{entry32:08x}")


if __name__ == "__main__":
    try:
        main()
    except OSError as error:
        print(f"AUNIVRA: BIOS_PACK_ERROR=0xB100 INPUT_IO: {error}", file=sys.stderr)
        raise SystemExit(1)
    except (ValueError, struct.error) as error:
        print(f"AUNIVRA: BIOS_PACK_ERROR=0xB101 IMAGE_LAYOUT: {error}", file=sys.stderr)
        raise SystemExit(1)
