#!/usr/bin/env python3
"""part_sum.py FILE — "<length>:<FNV-1a 64 in hex>", as cinder-ui's parts.rs works it out. The app is
built with this for libcinder_shape.so (CINDER_SHAPE_SUM), so it opens no other."""
import sys

data = open(sys.argv[1], "rb").read()
h = 0xCBF29CE484222325
for byte in data:
    h = (h ^ byte) * 0x100000001B3 & 0xFFFFFFFFFFFFFFFF
print(f"{len(data)}:{h:x}")
