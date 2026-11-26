# Writes the Dig demo's crates (site/public/demos/crates.js) from src/dig.rs, so the
# site shuffles through exactly the crates the app has, each as [name, place, region,
# family, era], the era worked out as dig.rs's `era` does. Run it after crates change.
import json, os, re

here = os.path.dirname(os.path.abspath(__file__))
rs = open(os.path.join(here, "..", "..", "src", "dig.rs"), encoding="utf-8").read()


def era(place, now):
    if now:
        return 6
    m = re.search(r"\d{4}", place)
    year = int(m.group()) if m else 0
    for e, until in enumerate((1970, 1980, 1990, 2000, 2010)):
        if year < until:
            return e
    return 5


crates = []
for kind, name, place, region, family in re.findall(r'^\s+([cn])\("([^"]+)", "([^"]+)", (\d+), (\d+),', rs, re.M):
    crates.append([name, place, int(region), int(family), era(place, kind == "n")])


def names(key):
    return json.loads(re.search(r"pub const " + key + r": \[&str; \d+\] = (\[.*?\]);", rs).group(1))


out = {"regions": names("REGIONS"), "families": names("FAMILIES"), "eras": names("ERAS"), "crates": crates}
path = os.path.join(here, "..", "public", "demos", "crates.js")
with open(path, "w", encoding="utf-8") as f:
    f.write("// Written by site/tools/crates.py from src/dig.rs: the app's crates. Don't edit by hand.\nexport default ")
    json.dump(out, f, ensure_ascii=False, separators=(",", ":"))
    f.write(";\n")
print(len(crates), "crates")
