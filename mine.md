## build

pnpm --filter desktop run tauri build --bundles rpm
# Do NOT put `--` before `--bundles`: pnpm forwards it verbatim, Tauri then
# forwards everything after `--` to cargo, and cargo rejects `--bundles`.
Output: apps/desktop/src-tauri/target/release/bundle/rpm/ryoiki-tenkai-0.1.0-1.x86_64.rpm
Install it with sudo dnf install ./apps/desktop/src-tauri/target/release/bundle/rpm/ryoiki-tenkai-0.1.0-1.x86_64.rpm


## update installed RPM without remove/reinstall

Quit the running app first. Local builds use the same version (`0.1.0-1`), so use `dnf reinstall` (or `rpm --replacepkgs`) instead of removing the package:

```bash
sudo dnf reinstall --disablerepo="*" ./apps/desktop/src-tauri/target/release/bundle/rpm/ryoiki-tenkai-0.1.0-1.x86_64.rpm

# or:
sudo rpm -Uvh --replacepkgs ./apps/desktop/src-tauri/target/release/bundle/rpm/ryoiki-tenkai-0.1.0-1.x86_64.rpm
```

For a build with a bumped version, use `sudo dnf upgrade ./ryoiki-tenkai-<new-version>.rpm`.

If the app still shows the old version, check for stale running processes (the old binary can keep the single-instance lock alive):

```bash
ps -eo pid,args | grep -E 'ryoiki-tenkai|rust-transcription' | grep -v grep
pkill -f '/home/omar/\.local/bin/ryoiki-tenkai' || true
pkill -f '/home/omar/\.local/bin/rust-transcription' || true
```

Old `~/.local/bin/rust-transcription-cpu` and `~/.local/bin/rust-transcription-gpu` are stale from an older manual install; the RPM app uses `/usr/bin/rust-transcription-*`. Remove the stale ones if desired:

```bash
rm -f ~/.local/bin/rust-transcription-cpu ~/.local/bin/rust-transcription-gpu
```

Then launch the installed binary from `/usr/bin/ryoiki-tenkai` or the app menu.

## dev
pnpm --filter desktop run dev
That's the dev run (emulator flavor by default). For the dev-services flavor:
VITE_FLAVOR=dev pnpm --filter desktop run dev
Or the packaged dev build:
pnpm --filter desktop run tauri build --bundles rpm --config "src-tauri/tauri.dev.conf.json"
