"""시험에만 쓰는 아주 작은 폰트 tiny.ttf를 만든다. 글자는 모두 네모다.

사용법: python make.py
"""

import struct
from pathlib import Path

CHARS = sorted(" 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz가나다")
EM, WIDTH = 1000, 600


def box(i: int) -> bytes:
    """네모 하나. 글자마다 높이가 달라 서로 다른 글자인지 알 수 있다."""
    x0, y0, x1, y1 = 50, 0, 550, 300 + i * 6
    head = struct.pack(">hhhhh", 1, x0, y0, x1, y1)
    dx, dy = (x0, 0, x1 - x0, 0), (y0, y1 - y0, 0, y0 - y1)
    return head + struct.pack(">HH4B4h4h", 3, 0, 1, 1, 1, 1, *dx, *dy) + b"\0\0"


glyphs = [box(0)] + [b"" if c == " " else box(i + 1) for i, c in enumerate(CHARS)]
glyphs = [g + b"\0" * (-len(g) % 4) for g in glyphs]
offsets = [sum(map(len, glyphs[:i])) for i in range(len(glyphs) + 1)]

segments = [(ord(c), i + 1) for i, c in enumerate(CHARS)] + [(0xFFFF, 0)]
n = len(segments)
power = n.bit_length() - 1
codes = [c for c, _ in segments]
deltas = [(g - c) % 65536 if g else 1 for c, g in segments]
arrays = struct.pack(f">{n}HH{n}H{n}H{n}H", *codes, 0, *codes, *deltas, *[0] * n)
search = (2 << power, power, 2 * n - (2 << power))
cmap4 = struct.pack(">7H", 4, 14 + len(arrays), 0, 2 * n, *search) + arrays

TEXT = {
    0x409: {
        0: "Copyright 2026 The Tiny Test Project Authors",
        1: "Tiny Test",
        2: "Regular",
        3: "Tiny Test 1",
        4: "Tiny Test Regular",
        5: "Version 1.000",
        6: "TinyTest-Regular",
        13: "This Font Software is licensed under the SIL Open Font License, Version 1.1.",
        14: "https://openfontlicense.org",
    },
    0x412: {1: "작은 시험", 2: "보통"},
}
records, strings = b"", b""
for lang, texts in TEXT.items():
    for key, text in texts.items():
        raw = text.encode("utf-16-be")
        records += struct.pack(">6H", 3, 1, lang, key, len(raw), len(strings))
        strings += raw
count = len(records) // 12

os2 = struct.pack(">HhHHH", 4, WIDTH, 400, 5, 0) + struct.pack(">10hh", *[0] * 11) + b"\0" * 10
os2 += struct.pack(">4L", 1, 0, 0, 0) + b"TEST" + struct.pack(">HHH", 0x40, 32, ord("다"))
os2 += struct.pack(">hhhHH", 800, -200, 0, 800, 200) + struct.pack(">LL", 1, 0)
os2 += struct.pack(">hhHHH", 300, 600, 0, 32, 1)

tables = {
    b"OS/2": os2,
    b"cmap": struct.pack(">HHHHL", 0, 1, 3, 1, 12) + cmap4,
    b"glyf": b"".join(glyphs),
    b"head": struct.pack(">LLLLHHQQ4hHHhhh", 0x10000, 0x10000, 0, 0x5F0F3CF5, 3, EM, 0, 0, 0, 0, 600, 800, 0, 8, 2, 1, 0),
    b"hhea": struct.pack(">LhhhHhhh8hH", 0x10000, 800, -200, 0, WIDTH, 0, 0, 550, 1, *[0] * 7, len(glyphs)),
    b"hmtx": b"".join(struct.pack(">Hh", WIDTH, 50 if g else 0) for g in glyphs),
    b"loca": struct.pack(f">{len(offsets)}L", *offsets),
    b"maxp": struct.pack(">LH13H", 0x10000, len(glyphs), 4, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0),
    b"name": struct.pack(">HHH", 0, count, 6 + len(records)) + records + strings,
    b"post": struct.pack(">LLhhLLLLL", 0x30000, 0, -100, 50, 0, 0, 0, 0, 0),
}


def total(data: bytes) -> int:
    data += b"\0" * (-len(data) % 4)
    return sum(struct.unpack(f">{len(data) // 4}L", data)) % 2**32


power = len(tables).bit_length() - 1
start = 12 + 16 * len(tables)
head = struct.pack(">LHHHH", 0x10000, len(tables), 16 << power, power, 16 * len(tables) - (16 << power))
body = b""
for tag, data in tables.items():
    head += tag + struct.pack(">LLL", total(data), start + len(body), len(data))
    body += data + b"\0" * (-len(data) % 4)
font = bytearray(head + body)
at = start + font[start:].index(struct.pack(">L", 0x5F0F3CF5)) - 4
font[at : at + 4] = struct.pack(">L", (0xB1B0AFBA - total(bytes(font))) % 2**32)
Path(__file__).with_name("tiny.ttf").write_bytes(font)
