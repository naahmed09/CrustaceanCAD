# DWG AC1032 container and objects

Fixture: `tests/corpus/dwg/drawing-sample-ac1032.dwg` (manifest entry `dwg/drawing-sample-ac1032.dwg`), with `drawing-sample-ac1032-export.dxf` as the reference.
Producer: AutoCAD-family application, header AC1032.
Sources: the public ODA Open Design Specification for .dwg files, and the experiments below. No Autodesk binaries and no GPL source were used.

## Observations that the specification text leaves unclear
- The data page header has no decompressed-size field in the place a reader expects. Field 3 is the compressed size and field 4 the on-disk page size. The decompressed length of a page is the section's maximum page size (0x7400), or what remains of the section.
- Long-run lengths in the LZ77 stream are zero or more 0x00 bytes (255 each) followed by one byte. The literal-run form adds 0x0F first and 3 last. The `0x10` and `0x20` opcodes add 9 and 0x21.
- For AC1032 objects, the byte size after `MS` does not include the handle-stream-size byte(s) that follow it. The handle stream starts `handle_bits` before the end counted from after those bytes. The handle-stream size is an unsigned modular char, not a signed one.
- The string stream (UTF-16, one `BS` length then code units) ends right before the handle stream. A flag bit sits just before the handle stream. The 16 bits before the flag give the stream's size in bits.
- LAYER (type 51) in this file: after the common fields come a `BS` (0 here), the flag word `BS` (0x03F0 for layer 0), and a colour as `BS` index, `BL` RGB (0xC2000007: top byte marks an index colour, low byte is the index), and a flags byte. The flag bits for off, frozen and locked are not yet confirmed; they need a sample with such layers.

## Not yet confirmed (need samples)
CIRCLE, ARC, POINT, TEXT, LWPOLYLINE, INSERT and blocks, layer state flags, other versions (AC1027, AC1024, AC1018, AC1021), templates.
