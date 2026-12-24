"""Prints a compact comparison of result files: python summarize.py <dir>"""
import json, pathlib, sys

runs = {p.stem: json.loads(p.read_text("utf-8")) for p in sorted(pathlib.Path(sys.argv[1]).glob("*.json"))}
for name, run in runs.items():
    print(f"== {name}: completed={run['completed']}, last probe {run['lastProbe'] or '-'}")
    print("   reached network:", run["networkHits"])
    print("   privileged calls:", run["privilegedCalls"])
    print("   results:", run["results"])
    print("   identities:", sorted({m["identity"] for m in run["messages"]}))
probes = {}
for name, run in runs.items():
    for m in run["messages"]:
        if m["body"].get("type") == "probe":
            probes.setdefault(m["body"]["name"], {})[name] = m["body"]["state"]
        elif "globals" in m["body"]:
            print(name, m["body"]["globals"])
for probe, by_run in probes.items():
    print(f"{probe}\n" + "\n".join(f"    {r}: {s}" for r, s in by_run.items()))
