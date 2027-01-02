# Monolith on NixOS

NixOS is configured declaratively, so Monolith comes as a flake instead of `install.sh`.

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
        {
          programs.monolith = {
            enable = true;
            compositor = "niri"; # niri | bedrock | hyprland | sway | mango | none
            terminal = "kitty"; # kitty | alacritty | ghostty | none
            browser = "librewolf"; # librewolf | firefox | none
            fileManager = "strata"; # strata | thunar | none
            bootAnimation.enable = true; # Plymouth boot animation (optional)
          };
        }
      ];
    };
  };
}
```

Then `sudo nixos-rebuild switch` and restart.

## What `programs.monolith.enable` does

- installs the shell (`monolith-bar`), the `monolith` command and runtime programs used by the shell
- installs the selected compositor (Bedrock is packaged by this flake), terminal, browser and file manager
- enables the selected compositor session/module when applicable (`niri` by default)
- optionally installs Monolith's niri config as `/etc/niri` (`programs.monolith.niriConfig`)
- optionally enables SDDM with Monolith's theme (`programs.monolith.loginScreen`)
- installs starter wallpapers, fonts, portals, PipeWire, NetworkManager, Bluetooth, UPower, power profiles

## Options

| Option | Default | Description |
|---|---|---|
| `programs.monolith.compositor` | `"niri"` | Main compositor/session: `niri`, `bedrock`, `hyprland`, `sway`, `mango`, `none` |
| `programs.monolith.terminal` | `"kitty"` | Terminal: `kitty`, `alacritty`, `ghostty`, `none` |
| `programs.monolith.browser` | `"librewolf"` | Browser: `librewolf`, `firefox`, `none` (`true`/`false` also accepted) |
| `programs.monolith.fileManager` | `"strata"` | File manager: `strata`, `thunar`, `none` |
| `programs.monolith.niriConfig` | `true` | Install Monolith's niri setup as `/etc/niri` (only when compositor is `niri`) |
| `programs.monolith.loginScreen` | `true` | SDDM with Monolith's theme, unless another display manager is enabled |
| `programs.monolith.wallpapers` | `true` | Starter wallpapers |
| `programs.monolith.settings` | `{ }` | Settings merged into `~/.config/monolith/next.json` at login |
| `programs.monolith.bootAnimation.enable` | `false` | Plymouth boot animation theme (generated from Monolith) |
| `programs.monolith.bootAnimation.design` | `"rise"` | `rise`, `stack`, `water`, `gates`, `prism`, `comets`, `console`, `own` |
| `programs.monolith.bootAnimation.logo` | `"nixos"` | Logo id (`auto`, `nixos`, `archlinux`, `gentoo`, ... ) |
| `programs.monolith.bootAnimation.resolution` | `"1920x1080"` | Render size (`WxH`) for the Plymouth theme |
| `programs.monolith.hyprland` | `false` | Compatibility option; prefer `compositor = "hyprland"` |
| `programs.monolith.package` | flake package | Monolith package to use |

## Notes

- Bedrock is packaged as `packages.${system}.bedrock` and can be selected with `compositor = "bedrock"`.
- On niri, Monolith's login/start flow is wired the same as before (`monolith start --login`).
- For other compositors, Monolith is installed and the session/package is enabled where NixOS supports it; compositor-specific Monolith wiring may still be done by Monolith's normal config flow.
- Updates come from the flake (`nix flake update monolith`, then rebuild).

## Check

`nix build .#checks.x86_64-linux.vm -L` (needs KVM) boots a VM with the default niri setup and verifies the shell starts.
