# Monolith on NixOS: `programs.monolith.enable = true;` sets up what the installer sets up on other
# distros: the shell and the programs it runs, niri as the desktop (with Monolith's niri setup as the
# system's default config), sound, network, Bluetooth, power profiles, the lock screen's PAM
# service, fonts and portals. Your own ~/.config/niri/config.kdl, if you have one, is used instead of
# the default one: add  spawn-at-startup "monolith" "start" "--login"  to it then.
self:
{ config, lib, pkgs, ... }:

let
  cfg = config.programs.monolith;

  # a package by its attribute path, or nothing when this nixpkgs doesn't have it (names change
  # between releases; a renamed one is left out rather than stopping the whole system build)
  opt = path:
    let r = builtins.tryEval (lib.attrByPath (lib.splitString "." path) null pkgs);
    in if r.success && r.value != null && lib.isDerivation r.value then [ r.value ] else [ ];
  any = paths: lib.take 1 (lib.concatMap opt paths);

  # the shell's scripts (Python 3 with the modules they import)
  python = pkgs.python3.withPackages (ps: with ps; [ websockets jeepney pillow ]);

  # what the shell and its keybinds run (the installer's REQUIRED_PKGS and KEYBIND_PKGS)
  runtime = [ python ] ++ lib.concatMap opt [
    "kitty" "cava" "zbar" "songrec" "pavucontrol" "alsa-utils" "wl-clipboard" "fd" "ripgrep"
    "cliphist" "wl-clip-persist" "jq" "socat" "inotify-tools" "pamixer" "brightnessctl" "ddcutil"
    "acpi" "iw" "bluez" "libnotify" "lm_sensors" "bc" "matugen" "imagemagick" "wget" "file"
    "psmisc" "procps" "fontconfig" "ffmpeg" "unzip" "mpv" "grim" "playerctl" "satty" "slurp"
    "wmctrl" "easyeffects" "lsp-plugins" "adwaita-icon-theme" "wf-recorder" "adw-gtk3"
    "wl-gammarelay-rs" "wlsunset" "fastfetch" "nano" "zenity" "xdg-utils" "curl" "git"
    "xwayland-satellite" "swaylock" "ffmpegthumbnailer" "mission-center" "wooz"
    "libsForQt5.qt5ct" "qt6Packages.qt6ct" "qadwaitadecorations-qt6" "kdePackages.qtwayland"
    "kdePackages.breeze" "pulseaudio"
  ]
  # (Qt 5 apps on Wayland: `libsForQt5.qt5.qtwayland` is no attribute of today's nixpkgs, and was
  # left out without a word; found by evaluating the module, 2026-12-09)
  ++ any [ "libsForQt5.qtwayland" "libsForQt5.qt5.qtwayland" "qt5.qtwayland" ]
  ++ any [ "tesseract" "tesseract5" ]
  ++ any [ "thunar" "xfce.thunar" ]
  ++ any [ "tumbler" "xfce.tumbler" ]
  ++ lib.optionals cfg.browser (opt "librewolf");
in
{
  options.programs.monolith = {
    enable = lib.mkEnableOption "Monolith, the desktop shell (on niri)";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "monolith.packages.\${system}.default";
      description = "The Monolith package.";
    };

    niriConfig = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = ''
        Monolith's niri setup as the system's default niri config (/etc/niri). niri reads it when
        you have no ~/.config/niri/config.kdl of your own.
      '';
    };

    browser = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "LibreWolf, the browser Monolith's keybinds open (Mod+B).";
    };
  };

  config = lib.mkIf cfg.enable {
    programs.niri.enable = lib.mkDefault true;
    environment.etc."niri" = lib.mkIf cfg.niriConfig { source = "${cfg.package}/share/monolith/niri"; };

    environment.systemPackages = [ cfg.package ] ++ runtime;

    # the lock screen checks your password with its own PAM service (as the installer makes it)
    security.pam.services.monolith = { };
    security.polkit.enable = lib.mkDefault true;

    # sound, network, Bluetooth, batteries, power profiles: what the shell's menus control
    security.rtkit.enable = lib.mkDefault true;
    services.pipewire = {
      enable = lib.mkDefault true;
      alsa.enable = lib.mkDefault true;
      pulse.enable = lib.mkDefault true;
      wireplumber.enable = lib.mkDefault true;
    };
    networking.networkmanager.enable = lib.mkDefault true;
    hardware.bluetooth.enable = lib.mkDefault true;
    services.upower.enable = lib.mkDefault true;
    services.power-profiles-daemon.enable = lib.mkDefault true;
    services.gvfs.enable = lib.mkDefault true;
    services.tumbler.enable = lib.mkDefault true;
    hardware.i2c.enable = lib.mkDefault true; # ddcutil: external screens' brightness

    xdg.portal = {
      enable = lib.mkDefault true;
      extraPortals = [ pkgs.xdg-desktop-portal-gtk ];
    };

    fonts.fontDir.enable = lib.mkDefault true;
    fonts.packages = [ cfg.package ] ++ lib.concatMap opt [
      "jetbrains-mono" "noto-fonts" "noto-fonts-cjk-sans" "noto-fonts-color-emoji"
    ];
  };
}
