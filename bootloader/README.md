# bootloader

The first 64 KB of the RP2350B's flash (0x10000000 to 0x1000FFFF). The boot ROM starts it; it:

1. reads seat 1's Select (SW20, GPIO13, low = pressed) 16 times over a few milliseconds;
2. held on every read, or no game in flash: reboots into the ROM's USB boot loader, the
   **RP2350** drive;
3. otherwise starts the game at 0x10010000 the way a reset would: VTOR to its vector table,
   its stack pointer, its reset vector.

"A game" means a first word that is a stack pointer in RAM and a second that is an odd address
inside 0x10010000 to 0x11000000; erased flash fails both. It never calls `embassy_rp::init()` and
puts the two blocks it touches (IO_BANK0, PADS_BANK0) back into reset, so the game starts on the
chip as the ROM left it.

Games are linked at 0x10010000 with no IMAGE_DEF (`../hal/memory.x`), and `../tools/elf2uf2.py`
refuses to write below that without `--boot-loader`, so loading a game never touches this. A UF2
built for the start of flash (anyone else's) does overwrite it: load `bb_bootloader.uf2` or a
combined UF2 again afterwards.

## Build

```
cd bootloader && cargo build --release
B=target/thumbv8m.main-none-eabihf/release/bb-bootloader
python3 ../tools/elf2uf2.py --boot-loader $B bb_bootloader.uf2               # alone
python3 ../tools/elf2uf2.py --boot-loader $B <game elf> full.uf2             # with a game, for a blank board
```

A blank board comes up as the RP2350 drive when plugged in; copy the UF2 onto it.
