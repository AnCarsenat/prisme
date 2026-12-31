# tools/g2/storage — Pr1sme's files on the NAND (install-design §10.5)

**Untested on hardware. Critical path.** After a NAND boot, `/var/lib/pr1sme` (the home folder, the
exam store, custom apps) is a UBIFS volume on blocks **512..4095**, so the files survive Off, RESET
and power cuts. A RAM boot keeps everything in RAM (its device tree has no NAND).

| | |
|---|---|
| `tests/qemu-storage-test.sh` | on QEMU (`tools/image/build.sh qemu-nandstorage`, `nandsim`, four boots with the storage dumped and replayed between them): the kernel's window 512..4095, nothing attached without `PRISME_BOOT=nand`, the first boot's format, the files after a power cut, a foreign region refused |
| `tests/qemu/` | the test image's kernel fragment, init, post-build and `mtd-storagetest` (window probes, the replay) |

The parts: the NAND boot tree and the kernel patch in
[`platform/nand/g2-write-window`](../../../platform/nand/g2-write-window); the kernel fragment, BusyBox
fragment and `S10pr1sme-storage` in [`tools/image/external/board/g2`](../../image/external/board/g2);
the install's `--storage auto|keep|wipe` in [`tools/g2/osinstall`](../osinstall/README.md); the rules
in `tools/g2/check` (`Kind::Storage`).
