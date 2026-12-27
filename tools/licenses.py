#!/usr/bin/env python3
"""Writes LICENSES.md: everything the app is made of, and under which terms."""
import json, subprocess, os, re
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
m = json.loads(subprocess.run(['cargo', 'metadata', '--format-version', '1', '--locked'], cwd=root, capture_output=True, check=True).stdout)
own = set(m['workspace_members']); t = open(os.path.join(root, 'tools', 'licenses-head.md')).read()
seen = sorted({(p['name'], p['version'], (p['license'] or 'see its source').replace('/', ' or '), p['repository'] or '') for p in m['packages'] if p['id'] not in own})
t += '\n## Rust libraries\n\nLinked into the app or used to build it, from crates.io.\n\n| Library | Version | Licence |\n| --- | --- | --- |\n' + ''.join(f'| {n} | {v} | {l} |\n' for n, v, l, r in seen)
open(os.path.join(root, 'LICENSES.md'), 'w').write(t); odd = [s for s in seen if not re.search(r'MIT|Apache|BSD|ISC|Zlib|CC0|Unlicense|MPL|BSL|Unicode|0BSD|OFL|Ubuntu', s[2])]; print(len(seen), 'libraries; look at', odd)
