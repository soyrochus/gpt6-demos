"""Generate deterministic performance fixtures. Usage: python generate.py N E output.graphjson"""
import argparse
import json
from pathlib import Path
import random

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("nodes", type=int)
parser.add_argument("edges", type=int)
parser.add_argument("output", type=Path)
args = parser.parse_args()
if not 1 <= args.nodes <= 100000 or not 0 <= args.edges <= 400000:
    parser.error("node or edge count outside GraphJSON limits")
rng = random.Random(20261204)
def string(value):
    return {"type": "string", "value": value}

nodes = [{"id": f"n{i}", "labels": ["Service" if i % 4 else "Domain"],
          "properties": {"name": string(f"Group {i // 12} · {i % 12}")}}
         for i in range(args.nodes)]
edges = []
for i in range(args.edges):
    # Two disconnected regions, local clusters, hubs and occasional bridges.
    source = rng.randrange(args.nodes)
    size = max(1, args.nodes // 2)
    region = (source // size) * size
    cluster = region + ((source - region) // 12) * 12
    target = region if i % 9 == 0 else rng.randrange(cluster, min(args.nodes, cluster + 12, region + size))
    edges.append({"id": f"e{i}", "source": f"n{source}", "target": f"n{target}",
                  "relationship": "USES", "directed": True,
                  "properties": {"weight": {"type": "f64", "value": float(i % 7)}}})
with args.output.open("x", encoding="utf-8") as file:
    json.dump({"format": "constellation.graphjson", "version": 1,
               "graph": {"properties": {}, "nodes": nodes, "edges": edges}}, file, ensure_ascii=False)
    file.write("\n")
