#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Build a small reproducible IBSP fixture with two spawns, lift, door and teleport."""
import itertools
from pathlib import Path
import struct
import sys
import zipfile

lumps = [bytearray() for _ in range(17)]
def record(lump, fmt, *values):
    lumps[lump].extend(struct.pack("<" + fmt, *values))

def box(low, high, visible=True, inline=True):
    brush = len(lumps[8]) // 12
    first_face = len(lumps[13]) // 104
    record(8, "3i", len(lumps[9]) // 8, 6, 0)
    for axis, sign in itertools.product(range(3), (-1, 1)):
        normal = [0, 0, 0]
        normal[axis] = sign
        edge = high[axis] if sign == 1 else low[axis]
        record(9, "2i", len(lumps[2]) // 16, 0)
        record(2, "4f", *normal, sign * edge)
        if not visible:
            continue
        vertex = len(lumps[10]) // 44
        index = len(lumps[11]) // 4
        for u, v in [(0,0), (1,0), (1,1), (0,1)]:
            xyz = list(low)
            xyz[axis] = edge
            for side, bit in [((axis+1)%3,u), ((axis+2)%3,v)]:
                xyz[side] = high[side] if bit else low[side]
            record(10, "10f4B", *xyz, u, v, 0, 0, *normal, 225, 225, 225, 255)
        indices = [0,2,1,0,3,2] if sign == 1 else [0,1,2,0,2,3]
        record(11, "6i", *indices)
        record(13, "8i72x", 0,-1,1,vertex,4,index,6,-1)
    if inline:
        record(7, "6f4i", *low,*high,first_face,6 if visible else 0,brush,1)

record(1, "64sii", b"textures/test/floor", 0, 1)
# Two jambs form a passage over the lift at the point where the walkers cross.
box((-400,-200,-48), (400,200,0), inline=False)
box((-12,-95,0), (12,-72,120), inline=False)
box((-12,72,0), (12,85,120), inline=False)
duel = "--duel" in sys.argv[2:]
if duel:
    box((240,-200,0), (250,200,120), inline=False)
record(7, "6f4i", -400,-200,-48,400,200,120,0,24 if duel else 18,0,4 if duel else 3)
box((-60,-64,40), (60,64,48))
box((-24,90,0), (24,108,80))
box((260,-75,0), (302,75,72), visible=False)
entities = [
    dict(classname="worldspawn",message="Lift Court"),
    dict(classname="info_player_deathmatch",origin="-180 0 42",angle="0"),
    dict(classname="info_player_deathmatch",origin="180 0 42",angle="180"),
    dict(classname="func_plat",model="*1",height="48",speed="12",wait="0.5"),
    dict(classname="func_door",model="*2",angle="0",speed="18",height="48"),
    dict(classname="trigger_teleport",model="*3",target="return"),
    dict(classname="target_position",targetname="return",origin="-230 0 30"),
]
if duel:
    for i, x in [(1,-180),(2,180)]:
        entities[i]["origin"] = f"{x} -135 42"
    entities.append(dict(classname="weapon_railgun",origin="-180 -135 32"))
if "--rocket" in sys.argv[2:]:
    entities.append(dict(classname="weapon_rocketlauncher",origin="-180 0 32"))
lumps[0] = ("".join("{\n" + "".join(f'"{k}" "{v}"\n' for k,v in e.items()) + "}\n" for e in entities) + "\0").encode()
header = bytearray(b"IBSP" + struct.pack("<i",46))
offset = 144
for data in lumps:
    header.extend(struct.pack("<ii",offset,len(data)))
    offset += len(data)
source = Path(__file__).resolve().parents[1] / "assets/source/textures/base_floor/metfloor1.jpg"
with zipfile.ZipFile(sys.argv[1],"w",zipfile.ZIP_DEFLATED) as pk3:
    pk3.writestr("maps/lift-court.bsp", header + b"".join(lumps))
    pk3.write(source,"textures/test/floor.jpg")
