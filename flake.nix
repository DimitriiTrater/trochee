# Modified by DimitriiTrater for Trochee, a fork of iamb.
{
  description = "trochee";
  nixConfig.bash-prompt = "[nix-develop]$ ";

  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    crane.url = "github:ipetkov/crane";
    fenix = {
      url = "github:nix-community/fenix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = {
    self,
    nixpkgs,
    crane,
    flake-utils,
    fenix,
    ...
  }:
    flake-utils.lib.eachDefaultSystem (
      system: let
        pkgs = nixpkgs.legacyPackages.${system};
        inherit (pkgs) lib;

        rustToolchain = fenix.packages.${system}.fromToolchainFile {
          file = ./rust-toolchain.toml;
          # When the file changes, this hash must be updated.
          sha256 = "sha256-h+t2xTBz5yt2YIO+1VMIIGlCU7gyp2LYOFvaV1nwOXU=";
        };

        # Nightly toolchain for rustfmt (pinned to current flake lock)
        # Note that the github CI uses "current nightly" for formatting, it 's not pinned.
        rustNightly = fenix.packages.${system}.latest;

        craneLib = (crane.mkLib pkgs).overrideToolchain rustToolchain;
        craneLibNightly = (crane.mkLib pkgs).overrideToolchain rustNightly.toolchain;

        src = lib.fileset.toSource {
          root = ./.;
          fileset = lib.fileset.unions [
            (craneLib.fileset.commonCargoSources ./.)
            ./src/windows/welcome.md
            ./themes
            ./LICENSE
            ./config.example.toml
            ./config.full.toml

            ./docs/trochee.1
            ./docs/trochee.5
            ./docs/trochee.svg
            ./docs/trochee.metainfo.xml
            ./trochee.desktop
          ];
        };

        commonArgs = rec {
          inherit src;
          strictDeps = true;
          dontUseCmakeConfigure = true;
          nativeBuildInputs = [ pkgs.cmake ]
            ++ lib.optionals (!pkgs.stdenv.hostPlatform.isx86_64) [ pkgs.rustPlatform.bindgenHook ];
          pname = "trochee";
          version = self.shortRev or self.dirtyShortRev;

          VERGEN_GIT_SHA = version;
        };

        # Build *just* the cargo dependencies, so we can reuse
        # all of that work (e.g. via cachix) when running in CI
        cargoArtifacts = craneLib.buildDepsOnly commonArgs;

        # Build the actual crate
        trochee = craneLib.buildPackage (commonArgs // {
          inherit cargoArtifacts;

          nativeBuildInputs = commonArgs.nativeBuildInputs ++ [ pkgs.installShellFiles ]
            ++ lib.optionals pkgs.stdenv.isLinux [ pkgs.makeWrapper ];
          postInstall = ''
            mkdir -p completions
            ./target/release/trochee --completions zsh > completions/_trochee
            ./target/release/trochee --completions bash > completions/trochee.bash
            ./target/release/trochee --completions fish > completions/trochee.fish
            installShellCompletion --cmd trochee completions/*

            installManPage $src/docs/trochee.{1,5}
            install -D $src/docs/trochee.svg -t $out/share/icons/hicolor/scalable/apps
            install -D $src/docs/trochee.metainfo.xml $out/share/metainfo/io.github.DimitriiTrater.trochee.metainfo.xml
            install -D $src/trochee.desktop -t $out/share/applications
            install -Dm644 $src/LICENSE -t $out/share/licenses/trochee
            install -Dm644 $src/config.{example,full}.toml -t $out/share/trochee
            install -Dm644 $src/themes/*.toml -t $out/share/trochee/themes
          '' + lib.optionalString pkgs.stdenv.isLinux ''
            wrapProgram "$out/bin/trochee" \
              --prefix LD_LIBRARY_PATH : "${lib.makeLibraryPath [ pkgs.alsa-lib pkgs.libpulseaudio ]}"
          '';

          meta = {
            description = "Terminal Matrix client with one-to-one audio calls";
            mainProgram = "trochee";
            homepage = "https://github.com/DimitriiTrater/trochee";
            license = lib.licenses.asl20;
          };
        });
      in
      {
        checks = {
          # Build the crate as part of `nix flake check`
          inherit trochee;

          trochee-clippy = craneLib.cargoClippy (commonArgs
            // {
              inherit cargoArtifacts;
              cargoClippyExtraArgs = "--all-targets -- --deny warnings";
            });

          trochee-fmt = craneLibNightly.cargoFmt {
            inherit src;
          };

          trochee-nextest = craneLib.cargoNextest (commonArgs
            // {
              inherit cargoArtifacts;
              partitions = 1;
              partitionType = "count";
            });
        };

        packages.default = trochee;

        apps.default = flake-utils.lib.mkApp {
          drv = trochee;
        };

        devShells.default = craneLib.devShell {
          # Inherit inputs from checks
          checks = self.checks.${system};

          packages = with pkgs; [
            cargo-tarpaulin
            cargo-watch
            sqlite
          ];

          shellHook = ''
            # Prepend nightly rustfmt to PATH.
            export PATH="${rustNightly.rustfmt}/bin:$PATH"
          '';
        };
      }
    );
}
