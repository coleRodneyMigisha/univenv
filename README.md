# univenv

One shared store of Python packages for every project on this computer. Each package version is kept once in
`~/univenv/store`; a project's `.venv` holds only a `.pth` file that points at the versions it uses, and
packages nobody has imported for 30 days are archived. JavaScript and Rust projects can be tracked too.

## Install

```bash
cargo install --path . --offline
univenv init
cp systemd/univenv-gc.service systemd/univenv-gc.timer ~/.config/systemd/user/
systemctl --user daemon-reload && systemctl --user enable --now univenv-gc.timer
```

## Commands

| Command | What it does |
|---|---|
| `univenv scan <venv>` | list what a venv contains |
| `univenv init` | create `~/univenv` |
| `univenv new <dir>` / `add <pkg>` / `remove <pkg>` / `sync` | projects |
| `univenv ls`, `ls --pods`, `why <pkg>` | what is where, idle days, who uses which version |
| `univenv gc` / `restore` / `purge` | warn at 25 idle days, archive at 30, bring back, delete for good |
| `univenv adopt <venv>` | convert an existing venv in place, with automatic rollback |
| `univenv doctor [--verify]` / `stats` / `forget` | health checks, file hashes, space report |
| `univenv adopt <project folder>` | start tracking a JavaScript or Rust project (no cleaning yet) |
| `univenv ls --tracked` / `--pins` | the tracked projects, their build folder size and idle days |
| `univenv pin` / `unpin` | mark a tracked project as never to be cleaned |
| `--lang <python\|javascript\|rust>` | say the language when the files do not |

## Where things live

`~/univenv/store` (pods), `archive`, `usage` (last-import markers), `config.toml`, `projects.toml`, `tracked.toml`.

## Known limitations

| Limitation | Why | What to do |
|---|---|---|
| A venv that another venv borrows from (a `.pth` pointing at its site-packages) must not be adopted | Python does not read `.pth` files inside folders added by a `.pth` file, so the borrower loses the packages | check for such files before adopting |
| `univenv sync` on an adopted venv re-resolves its pinned versions through uv | adopted packages came from pip, not uv's cache | use `univenv restore` offline, `sync --online` when connected |
| `pip install` inside an adopted venv puts the package in the venv, not the store | adopted venvs keep their pip | use `univenv new` and `add` for new projects |
| A program killed with `kill -9` does not record its imports | the hook runs at normal exit | the next normal run records them |
| Data files outside site-packages are not moved into pods | pods hold only importable code | they stay in the venv |
| `abi3` wheels are not shared across Python versions | deliberately conservative | small waste, never a wrong binary |
| Packages without a RECORD file cannot be adopted | RECORD is the only safe list of a package's files | reinstall them with uv |
