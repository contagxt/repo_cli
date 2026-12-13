# repo

`repo` links external git repositories into a workspace using small `.repo` manifests. It is a single Rust binary; the previous TypeScript implementation is preserved at tag `ts-v0.1.1`.

## Install

Linux x86_64:

```sh
curl -fsSL https://raw.githubusercontent.com/contagxt/repo_cli/main/install.sh | sh
```

Or install a specific version:

```sh
curl -fsSL https://raw.githubusercontent.com/contagxt/repo_cli/main/install.sh | sh -s -- v0.2.0
```

Set `REPO_INSTALL_DIR` to change the install location.

## Commands

```text
repo get <remote> [-l <path>] [-s <path>]... [-u] [-m <file.repo>]
repo get <file.repo> [<file.repo>...] [-u] [-R]
repo get [-u] [-R]
repo help
repo version
```

The first positional argument after `get` decides the mode:

- ends with `.repo`: replay manifests
- anything else: git remote to reference, written to `<name>.repo`

Global options: `-v/--verbose`, `-V/--version`, `-h/--help`.

### `get` options

| Option | Meaning |
| --- | --- |
| `-l, --local <path>` | Checkout directory. Omit for the shared cache. `.` and `..` are invalid. |
| `-s, --symlink <path>` | Create a symlink to the checkout. Repeatable. |
| `-m, --manifest <file>` | Manifest path; must end in `.repo`. Parent directories are created. |
| `-u, --update` | Fast-forward existing checkouts and store the flag in the manifest. |
| `-R, --recursive` | Replay `.repo` files in subdirectories too. |
| `-f, --force` | Replace an existing real file or directory at a symlink path. |

### Examples

```sh
repo get https://github.com/example/tools.git
repo get https://github.com/example/tools.git -l ./tools -m ./config/tools.repo
repo get https://github.com/example/skills.git/skills/pdf \
  -s .agents/skills/pdf -s .claude/skills/pdf
repo get tools.repo
repo get -R
```

## Manifest format

```yaml
# Managed by repo - https://github.com/contagxt/repo_cli

remote: https://github.com/user/repo.git@main/sub/path
local: ./repo
symlink: ./sub-path
flags: update
```

`remote` is required. `local` is the checkout path relative to the manifest directory; absent means the shared cache. `symlink` is repeatable. `flags: update` fast-forwards on every replay.

GitHub SSH aliases such as `git@github-user:owner/repo.git` are stored as portable `git@github.com:owner/repo.git` URLs. Configure Git `insteadOf` rules on each machine to select the right key by owner path.

## Environment

| Variable | Default | Purpose |
| --- | --- | --- |
| `REPO_CACHE_ROOT` | `~/.contagxt/repos` | Shared checkout cache |
| `REPO_VERBOSE` | `0` | `1` prints debug output |

## Platform support

- Linux: supported; x86_64 release artifact is built by CI.
- macOS: supported by source build; release artifacts will be added later.
- Windows: supported by source build. Creating symlinks may require Developer Mode or Administrator privileges. Windows release artifacts will be added later.

`git` must be available in `PATH`.

## Development

```sh
cargo test
cargo build --release
```

CI runs `cargo test --release`. Pushing a `v*` tag builds `repo-linux-x86_64` and publishes it as a GitHub release asset.
