# Monolith on NixOS

NixOS is configured declaratively, so Monolith comes as a flake there instead of through
`install.sh` (which refuses to run on NixOS and points here).

```nix
# flake.nix of your system
{
  inputs.monolith.url = "github:apolloKapa/monolith";

  outputs = { nixpkgs, monolith, ... }: {
    nixosConfigurations.my-pc = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        ./configuration.nix
        monolith.nixosModules.default
        { programs.monolith.enable = true; }
      ];
    };
  };
}
```

Then `sudo nixos-rebuild switch`, log out, and pick **niri** at the login screen.

## What `programs.monolith.enable` does

- installs the shell (`monolith-bar`), the `monolith` command and every program the shell runs
  (the same list the installer uses on other distros)
- enables niri, and makes Monolith's niri setup the system default (`/etc/niri`). If you already have
  `~/.config/niri/config.kdl`, niri uses yours: add `spawn-at-startup "monolith" "start" "--login"`
  to it. Turn the default off with `programs.monolith.niriConfig = false;`
- PipeWire, NetworkManager, Bluetooth, UPower, power-profiles-daemon, polkit, portals, fonts
  (each with `mkDefault`, so your own settings win)
- the lock screen's PAM service (`security.pam.services.monolith`)

Options: `programs.monolith.package`, `programs.monolith.niriConfig`, `programs.monolith.browser`
(LibreWolf for Mod+B, default on).

## Differences from other distros

- Updates come with the flake (`nix flake update monolith`, then rebuild); the shell's own update
  check is off when it runs from the Nix store.
- Hyprland and mango aren't set up by the module (niri only). Programs nixpkgs doesn't have under
  the expected name are skipped instead of failing the build.
- The SDDM login theme isn't installed; any display manager that offers niri's session works.

## Status

The package builds (`nix build .#monolith`) and a whole NixOS system with `programs.monolith.enable = true`
evaluates, on nixos-unstable. It hasn't been booted on a real NixOS machine yet. Reports welcome.
