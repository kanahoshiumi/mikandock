# Generate the mikandock Windows icon using only Python's standard library.
import math
import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent

def rounded(x, y, left, top, right, bottom, radius):
    if not (left <= x <= right and top <= y <= bottom):
        return False
    dx = max(left + radius - x, 0, x - (right - radius))
    dy = max(top + radius - y, 0, y - (bottom - radius))
    return dx * dx + dy * dy <= radius * radius

def pixel(x, y):
    if not rounded(x, y, 0.035, 0.035, 0.965, 0.965, 0.22):
        return (0, 0, 0, 0)
    color = (238, 111 + int(24 * (1-y)), 31, 255)
    if rounded(x, y, 0.14, 0.22, 0.86, 0.80, 0.10):
        color = (87, 45, 29, 255)
    for row in range(2):
        for col in range(3):
            left, top = 0.205 + col * 0.205, 0.285 + row * 0.225
            if rounded(x, y, left, top, left + 0.175, top + 0.175, 0.035):
                color = (255, 239, 212, 255)
    return color

def chunk(kind, data):
    return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data) & 0xffffffff)

def png(n):
    scale = 4
    data = bytearray()
    for y in range(n):
        data.append(0)
        for x in range(n):
            samples = [pixel((x+(sx+.5)/scale)/n, (y+(sy+.5)/scale)/n)
                       for sy in range(scale) for sx in range(scale)]
            alpha = sum(p[3] for p in samples)
            rgb = [round(sum(p[c]*p[3] for p in samples)/alpha) if alpha else 0 for c in range(3)]
            data.extend((*rgb, round(alpha / len(samples))))
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', n,n,8,6,0,0,0))
            + chunk(b'IDAT', zlib.compress(data,9)) + chunk(b'IEND', b''))

sizes = (16, 24, 32, 48, 64, 128, 256)
images = [png(n) for n in sizes]
offset = 6 + 16 * len(images)
entries = bytearray()
for n, image in zip(sizes, images):
    entries.extend(struct.pack('<BBBBHHII', n % 256,n % 256,0,0,1,32,len(image),offset))
    offset += len(image)
(ROOT / 'mikandock.ico').write_bytes(struct.pack('<HHH', 0,1,len(images)) + entries + b''.join(images))
(ROOT / 'mikandock.png').write_bytes(images[-1])
