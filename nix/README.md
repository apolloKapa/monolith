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

Then `sudo nixos-rebuild switch` and restart. Monolith's login screen comes up (when you have no
other one); log in to **niri** there. Without a login screen, type `niri-session` on the console.

## What `programs.monolith.enable` does

- installs the shell (`monolith-bar`), the `monolith` command and every program the shell runs
  (the same list the installer uses on other distros), Monolith's icon pack and launcher entries
- enables niri, and makes Monolith's niri setup the system default (`/etc/niri`), with your
  system's keyboard layout (`services.xserver.xkb`)
- a login screen: SDDM with Monolith's theme, which follows your wallpaper and colours. Left out
  when GDM, greetd, ly or COSMIC's greeter is enabled, or with `programs.monolith.loginScreen = false;`
- starter wallpapers (three pictures and a live one) in `/etc/monolith/wallpapers`
- PipeWire, NetworkManager, Bluetooth, UPower, power-profiles-daemon, polkit, portals, fonts
  (each with `mkDefault`, so your own settings win)
- the lock screen's PAM service (`security.pam.services.monolith`)

## The first login

NixOS's configuration doesn't reach into your home, so what the installer does there on other
distros is done by Monolith at your first login (`monolith start --login`, which the niri setup
runs), each part once:

- Monolith's niri config is copied to `~/.config/niri`, when you have none. There it can be
  changed: Settings → Displays and → Keybinds write to it. niri takes it over at once.
- the starter wallpapers are copied to `~/Pictures/Wallpapers`, when that folder has no pictures,
  and the first one becomes your wallpaper. They're yours from then on; deleted ones don't come back.
- kitty gets Monolith's `kitty.conf` (when you have none) and fastfetch its presets.

**If you already have `~/.config/niri/config.kdl`** (niri writes one the first time it runs with
no config at all), niri uses yours, and Monolith's keys and startup line aren't in it. Either run

```sh
monolith niri-config
```

which puts Monolith's config there (yours is kept in `~/.config/niri_backup/`), or add
`spawn-at-startup "monolith" "start" "--login"` to your own.

## Options

| Option | Default | |
|---|---|---|
| `programs.monolith.niriConfig` | `true` | Monolith's niri setup as the system default (`/etc/niri`) |
| `programs.monolith.loginScreen` | `true` | SDDM with Monolith's theme, unless another display manager is on |
| `programs.monolith.wallpapers` | `true` | the starter wallpapers |
| `programs.monolith.browser` | `true` | LibreWolf, which Mod+B opens |
| `programs.monolith.fileManager` | `"strata"` | the file manager Mod+E and folders open: `"strata"` (Monolith's own), `"thunar"` or `"none"` |
| `programs.monolith.hyprland` | `false` | Hyprland too; run `monolith hyprland on` there once to make Monolith its shell |
| `programs.monolith.package` | the flake's | another build of Monolith |

## Stable NixOS

It works with the nixpkgs your system follows (`inputs.monolith.inputs.nixpkgs.follows = "nixpkgs";`),
stable ones too. Two things are different there:

- an older niri doesn't know every option of Monolith's niri config. The package asks the niri it's
  built with and leaves out what that one doesn't know (on 25.11: the blur behind one kind of window),
  instead of niri refusing the whole config.
- a program your release won't build (marked insecure, unfree or broken, as LibreWolf is on 25.11)
  is left out instead of stopping the build. Install another browser and set it in Settings → Default apps.

## Differences from other distros

- Updates come with the flake (`nix flake update monolith`, then rebuild); the shell's own update
  check is off, and `monolith install` says how to update instead of opening the installer.
- mango isn't set up by the module. Programs nixpkgs doesn't have under the expected name are
  skipped instead of failing the build.
- The HDMI scaling and "niri extras" patches (rebuilt niri) aren't offered.

## Checking it

`nix build .#checks.x86_64-linux.vm -L` (in a checkout; needs KVM) builds a whole NixOS with
nothing but `programs.monolith.enable = true` and a user, boots it in a virtual machine and checks
that the login screen logs in to niri, niri took Monolith's config, the shell started by itself,
the wallpapers and the niri config are in the home, Monolith's keys open a terminal and the
launcher, and `monolith settings`, `stop`, `start` and `restart` reach the shell. Pictures of the
screen are left in `./result`.
