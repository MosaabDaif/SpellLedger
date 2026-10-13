{
  description = "Spell Ledger: a terminal companion for writing correct British English";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    crane.url = "github:ipetkov/crane";
  };

  outputs =
    {
      self,
      nixpkgs,
      crane,
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f (import nixpkgs { inherit system; }));

      # Everything that depends on `pkgs`, built once per system.
      project =
        pkgs:
        let
          inherit (pkgs) lib;
          # nixpkgs' own Rust (1.98 at the time of writing). Cargo.toml's rust-version
          # (1.88) is the declared floor; clippy's incompatible_msrv lint guards it.
          craneLib = crane.mkLib pkgs;

          # Cargo sources plus the other files the build and tests read:
          # SQL migrations and the built-in packs (include_str!), and insta snapshots.
          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              (craneLib.fileset.commonCargoSources ./.)
              (lib.fileset.fileFilter (file: file.hasExt "sql" || file.hasExt "snap" || file.hasExt "pack") ./crates)
            ];
          };

          commonArgs = {
            inherit src;
            pname = "spell";
            version = (lib.importTOML ./Cargo.toml).workspace.package.version;
            strictDeps = true;
          };

          # Dependencies alone, so changing our code doesn't rebuild them.
          cargoArtifacts = craneLib.buildDepsOnly commonArgs;

          spell = craneLib.buildPackage (
            commonArgs
            // {
              inherit cargoArtifacts;
              cargoExtraArgs = "--locked --package spell";
              # Tests run in `checks` with nextest.
              doCheck = false;
              meta.mainProgram = "spell";
            }
          );
        in
        {
          inherit
            craneLib
            src
            commonArgs
            cargoArtifacts
            spell
            ;
        };
    in
    {
      packages = forAllSystems (
        pkgs:
        let
          p = project pkgs;
        in
        {
          default = p.spell;
          spell = p.spell;
        }
      );

      checks = forAllSystems (
        pkgs:
        let
          p = project pkgs;
        in
        {
          inherit (p) spell;
          fmt = p.craneLib.cargoFmt {
            inherit (p) src;
            pname = "spell";
          };
          clippy = p.craneLib.cargoClippy (
            p.commonArgs
            // {
              inherit (p) cargoArtifacts;
              cargoClippyExtraArgs = "--all-targets -- --deny warnings";
            }
          );
          tests = p.craneLib.cargoNextest (
            p.commonArgs
            // {
              inherit (p) cargoArtifacts;
              # Fail on snapshot mismatches instead of writing .snap.new files.
              CI = "true";
            }
          );
        }
      );

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          packages = [
            pkgs.rustc
            pkgs.cargo
            pkgs.clippy
            pkgs.rustfmt
            pkgs.rust-analyzer
            pkgs.cargo-nextest
            pkgs.sqlite
            # Text-to-speech for Listen mode (M7).
            pkgs.espeak-ng
            # The Piper engine is `piper-tts` (`piper` in nixpkgs is a gaming-mouse tool).
            # Left out for now: its closure is 3.6 GiB (torch, triton). Uncomment for M7.
            # pkgs.piper-tts
          ];
          # rust-analyzer needs the standard library's source.
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
        };
      });
    };
}
