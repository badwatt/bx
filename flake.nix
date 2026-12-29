{
  description = "bx — NixOS updates in Blood";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      lib = nixpkgs.lib;
      each = lib.genAttrs [
        "x86_64-linux"
        "aarch64-linux"
      ];
      field =
        key: builtins.head (builtins.match ".*${key}: \"([^\"]+)\".*" (builtins.readFile ./package.blood));
      tools =
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          arm = system == "aarch64-linux";
          arch = if arm then "arm64" else "x86_64";
          blood = pkgs.stdenvNoCC.mkDerivation rec {
            pname = "blood";
            version = field "toolchain";
            src = pkgs.fetchurl {
              url = "https://github.com/anomalyco/blood/releases/download/v${version}/blood-${version}-linux-${arch}.tar.gz";
              hash =
                if arm then
                  "sha256-Xft1E8lRuAaqMsr2wr/t79B+UJVxY0Yk9fJwYq0hmHA="
                else
                  "sha256-SNhVlUCDERKuNdVpnbmQ7sUXZWbu6OOsKVBf005iweY=";
            };
            sourceRoot = ".";
            nativeBuildInputs = [ pkgs.autoPatchelfHook ];
            installPhase = ''
              mkdir -p $out/bin
              cp -r blood blood-dev std-store share $out/bin/
              mkdir -p $out/share/licenses/blood
              cp LICENSE *LICENSE.txt THIRD-PARTY-NOTICES.md $out/share/licenses/blood/
            '';
          };
        in
        [
          blood
          # Blood prefers clang-N, which bypasses Nix's CRT flags if clang-unwrapped is on PATH.
          (pkgs.runCommand "blood-clang" { } ''
            mkdir -p $out/bin
            ln -s ${pkgs.clang}/bin/clang $out/bin/clang
          '')
          pkgs.python3
        ];
    in
    {
      packages = each (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          bridge = pkgs.rustPlatform.buildRustPackage {
            pname = "bx-bridge";
            version = field "version";
            src = ./bridge;
            cargoLock.lockFile = ./bridge/Cargo.lock;
            # nixpkgs forces system SQLite during cargoSetup; the static archive must include it.
            preBuild = "export LIBSQLITE3_SYS_USE_PKG_CONFIG=0";
            installPhase = ''
              install -Dm644 target/${pkgs.stdenv.hostPlatform.rust.rustcTarget}/release/libbx_bridge.a $out/lib/libbx_bridge.a
            '';
          };
        in
        rec {
          inherit bridge;
          default = bx;
          bx = pkgs.stdenvNoCC.mkDerivation {
            pname = "bx";
            version = field "version";
            src = self;
            nativeBuildInputs = tools system ++ [ pkgs.installShellFiles ];
            BLOOD_CPU = "generic";
            buildPhase = ''
              export HOME=$TMPDIR/home
              mkdir -p "$HOME" native
              cp ${bridge}/lib/libbx_bridge.a native/
              blood check
              blood lint
              blood test
              blood build --release -o bx
            '';
            doCheck = true;
            checkPhase = "python3 tests/integration.py";
            installPhase = ''
              install -Dm755 bx $out/bin/bx
              installManPage bx.1
              install -Dm644 THIRD_PARTY_NOTICES.md $out/share/doc/bx/THIRD_PARTY_NOTICES.md
              installShellCompletion --cmd bx --bash <(./bx --completions bash) --fish <(./bx --completions fish) --zsh <(./bx --completions zsh)
            '';
            meta.mainProgram = "bx";
            meta.license = lib.licenses.gpl3Only;
          };
        }
      );
      checks = each (system: {
        default = self.packages.${system}.bx;
      });
      devShells = each (system: {
        default = nixpkgs.legacyPackages.${system}.mkShell {
          packages = tools system ++ (with nixpkgs.legacyPackages.${system}; [ actionlint cargo rustc clippy rustfmt ]);
        };
      });
    };
}
