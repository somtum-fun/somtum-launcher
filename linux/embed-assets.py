#!/usr/bin/env python3
# Puts linux/assets/*.png into linux/somtum (between "# BEGIN ASSETS" and "# END ASSETS"), so the launcher
# stays one file. Run it after changing an image: python3 linux/embed-assets.py
import base64
import os
import re

here = os.path.dirname(os.path.abspath(__file__))
names = sorted(f[:-4] for f in os.listdir(os.path.join(here, 'assets')) if f.endswith('.png'))
lines = ['ASSETS = {']
for name in names:
    with open(os.path.join(here, 'assets', name + '.png'), 'rb') as f:
        data = base64.b64encode(f.read()).decode()
    lines.append(f"    '{name}': (")
    lines += [f"        '{data[i:i + 100]}'" for i in range(0, len(data), 100)]
    lines.append('    ),')
lines.append('}')

script = os.path.join(here, 'somtum')
with open(script) as f:
    text = f.read()
text, count = re.subn(r'(?s)(# BEGIN ASSETS\n).*?(# END ASSETS\n)', lambda m: m.group(1) + '\n'.join(lines) + '\n' + m.group(2), text)
assert count == 1, 'markers not found'
with open(script, 'w') as f:
    f.write(text)
print(f'{len(names)} images in {script}')
