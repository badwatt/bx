# bx

[![CI](https://github.com/badwatt/bx/actions/workflows/ci.yml/badge.svg)](https://github.com/badwatt/bx/actions/workflows/ci.yml)

A [Blood](https://blood-lang.org/) port of [rx](https://github.com/badwatt/rx) for updating a NixOS machine from a Git flake. Targets x86-64 and arm64 Linux. Requires Git, Nix with flakes enabled, and sudo for activation and cleanup.

## Preview first

```sh
nix run github:badwatt/bx -- --dry-run -y --repo ~/.dotfiles --hostname laptop
```

Without `--dry-run`, bx asks before starting. The default pipeline pulls with `--ff-only`, checks for changes, offers to stage them, builds the system as your user, activates it and prunes old generations. The default is to keep 10. `--update` enables the flake update; `--diff` compares closures before activation and after cleanup.

> [!WARNING]
> `-y` accepts both prompts, including staging untracked files. Only run bx on a trusted flake. Cleanup runs `nix store gc` system-wide. Declining staging stops the workflow, but does not undo a pull or update.

```sh
bx --help
bx -u -d -j 4 -c 2                 # update inputs, compare closures, limit builds
bx --only rebuild -- --offline     # skip pull, staging and cleanup
bx --only cleanup --keep 12        # prune and collect garbage
bx --rollback                      # activate the previous available generation
bx --rollback-to 42 --dry-run -y   # preview a specific rollback
```

`--only` selects steps in pipeline order. `--update-command` runs in the repo root, splits on whitespace and never invokes a shell. `--` forwards remaining arguments verbatim to `nix build`. The [manual](bx.1) covers specialisations, bootloader flags and exit statuses.

## Install and develop

```sh
git clone https://github.com/badwatt/bx.git
cd bx
nix build --no-link --print-out-paths
nix flake check
nix develop
blood check && blood lint && blood test
blood build --release -o bx
python3 tests/integration.py
```

For declarative installation, add `inputs.bx.url = "github:badwatt/bx";` and include `inputs.bx.packages.${pkgs.system}.default` in `environment.systemPackages`. The flake installs `man bx` and Bash, Zsh and Fish completions. Use `--no-link` for development builds because Blood rejects a `result` symlink at the package root.

CI verifies the compiler archive, checks the code and tests the release binary on both architectures. Integration tests use an isolated `PATH` and temporary fixtures. They do not switch a running machine.

## Differences from rx

- `--rom=true` uses a Blood renderer for Nix internal JSON, including build messages and timed `NH_ROM_LOG` recordings. It does not reproduce ROM's interactive dashboard or historical estimates. Set `--rom=false` for native Nix output.
- `--diff` uses `nix store diff-closures` instead of linking dix. `--diff=full` also prints every removed and added store path.
- Previews use placeholders for unavailable builds and previous generations. They may probe the systemd version but never invoke sudo.
