# DWG AC1032 container and objects

Fixture: `tests/corpus/dwg/drawing-sample-ac1032.dwg` (manifest entry `dwg/drawing-sample-ac1032.dwg`), with `drawing-sample-ac1032-export.dxf` as the reference.
Producer: the reference application-family application, header AC1032.
Sources: the public ODA Open Design Specification for .dwg files, and the experiments below. No proprietary binaries and no GPL source were used.

## Observations that the specification text leaves unclear
- The data page header has no decompressed-size field in the place a reader expects. Field 3 is the compressed size and field 4 the on-disk page size. The decompressed length of a page is the section's maximum page size (0x7400), or what remains of the section.
- Long-run lengths in the LZ77 stream are zero or more 0x00 bytes (255 each) followed by one byte. The literal-run form adds 0x0F first and 3 last. The `0x10` and `0x20` opcodes add 9 and 0x21.
- For AC1032 objects, the byte size after `MS` does not include the handle-stream-size byte(s) that follow it. The handle stream starts `handle_bits` before the end counted from after those bytes. The handle-stream size is an unsigned modular char, not a signed one.
- The string stream (UTF-16, one `BS` length then code units) ends right before the handle stream. A flag bit sits just before the handle stream. The 16 bits before the flag give the stream's size in bits.
- LAYER (type 51) in this file: after the common fields come a `BS` (0 here), the flag word `BS` (0x03F0 for layer 0), and a colour as `BS` index, `BL` RGB (0xC2000007: top byte marks an index colour, low byte is the index), and a flags byte. The flag bits for off, frozen and locked are not yet confirmed; they need a sample with such layers.

## Not yet confirmed (need samples)
CIRCLE, ARC, POINT, TEXT, LWPOLYLINE, INSERT and blocks, layer state flags, other versions (AC1027, AC1024, AC1018, AC1021), templates.

## Writing (observed from the sample, used by `write.rs`)
- Object CRC: CRC-16, polynomial 0xA001 reflected, initial value 0xC0C1, over the `MS` size, the handle-size byte(s) and the data; stored little-endian after the object. Objects are contiguous from byte 4 of `AcDb:AcDbObjects`.
- The handle-stream bit count in each object includes the zero bits that pad the object to a byte, so the handle stream is right-aligned to the object's end. The flag bit for the string stream sits immediately before the handle stream.
- `AcDb:Handles` pages: big-endian size (including its own 2 bytes), pairs of (unsigned modular handle delta, signed modular offset delta), big-endian CRC-16 over size and data; a final empty page `00 02` plus its CRC ends the section.
- Data page header (32 bytes, masked with `0x4164536B ^ page address`): type, section number, compressed size, page size on disk, start offset, 0, header checksum, data checksum. The data checksum is the Adler-style checksum (seed 0) of the compressed bytes; the header checksum uses the data checksum as its seed over the header with both checksum words zeroed. System pages checksum their 20-byte header (checksum word zeroed) plus the compressed data.
- Next free handle ("handle seed"): a copy as a 32-bit value in `AcDb:AuxHeader`, and one as a handle reference (code 0, two bytes) in `AcDb:Header`, whose section ends with a CRC-16 (little-endian) over the size field and data. In the sample the seed is 0x275 while the DXF export says 0x27E.
- Model space's block header lists its entities in its handle stream, with their count in the main stream (a `BL` after seven flag bits). The layer table control lists layers the same way.
