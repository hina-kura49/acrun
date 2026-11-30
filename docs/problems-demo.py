"""Prepares the cache and config for docs/problems.tape.

Usage: python3 docs/problems-demo.py <demo dir>

The problem list comes from the real AtCoder Problems API (four requests, 1.5 s apart,
skipped when <demo dir>/cache already has them). The user `you` and their submissions
are made up, so the recording shows no real person's record.
"""

import json
import math
import os
import re
import sys
import time
import urllib.request

demo = sys.argv[1]
cache = os.path.join(demo, "cache")
os.makedirs(os.path.join(cache, "submissions"), exist_ok=True)
os.makedirs(os.path.join(demo, "cfg"), exist_ok=True)
os.makedirs(os.path.join(demo, "work"), exist_ok=True)

for name in ["merged-problems.json", "contests.json", "problem-models.json", "contest-problem.json"]:
    path = os.path.join(cache, name)
    if not os.path.exists(path):
        req = urllib.request.Request(
            f"https://kenkoooo.com/atcoder/resources/{name}",
            headers={"User-Agent": "acrun-demo (+https://github.com/hina-kura49/acrun)"},
        )
        with urllib.request.urlopen(req) as res, open(path, "wb") as out:
            out.write(res.read())
        time.sleep(1.5)
    os.utime(path)  # fresh, so acrun does not download again while recording

problems = json.load(open(os.path.join(cache, "merged-problems.json")))
models = json.load(open(os.path.join(cache, "problem-models.json")))


def difficulty(pid):
    d = models.get(pid, {}).get("difficulty")
    if d is None:
        return None
    return round(d) if d >= 400 else round(400 / math.exp((400 - d) / 400))


subs = []
for n, p in enumerate(sorted(problems, key=lambda p: p["id"])):
    m = re.fullmatch(r"abc(\d+)_([a-z]+)", p["id"])
    d = difficulty(p["id"])
    if not m or d is None or not 150 <= int(m.group(1)) <= 486:
        continue
    if d < 800 or (d < 1200 and n % 4 == 0) or (d < 1600 and n % 11 == 0):
        result = "AC"
    elif d < 1600 and n % 5 == 0:
        result = "WA"
    else:
        continue
    subs.append({"id": n, "epoch_second": 1_700_000_000 + n, "problem_id": p["id"], "result": result})

with open(os.path.join(cache, "submissions", "you.json"), "w") as f:
    json.dump({"fetched_at": int(time.time()), "submissions": subs}, f)
with open(os.path.join(demo, "cfg", "config.toml"), "w") as f:
    f.write('default_language = "python"\natcoder_user = "you"\n\n[languages.python]\nfile = "main.py"\nrun = "python3 {file}"\n')
print(f"{len(subs)} made-up submissions for `you` in {cache}")
