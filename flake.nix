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
              (lib.fileset.fileFilter (file: file.hasExt "sql" || file.hasExt "snap" || file.hasExt "pack" || file.hasExt "dic") ./crates)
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

          # Open English WordNet, pinned. Unpacked at build time: the app has no gzip.
          wordnet = pkgs.fetchurl {
            url = "https://github.com/globalwordnet/english-wordnet/releases/download/2025-edition/english-wordnet-2025.xml.gz";
            hash = "sha256-nKbR3Ldfgi/dZmF/fZ2kgUKs443VRNatXi/soWdK0/4=";
          };

          # Example sentences, pinned by revision, fetched at build time only.
          # Tatoeba (CC BY 2.0 FR): all languages, one `lang<TAB>text` line each.
          tatoeba = pkgs.fetchurl {
            url = "https://huggingface.co/datasets/loretoparisi/tatoeba-sentences/resolve/af87ac826a01c8ce7aaed0015c8710cee48007bc/sentences.csv";
            hash = "sha256-JPjomq+gQylBeGfxDrTReTOVDnafw1QmgFCmhbVkC/k=";
          };
          # Leipzig English news 2024 (CC BY-NC 4.0): non-commercial only, so never
          # ship this (or a lex.db built with it) in anything sold.
          leipzig = pkgs.fetchurl {
            url = "https://huggingface.co/datasets/Texttechnologylab/leipzig-corpora-collection/resolve/a55babd48ff0ddcad904fcdea089fc59f1ef2128/news_2024_1M/eng-00000-of-00001.parquet";
            hash = "sha256-5PaHlp7CP8UKNPj/ObaFZZdrkRulNuqqQ2URF6GLQGI=";
          };

          # lex.db, the dictionary data, built from its sources by `spell data build`:
          # the British word lists (Hunspell en_GB, expanded with unmunch), VarCon,
          # WordNet, the British hyphenation patterns and the example sentences. The app
          # opens it read-only. duckdb only reads the parquet file here; the app never uses it.
          spell-data = pkgs.runCommand "spell-data" { nativeBuildInputs = [ pkgs.duckdb ]; } ''
            export HOME=$TMPDIR
            mkdir in
            ise=${pkgs.hunspellDicts.en_GB-ise}/share/hunspell
            ize=${pkgs.hunspellDicts.en_GB-ize}/share/hunspell
            unmunch=${lib.getBin pkgs.hunspell}/bin/unmunch
            $unmunch $ise/en_GB.dic $ise/en_GB.aff > in/en_GB-ise.txt 2> /dev/null
            $unmunch $ize/en_GB.dic $ize/en_GB.aff > in/en_GB-ize.txt 2> /dev/null
            cp $ise/en_GB.aff in/en_GB-ise.aff
            cp ${pkgs.scowl.src}/varcon/varcon.txt in/
            gunzip -c ${wordnet} > in/english-wordnet-2025.xml
            cp ${pkgs.hyphenDicts.en_GB}/share/hyphen/hyph_en_GB.dic in/
            awk -F'\t' '$1 == "eng" { print $2 }' ${tatoeba} > in/tatoeba-eng.txt
            duckdb -list -noheader -c \
              "select replace(text, chr(10), ' ') from '${leipzig}'" > in/leipzig-eng.txt
            mkdir -p $out
            ${spell}/bin/spell data build in --out $out/lex.db
          '';

          # The package: `spell` with SPELL_DATA_DIR pointing at spell-data, so
          # everything works with no setup. An SPELL_DATA_DIR already set wins.
          # espeak-ng goes at the end of PATH, so speech always works and an
          # espeak-ng of my own comes first. Piper isn't here: it pulls in torch.
          spell-wrapped = pkgs.symlinkJoin {
            name = "spell-${commonArgs.version}";
            paths = [ spell ];
            nativeBuildInputs = [ pkgs.makeWrapper ];
            postBuild = ''
              wrapProgram $out/bin/spell --set-default SPELL_DATA_DIR ${spell-data} \
                --suffix PATH : ${pkgs.lib.makeBinPath [ pkgs.espeak-ng ]}
            '';
            meta.mainProgram = "spell";
          };
        in
        {
          inherit
            craneLib
            src
            commonArgs
            cargoArtifacts
            spell
            spell-data
            spell-wrapped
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
          default = p.spell-wrapped;
          spell = p.spell-wrapped;
          spell-unwrapped = p.spell;
          inherit (p) spell-data;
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
