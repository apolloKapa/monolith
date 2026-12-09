{
  description = "Monolith: a desktop shell for niri, Hyprland and mango";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      each = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = each (pkgs: rec {
        monolith = pkgs.callPackage ./nix/package.nix { src = self; };
        default = monolith;
      });

      overlays.default = final: _prev: {
        monolith = final.callPackage ./nix/package.nix { src = self; };
      };

      nixosModules.default = import ./nix/module.nix self;
      nixosModules.monolith = self.nixosModules.default;
    };
}
