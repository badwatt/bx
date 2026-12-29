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
make test
```

For declarative installation, add `inputs.bx.url = "github:badwatt/bx";` and include `inputs.bx.packages.${pkgs.system}.default` in `environment.systemPackages`. The flake installs `man bx` and Bash, Zsh and Fish completions. Use `--no-link` for development builds because Blood rejects a `result` symlink at the package root.

CI verifies the compiler archive, checks the code and tests the release binary on both architectures. Integration tests use an isolated `PATH` and temporary fixtures. They do not switch a running machine.

## Embedded ROM and dix

Blood owns argument parsing, the workflow, child processes and recording. `make bridge` builds the [Rust static library](bridge/) that Blood links through [four C ABI functions](native.blood). Run it before using `blood` directly and after changing Rust code. The flake builds the same archive with locked dependencies. Neither `rom` nor `dix` needs to be on `PATH`. See [third-party notices](THIRD_PARTY_NOTICES.md).

- `--rom=true` streams Nix internal JSON into ROM's dashboard, with build history and a plain final report when redirected. Set `NH_ROM_LOG` to record timed JSON lines. `--rom=false` leaves stderr untouched.
- `--diff` compares snapshots using dix and its SQLite store backend. `--diff=full` includes entries hidden by the default report.
- Previews use placeholders for unavailable builds and previous generations. They may probe the systemd version but never invoke sudo.
