#!/usr/bin/env python3
# Somtum Launcher for Linux: the step from the Python launcher (1.0.x) to the new one (2.0, one program, no
# Python or GTK needed). Published as the manifest's self.linux_x64, which the Python launchers update to and
# the download page's "python3 somtum-linux-<version> install" runs. It downloads the new launcher for this
# computer (x86_64 or aarch64), checks it, puts it in its own place and starts it with the same arguments.
#
# somtum.fun is a fan-run server. It is not affiliated with ppy Pty Ltd; osu! is a trademark of ppy Pty Ltd.
import hashlib
import json
import os
import platform
import sys
import urllib.request

# 'somtum' (somtum.fun), 'dev' (blueskychan.dev) or 'fd' (freedomdive.dev rehearsal);
# the build writes the dev / fd copies with this line changed.
SERVER = 'somtum'
HOST = {'dev': 'dl.blueskychan.dev', 'fd': 'dl.freedomdive.dev'}.get(SERVER, 'dl.somtum.fun')
KEYS = {'x86_64': 'linux_x86_64', 'amd64': 'linux_x86_64', 'aarch64': 'linux_aarch64', 'arm64': 'linux_aarch64'}


def get(url):
    return urllib.request.urlopen(urllib.request.Request(url, headers={'User-Agent': 'SomtumLauncher-Bootstrap/2'}), timeout=60)


def main():
    args = sys.argv[1:]
    if args == ['refresh-install']:
        # The Python launcher runs this right after updating; the new launcher arrives on the next start.
        return 0
    key = KEYS.get(platform.machine().lower())
    if not key:
        print(f"The launcher isn't made for {platform.machine()} computers yet. Ask on our Discord.")
        return 1
    try:
        # SOMTUM_MANIFEST_URL points it elsewhere, for testing.
        with get(os.environ.get('SOMTUM_MANIFEST_URL') or f'https://{HOST}/manifest.json') as response:
            entry = (json.load(response).get('self') or {}).get(key) or {}
    except (OSError, ValueError) as e:
        print(f"Can't reach {HOST} ({e}). Check your connection and try again.")
        return 1
    if not entry.get('url'):
        print("The new launcher isn't available right now. Please try again later.")
        return 1

    me = os.path.realpath(sys.argv[0])
    part = me + '.new'
    print(f"Downloading Somtum Launcher {entry.get('version', '')}...", flush=True)
    digest = hashlib.sha256()
    try:
        with get(entry['url']) as response, open(part, 'wb') as out:
            while True:
                chunk = response.read(1 << 16)
                if not chunk:
                    break
                out.write(chunk)
                digest.update(chunk)
    except OSError as e:
        print(f'The download failed ({e}). Check your connection and try again.')
        try:
            os.remove(part)
        except OSError:
            pass
        return 1
    if (entry.get('size') and os.path.getsize(part) != entry['size']) or (
            entry.get('sha256') and digest.hexdigest() != entry['sha256']):
        os.remove(part)
        print('The download was damaged on the way. Please try again.')
        return 1
    os.chmod(part, 0o755)
    os.replace(part, me)
    os.execv(me, [me] + args)


if __name__ == '__main__':
    sys.exit(main())
