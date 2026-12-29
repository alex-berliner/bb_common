#!/usr/bin/env python3
"""ELF -> UF2 for the RP2350 (family RP2350_ARM_S, 0xe48bff59).

The elf2uf2-rs on this machine knows only the RP2040's family, which the RP2350's boot
loader ignores. Writes every loadable segment's file bytes at its load (flash) address,
256 bytes a block, as the UF2 spec and rp2350 datasheet 5.5 describe.

Flash is split (mega_blastoise's crates/ref_bootloader): the boot loader owns 0x10000000-0x1000FFFF, applications
start at 0x10010000. By default a block below 0x10010000 is refused, so an application UF2 can
never overwrite the boot loader. --boot-loader allows them, for the boot loader's own UF2 and
for a combined one (boot loader and application in one file, for a blank board); the boot loader
must then stay below 0x10010000 and the inputs must not overlap.

Usage: tools/elf2uf2.py [--boot-loader] <elf> [<elf> ...] <out.uf2>
"""
import struct
import sys

FAMILY_RP2350_ARM_S = 0xE48BFF59
FLASH_START, FLASH_END = 0x10000000, 0x11000000  # 16 MB, the board's GD25Q128
APP_START = 0x10010000  # the boot loader's 64 KB end here


def segments(elf: bytes):
    assert elf[:4] == b"\x7fELF" and elf[4] == 1 and elf[5] == 1, "need a 32-bit little-endian ELF"
    phoff, = struct.unpack_from("<I", elf, 0x1C)
    phentsize, phnum = struct.unpack_from("<HH", elf, 0x2A)
    for i in range(phnum):
        p_type, p_offset, _vaddr, p_paddr, p_filesz = struct.unpack_from("<IIIII", elf, phoff + i * phentsize)
        if p_type == 1 and p_filesz:  # PT_LOAD with bytes in the file
            yield p_paddr, elf[p_offset:p_offset + p_filesz]


def main(args: list[str]) -> None:
    boot_loader = "--boot-loader" in args
    args = [a for a in args if a != "--boot-loader"]
    if len(args) < 2:
        sys.exit(__doc__)
    *srcs, dst = args
    pages: dict[int, bytearray] = {}
    owner: dict[int, str] = {}
    for src in srcs:
        for addr, data in segments(open(src, "rb").read()):
            end = addr + len(data)
            if not (FLASH_START <= addr and end <= FLASH_END):
                sys.exit(f"{src}: segment at 0x{addr:08x} (+{len(data)}) is outside flash")
            if addr < APP_START and not boot_loader:
                sys.exit(f"{src}: segment at 0x{addr:08x} is in the boot loader's 64 KB (below 0x{APP_START:08x}); "
                         "an application must be linked at 0x10010000 (memory.x). --boot-loader allows it.")
            if addr < APP_START < end:
                sys.exit(f"{src}: segment 0x{addr:08x}-0x{end:08x} crosses 0x{APP_START:08x}: the boot loader outgrew 64 KB")
            for i, byte in enumerate(data):
                a = addr + i
                page = a & ~0xFF
                if owner.setdefault(page, src) != src:
                    sys.exit(f"{src} and {owner[page]} both write flash page 0x{page:08x}")
                pages.setdefault(page, bytearray(256))[a & 0xFF] = byte
    out = bytearray()
    order = sorted(pages)
    for n, page in enumerate(order):
        block = struct.pack("<IIIIIIII", 0x0A324655, 0x9E5D5157, 0x00002000, page, 256, n, len(order), FAMILY_RP2350_ARM_S)
        block += bytes(pages[page]) + bytes(476 - 256) + struct.pack("<I", 0x0AB16F30)
        assert len(block) == 512
        out += block
    open(dst, "wb").write(out)
    print(f"{dst}: {len(order)} blocks, 0x{order[0]:08x} to 0x{order[-1] + 256:08x}")


if __name__ == "__main__":
    main(sys.argv[1:])
