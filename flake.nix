{
  description = "Monolith: a desktop shell for Wayland compositors";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      each = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = each (pkgs: rec {
        bedrock = pkgs.callPackage ./nix/bedrock.nix { };
        monolith = pkgs.callPackage ./nix/package.nix { };
        # Monolith's file manager (programs.monolith.fileManager = "strata", the default)
        strata = pkgs.callPackage ./nix/strata.nix { };
        default = monolith;
      });

      overlays.default = final: _prev: {
        bedrock = final.callPackage ./nix/bedrock.nix { };
        monolith = final.callPackage ./nix/package.nix { };
        strata = final.callPackage ./nix/strata.nix { };
      };

      # a whole NixOS with Monolith, booted in a virtual machine (nix/test.nix)
      checks.x86_64-linux.vm = import ./nix/test.nix {
        pkgs = nixpkgs.legacyPackages.x86_64-linux;
        inherit self;
      };

      nixosModules.default = import ./nix/module.nix self;
      nixosModules.monolith = self.nixosModules.default;
    };
}
