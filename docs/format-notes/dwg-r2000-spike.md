# DWG R2000 (AC1015) spike

Status: **blocked, not started.** The spike needs one small AC1015 drawing, and none is in the repository or the upload folder yet (`/mnt/project-files/uploads/.incoming` is empty as of 2026-12-07).

## What the spike must produce
1. Read the file header by hand against the ODA spec: version string, image seeker, codepage, section locator records.
2. Walk the object map (MC delta encoding, per-page CRC) and record the first ten object offsets.
3. Write up every point where the spec is ambiguous or where the file disagrees with it, in this file.
4. Record realistic sizes for P2.2 to P2.8.

## Blockers
- No AC1015 sample. naahmed09 has said he will send the reference application `.dwg` files; they will need a matching DXF export of the same drawing.
- The ODA specification is not in the repository. It must be obtained and its license checked before its text is quoted here. Implementation notes must cite section numbers, not copy text.

## Done so far
- P2.1 bit stream primitives in `crates/mcad-dwg/src/bits.rs`, covering B, BB, BS, BL, BD, RC, RS, RL, RD, MC, MS, BT, BE, TV and the handle header. Round-trip tests at random bit offsets are in `crates/mcad-dwg/tests/bits.rs`.
- Encodings for BS, BL, BD, MC, MS, BT and BE follow the public DWG bit-coding conventions as we understand them. Each is checked by round trip only, and BL/BD code 3 is treated as an error. None of them is checked yet against a real drawing.
