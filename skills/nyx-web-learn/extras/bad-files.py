#!/usr/bin/env python3
"""bad-files.py DIR: files an upload has to turn away.

oversize_8001x100.psd   a real PSD, wider than 8000px
gif_renamed.psd         a GIF with the wrong extension
csv_renamed.psd         text with the wrong extension
"""
import pathlib
import struct
import sys

out = pathlib.Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
w, h = 8001, 100
(out / "oversize_8001x100.psd").write_bytes(
    b"8BPS" + struct.pack(">H", 1) + bytes(6) + struct.pack(">HIIHH", 3, h, w, 8, 3)
    + struct.pack(">IIIH", 0, 0, 0, 0) + b"\xc8" * (w * h * 3))
(out / "gif_renamed.psd").write_bytes(
    b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\x00\x00\xff\xff\xff,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;")
(out / "csv_renamed.psd").write_text("id,name\n1,not a psd\n" * 20)
print(*sorted(out.glob("*.psd")), sep="\n")
