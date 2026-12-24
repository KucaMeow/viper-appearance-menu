"""Gives a movie the fonts of another one (both uncompressed GFX, fonts under the same ids), without Haxe:
the mod's movies take the wider fonts (Latin Extended, Greek, Cyrillic) of VIper's own menu movie.
Usage: python3 movie_fonts.py movie.gfx fonts_from.gfx"""
import struct
import sys

FONT3 = 75


def tags(d):
    o = 8 + (5 + 4 * (d[8] >> 3) + 7) // 8 + 4
    head, out = d[8:o], []
    while o < len(d):
        start, h = o, struct.unpack_from("<H", d, o)[0]
        code, length = h >> 6, h & 63
        o += 2
        if length == 63:
            length = struct.unpack_from("<I", d, o)[0]
            o += 4
        out.append((code, d[o:o + length], d[start:o + length]))
        o += length
        if code == 0:
            break
    return head, out


def main(movie, source):
    d = open(movie, "rb").read()
    fonts = {body[:2]: raw for code, body, raw in tags(open(source, "rb").read())[1] if code == FONT3}
    head, own = tags(d)
    n = sum(code == FONT3 for code, _, _ in own)
    if n != 2 or any(code == FONT3 and body[:2] not in fonts for code, body, _ in own):
        sys.exit("the two movies don't have the same fonts")
    body = head + b"".join(fonts[b[:2]] if code == FONT3 else raw for code, b, raw in own)
    open(movie, "wb").write(d[:4] + struct.pack("<I", 8 + len(body)) + body)
    print(movie, len(d), "->", 8 + len(body))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
