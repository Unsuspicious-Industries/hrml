{
  description = "xrml — the HRML static site generator (eXtensible Rust Markup Language)";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs { inherit system; };
      lib = pkgs.lib;
    in
    {
      packages.${system} = let
        xrml = with pkgs; rustPlatform.buildRustPackage {
          pname = "xrml";
          version = "0.1.0";
          src = ./.;

          # Cargo.lock is tracked and has no git dependencies, so the crate
          # tarball is vendored straight from the lockfile. No outputHashes and
          # no hash override needed; a re-lock bump is the whole change.
          cargoLock.lockFile = ./Cargo.lock;

          # The unit tests read templates from the `usi` git submodule, which is
          # not fetched for a source build of this flake. They say nothing about
          # the binary, so skip them rather than fail the build on a submodule
          # this flake does not need.
          doCheck = false;

          meta = with lib; {
            description = "Static-site generator and server for the HRML templating language";
            license = licenses.mit;
            mainProgram = "xrml";
          };
        };
      in {
        inherit xrml;
        default = xrml;
      };

      apps.${system} = {
        default = {
          type = "app";
          program = "${self.packages.${system}.xrml}/bin/xrml";
        };
        pics = {
          type = "app";
          meta.description = "Build a project and capture page screenshots with pinned Chromium";
          program = "${pkgs.writeShellScript "xrml-pics" ''
            set -eu
            export PLAYWRIGHT_CORE=${pkgs.playwright-driver}
            export PLAYWRIGHT_BROWSERS_PATH=${pkgs.playwright-driver.browsers-chromium}
            export XRML_BIN=${self.packages.${system}.xrml}/bin/xrml
            export XRML_VERSION=${self.packages.${system}.xrml.version}
            exec ${pkgs.nodejs}/bin/node ${self}/tools/pics.cjs "$@"
          ''}";
        };
      };

      devShells.${system}.default = pkgs.mkShell {
        inputsFrom = [ self.packages.${system}.xrml ];
      };
    };
}
