{
  description = "memo: notes and todos in workspaces, synced peer to peer";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    home-manager = {
      url = "github:nix-community/home-manager";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      home-manager,
      rust-overlay,
    }:
    let
      forAllSystems =
        f:
        nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" ] (
          system: f nixpkgs.legacyPackages.${system}
        );

      version = (nixpkgs.lib.importTOML ./Cargo.toml).workspace.package.version;

      crate =
        pkgs: pname: bin: extra:
        pkgs.rustPlatform.buildRustPackage (
          {
            inherit pname;
            inherit version;
            src = nixpkgs.lib.fileset.toSource {
              root = ./.;
              fileset = nixpkgs.lib.fileset.unions [
                ./Cargo.toml
                ./Cargo.lock
                ./core
                ./cli
                ./tokens
                ./registry
                ./agent
                ./device-id
                ./bindings
              ];
            };
            cargoLock.lockFile = ./Cargo.lock;
            cargoBuildFlags = [
              "-p"
              pname
            ];
            cargoTestFlags = [
              "-p"
              pname
            ];
            nativeBuildInputs = [ pkgs.pkg-config ];
            buildInputs = [
              pkgs.sqlite
              pkgs.aws-lc
            ];
            nativeCheckInputs = [
              pkgs.syncthing
              pkgs.dbus
              pkgs.cacert
            ];
            TZDIR = "${pkgs.tzdata}/share/zoneinfo";
            meta.mainProgram = bin;
          }
          // extra
        );
      desktop =
        pkgs:
        import ./nix/desktop.nix {
          inherit pkgs version;
          rust =
            (import nixpkgs {
              inherit (pkgs.stdenv.hostPlatform) system;
              overlays = [ rust-overlay.overlays.default ];
            }).rust-bin.beta.latest.default;
          src = nixpkgs.lib.fileset.toSource {
            root = ./.;
            fileset = nixpkgs.lib.fileset.unions [
              ./Cargo.toml
              ./core
              ./tokens
              ./desktop
            ];
          };
        };
      android =
        pkgs:
        import ./nix/android.nix {
          inherit nixpkgs rust-overlay;
          system = pkgs.stdenv.hostPlatform.system;
        };
    in
    {
      homeManagerModules.default = import ./nix/home-manager.nix self.packages;

      packages = forAllSystems (
        pkgs:
        let
          registry = crate pkgs "memo-registry" "memo-registry" { };
          agent = crate pkgs "memo-agent" "memo-agent" { };
        in
        {
          memo = crate pkgs "memo-cli" "memo" { };
          memo-registry = registry;
          memo-agent = agent;
          memo-desktop = (desktop pkgs).package;
          memo-ffi = crate pkgs "memo-ffi" "uniffi-bindgen" {
            cargoBuildFlags = [
              "-p"
              "memo-ffi"
              "-p"
              "uniffi-bindgen"
            ];
            postInstall = ''
              mkdir -p $out/include
              cp ${self}/bindings/ffi/include/memo.h $out/include/
            '';
          };
          noctalia-plugin =
            let
              src = nixpkgs.lib.fileset.toSource {
                root = ./.;
                fileset = nixpkgs.lib.fileset.unions [
                  ./frontends/noctalia/memo
                  ./tokens/gen/memo_tokens.luau
                ];
              };
            in
            pkgs.runCommand "memo-noctalia-plugin-${version}" { } ''
              mkdir -p $out
              cp -rL ${src}/frontends/noctalia/memo $out/memo
              chmod -R u+w $out/memo
              sed -i 's/^version = .*/version = "${version}"/' $out/memo/plugin.toml
            '';
          registry-image = pkgs.dockerTools.buildLayeredImage {
            name = "memo-registry";
            tag = "latest";
            contents = [ registry ];
            config = {
              Entrypoint = [ "${registry}/bin/memo-registry" ];
              Env = [ "MEMO_REGISTRY_DB=/data/registry.db" ];
              ExposedPorts = {
                "8080/tcp" = { };
                "8081/tcp" = { };
              };
              Volumes."/data" = { };
              User = "65534:65534";
            };
          };
          agent-image = pkgs.dockerTools.buildLayeredImage {
            name = "memo-agent";
            tag = "latest";
            contents = [
              agent
              pkgs.cacert
              pkgs.tzdata
            ];
            config = {
              Entrypoint = [ "${agent}/bin/memo-agent" ];
              Cmd = [
                "--config"
                "/config/agent.toml"
              ];
              Env = [
                "XDG_STATE_HOME=/state"
                "SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt"
                "TZDIR=${pkgs.tzdata}/share/zoneinfo"
              ];
              Volumes."/state" = { };
              User = "65534:65534";
            };
          };
        }
        // pkgs.lib.optionalAttrs (pkgs.stdenv.hostPlatform.system == "x86_64-linux") {
          syncthing-android = (android pkgs).syncthing;
        }
      );

      checks = forAllSystems (
        pkgs:
        import ./nix/checks.nix {
          inherit pkgs home-manager;
          module = self.homeManagerModules.default;
          packages = self.packages.${pkgs.stdenv.hostPlatform.system};
        }
      );

      devShells = forAllSystems (
        pkgs:
        {
          default = pkgs.mkShell {
            packages = with pkgs; [
              cargo
              rustc
              clippy
              rustfmt
              rust-analyzer
              pkg-config
              sqlite
              syncthing
              dbus
            ];
          };
          desktop = (desktop pkgs).shell;
        }
        // pkgs.lib.optionalAttrs (pkgs.stdenv.hostPlatform.system == "x86_64-linux") {
          android = (android pkgs).shell;
          android-build = (android pkgs).buildShell;
        }
      );
    };
}
