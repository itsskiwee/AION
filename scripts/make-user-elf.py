#!/usr/bin/env python3
"""Build the tiny ET_EXEC used for the first ring-3 smoke program."""
import argparse
import struct
from pathlib import Path

BASE = 0x00400000
PAGE = 0x1000
MESSAGE = b"AUNIVRA: USER_HELLO\n"


def build(fault: bool = False, kernel_read: bool = False, code_write: bool = False,
          bad_magic: bool = False, truncated: bool = False, oversized: bool = False) -> bytes:
    # int 0x80 ABI: eax=1 writes (rdi=address, rsi=length); eax=0 exits (rdi=status).
    message_address = BASE + PAGE + 64
    code = (
        b"\xb8\x01\x00\x00\x00"             # mov eax, 1
        + b"\xbf" + struct.pack("<I", message_address)
        + b"\xbe" + struct.pack("<I", len(MESSAGE))
        + b"\xcd\x80"
    )
    if fault:
        code += b"\x31\xc9\x31\xd2\x31\xc0\xf7\xf1"  # xor ecx,ecx; div ecx
    if kernel_read:
        code += b"\x48\xb8\x00\x00\x00\x80\xff\xff\xff\xff\x48\x8b\x00"  # mov rax, kernel; read [rax]
    if code_write:
        code += b"\x48\xb8" + struct.pack("<Q", message_address) + b"\xc6\x00\x41"  # write RX text
    code += (
        b"\xb8\x00\x00\x00\x00"             # mov eax, 0
        + b"\x31\xff\xcd\x80\x0f\x0b"
    )
    payload = code.ljust(64, b"\x90") + MESSAGE
    ident = b"\x7fELF" + bytes([2, 1, 1, 0]) + bytes(8)
    header = struct.pack("<16sHHIQQQIHHHHHH", ident, 2, 62, 1, BASE + PAGE,
                         64, 0, 0, 64, 56, 1, 0, 0, 0)
    program = struct.pack("<IIQQQQQQ", 1, 5, PAGE, BASE + PAGE, BASE + PAGE,
                          len(payload), len(payload), PAGE)
    data = header + program + bytes(PAGE - len(header) - len(program)) + payload
    if bad_magic:
        data = b"BAD!" + data[4:]
    if truncated:
        data = data[:32]
    if oversized:
        data = data.ljust(64 * 1024 + 1, b"\0")
    return data


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--fault", action="store_true", help="trigger a user divide error after writing")
    parser.add_argument("--kernel-read", action="store_true", help="attempt a supervisor-only kernel read")
    parser.add_argument("--code-write", action="store_true", help="attempt to write the read-only executable segment")
    parser.add_argument("--bad-magic", action="store_true")
    parser.add_argument("--truncated", action="store_true")
    parser.add_argument("--oversized", action="store_true")
    args = parser.parse_args()
    data = build(args.fault, args.kernel_read, args.code_write,
                 args.bad_magic, args.truncated, args.oversized)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(data)
    print(f"User ELF: {args.output} ({len(data)} bytes)")


if __name__ == "__main__":
    main()
