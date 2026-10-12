{
  description = "Spell Ledger: a terminal companion for writing correct British English";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    crane.url = "github:ipetkov/crane";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      crane,
      rust-overlay,
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems =
        f:
        nixpkgs.lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            }
          )
        );

      # Everything that depends on `pkgs`, built once per system.
      project =
        pkgs:
        let
          inherit (pkgs) lib;
          # Latest stable; Cargo.toml's rust-version (1.88) is the floor.
          toolchain = pkgs.rust-bin.stable.latest.default.override {
            extensions = [
              "rust-src"
              "rust-analyzer"
              "clippy"
              "rustfmt"
            ];
          };
          craneLib = (crane.mkLib pkgs).overrideToolchain (_: toolchain);

          # Cargo sources plus the other files the build and tests read:
          # SQL migrations (include_str!) and insta snapshots.
          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              (craneLib.fileset.commonCargoSources ./.)
              (lib.fileset.fileFilter (file: file.hasExt "sql" || file.hasExt "snap") ./crates)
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
            toolchain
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
          fmt = p.craneLib.cargoFmt { inherit (p) src; pname = "spell"; };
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

      devShells = forAllSystems (
        pkgs:
        let
          p = project pkgs;
        in
        {
          default = pkgs.mkShell {
            packages = [
              p.toolchain # rustc, cargo, clippy, rustfmt, rust-analyzer
              pkgs.cargo-nextest
              pkgs.sqlite
              # Text-to-speech for Listen mode (M7).
              pkgs.espeak-ng
              # The Piper engine is `piper-tts` (`piper` in nixpkgs is a gaming-mouse tool).
              # Left out for now: its closure is 3.6 GiB (torch, triton). Uncomment for M7.
              # pkgs.piper-tts
            ];
          };
        }
      );
    };
}
