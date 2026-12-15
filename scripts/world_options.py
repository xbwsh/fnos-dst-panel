"""Regenerate the PC options catalog from an installed DST scripts.zip (765779)."""
from pathlib import Path
import hashlib
import re
import sys
import zipfile

archive = Path(sys.argv[1])
print(hashlib.sha256(archive.read_bytes()).hexdigest())
with zipfile.ZipFile(archive) as z:
    source = z.read("scripts/map/customize.lua").decode("utf-8-sig")
    po = z.read("scripts/languages/chinese_s.po").decode("utf-8-sig").replace("\r", "")
strings = dict(re.findall(r'msgctxt "(STRINGS\.[^"]+)"\nmsgid ".*?"\nmsgstr "(.*?)"', po))
def label(key):
    if key not in strings:
        print("missing", key)
    return strings.get(key, key.split(".")[-1])

# Read only literal data. Exclude console branches and commented-out options.
source = re.sub(r'if IsNotConsole\(\) then(.*?)\nelse.*?\nend', r'\1', source, flags=re.S)
source = re.sub(r'if IsPS4\(\) then.*?\nelse(.*?)\nend', r'\1', source, flags=re.S)
source = re.sub(r'--[^\n]*','',source)
desc = {}
for key, body in re.findall(r'(\w+_descriptions|autodetect)\s*=\s*\{(.*?)\n\s*\}', source.replace('local ocean_worldgen_frequency_descriptions = {}',''), re.S):
    choices = re.findall(r'text\s*=\s*([^,\n]+),\s*data\s*=\s*"([^"]+)"',body)
    if choices:
        desc[key] = [(v,''.join(label(x) for x in re.findall(r'STRINGS\.\w+(?:\.\w+)*',k))) for k,v in choices]
        assert len(choices)==body.count("data ="),key
desc["ocean_worldgen_frequency_descriptions"] = [("ocean_"+k,v) for k,v in desc["worldgen_frequency_descriptions"]]
desc["tasksets.GetGenTaskLists"] = [("default","标准"),("classic","经典")]
desc["startlocations.GetGenStartLocations"] = [("default","标准"),("plus","加强"),("darkness","黑暗")]
order = {}
rows = []
for kind, table in (("gen","WORLDGEN_GROUP"),("rule","WORLDSETTINGS_GROUP")):
    section=source.split("local "+table+" = {")[1].split("\n}")[0]
    for line in section.splitlines():
        line=line.strip()
        match=re.match(r'\["(\w+)"\]\s*=\s*\{$',line)
        if match:
            group=match[1]
            default=None
        elif m := re.match(r'order\s*=\s*(\d+)',line):
            group_order=int(m[1])
        elif line.startswith('text = STRINGS.UI.SANDBOXMENU.'):
            group_name=label(line.split()[2].rstrip(','))
        elif line.startswith("desc = "):
            default=line.split()[2].rstrip(',')
        elif "image =" in line:
            key, val=re.search(r'\["(\w+)"\]\s*=\s*\{value\s*=\s*"([^"]+)"',line).groups()
            scope=re.search(r'world\s*=\s*\{([^}]+)\}',line)
            worlds=scope[1] if scope else '"forest","cave"'
            mask="".join(a for a,w in [('M','forest'),('C','cave')] if w in worlds)
            if "master_controlled = true" in line or key in ("task_set","start_location"):
                mask="M"
            if "master_sync = true" in line:
                mask="S"
            name=label("STRINGS.UI.CUSTOMIZATIONSCREEN."+key.upper())
            selection=re.search(r'desc\s*=\s*([\w.]+)',line)
            choices=desc[selection[1] if selection else default]
            if val not in dict(choices):
                print('default absent',key,val,choices)
            item=re.search(r'\border\s*=\s*(\d+)',line)
            order[key]=(kind,group_order,int(item[1]) if item else 9999,name)
            rows.append((kind,group_name,mask,key,name,val,*(k+":"+v for k,v in choices)))
rows.sort(key=lambda row:order[row[3]])
assert len(rows)>=200 and len(set(x[3] for x in rows))==len(rows)
for row in rows:
    assert len(row)>=8 and all(x and not re.search(r'[\n\t<>$\\' + chr(96) + ']',x) for x in row), row
    assert all(re.fullmatch(r'[a-z0-9_| ]+:[^:]+',x) for x in row[6:]), row
print(len(rows),sum('C' in x[2] for x in rows),sum(x[2]!='C' for x in rows))
Path(__file__).resolve().parents[1].joinpath('web/world.tsv').write_bytes(('\n'.join('\t'.join(x) for x in rows)+'\n').encode())
