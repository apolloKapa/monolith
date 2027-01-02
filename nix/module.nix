# Monolith on NixOS: `programs.monolith.enable = true;` sets up what the installer sets up on other
# distros: the shell and the programs it runs, the chosen compositor session, a login screen (SDDM
# with Monolith's theme, unless you have another display manager), starter wallpapers, sound,
# network, Bluetooth, power profiles, the lock screen's PAM service, fonts and portals.
#
# What the installer does in a home (niri's config in ~/.config/niri where Settings can change it,
# the wallpapers in ~/Pictures/Wallpapers, kitty's config) is done by `monolith start --login` at
# the first login: see first_login in monolith/bin/monolith.
self:
{ config, lib, pkgs, options, ... }:

let
  cfg = config.programs.monolith;

  # a package by its attribute path, or nothing when this nixpkgs doesn't have it or won't build
  # it: names change between releases, and a release marks packages insecure, unfree or broken
  # (LibreWolf is "insecure" on a stable NixOS once its version is past its end of life). One such
  # package is left out rather than stopping the whole system from building.
  opt = path:
    let
      r = builtins.tryEval (
        let v = lib.attrByPath (lib.splitString "." path) null pkgs;
        in if v != null && lib.isDerivation v then builtins.seq v.outPath v else null
      );
    in lib.optionals (r.success && r.value != null) [ r.value ];

  # the first of these that's there (the later names aren't looked at: an old name of a package
  # that has moved warns when it's read)
  any = paths:
    if paths == [ ] then [ ]
    else let r = opt (lib.head paths); in if r != [ ] then r else any (lib.tail paths);

  # an option of this NixOS that's on (false when this NixOS doesn't have it). The first path
  # that exists is the one read: a newer name before the older one it replaced, which warns
  isOn = paths:
    let here = lib.filter (p: lib.hasAttrByPath p options) paths;
    in here != [ ] && lib.attrByPath (lib.head here) false config == true;

  # another login screen is set up: Monolith's is left out then
  otherLogin = lib.any isOn [
    [ [ "services" "displayManager" "gdm" "enable" ] [ "services" "xserver" "displayManager" "gdm" "enable" ] ]
    [ [ "services" "greetd" "enable" ] ]
    [ [ "services" "displayManager" "ly" "enable" ] ]
    [ [ "services" "displayManager" "cosmic-greeter" "enable" ] ]
  ];

  # Monolith's niri setup with this system's keyboard layout (services.xserver.xkb), as the
  # installer puts the PC's own layout in on other distros
  xkb = config.services.xserver.xkb;
  safe = v: lib.all (c: lib.elem c (lib.stringToCharacters "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789,_()-")) (lib.stringToCharacters v);
  niriSetup = pkgs.runCommand "monolith-niri-setup" { } ''
    cp -r ${cfg.package}/share/monolith/niri $out
    chmod -R u+w $out
    ${lib.optionalString (xkb.layout != "" && safe xkb.layout) ''
      for f in $out/config/input.kdl $out/config.kdl; do
        [ -f "$f" ] || continue
        sed -i 's|^\([[:space:]]*\)layout "[^"]*"|\1layout "${xkb.layout}"|' "$f"
        ${lib.optionalString (xkb.variant != "" && safe xkb.variant) ''
          grep -q '^[[:space:]]*variant ' "$f" || sed -i 's|^\([[:space:]]*\)layout "${xkb.layout}"|&\n\1variant "${xkb.variant}"|' "$f"
        ''}
      done
    ''}
  '';

  wallpapers = pkgs.callPackage ./wallpapers.nix { };

  bootAnimationTheme = pkgs.runCommand "monolith-plymouth-theme" {
    FONTCONFIG_FILE = pkgs.makeFontsConf { fontDirectories = [ cfg.package pkgs.dejavu_fonts ]; };
  } ''
    dir="$out/share/plymouth/themes/monolith"
    mkdir -p "$out/share/plymouth/themes"
    ${cfg.package}/bin/monolith-bar boot-art write "$dir" \
      ${lib.escapeShellArg cfg.bootAnimation.design} \
      ${lib.escapeShellArg cfg.bootAnimation.logo} \
      ${lib.escapeShellArg cfg.bootAnimation.resolution}
    # write() hardcodes /usr/share/plymouth/themes/monolith; point to the store path instead
    sed -i "s|/usr/share/plymouth/themes/monolith|$dir|g" "$dir/monolith.plymouth"
  '';

  # the shell's scripts (Python 3 with the modules they import)
  python = pkgs.python3.withPackages (ps: with ps; [ websockets jeepney pillow ]);

  browserChoice = if cfg.browser == true then "librewolf" else if cfg.browser == false then "none" else cfg.browser;
  browserPkg = {
    librewolf = opt "librewolf";
    firefox = opt "firefox";
    none = [ ];
  }.${browserChoice};

  terminalPkg = {
    kitty = opt "kitty";
    alacritty = opt "alacritty";
    ghostty = any [ "ghostty" ];
    none = [ ];
  }.${cfg.terminal};

  compositorPkg = {
    niri = [ ];
    bedrock = [ bedrock ];
    hyprland = [ ];
    sway = any [ "swayfx" "sway" ];
    mango = any [ "mangowc" "mango" ];
    none = [ ];
  }.${cfg.compositor};

  # what the shell and its keybinds run (the installer's REQUIRED_PKGS and KEYBIND_PKGS)
  runtime = [ python ] ++ terminalPkg ++ browserPkg ++ compositorPkg ++ lib.concatMap opt [
    "cava" "zbar" "songrec" "pavucontrol" "alsa-utils" "wl-clipboard" "fd" "ripgrep"
    "cliphist" "wl-clip-persist" "jq" "socat" "inotify-tools" "pamixer" "brightnessctl" "ddcutil"
    "acpi" "iw" "bluez" "libnotify" "lm_sensors" "bc" "matugen" "imagemagick" "wget" "file"
    "psmisc" "procps" "fontconfig" "ffmpeg" "unzip" "mpv" "grim" "playerctl" "satty" "slurp"
    "wmctrl" "adwaita-icon-theme" "wf-recorder" "adw-gtk3"
    "wl-gammarelay-rs" "wlsunset" "fastfetch" "nano" "zenity" "xdg-utils" "curl" "git"
    "xwayland-satellite" "swaylock" "ffmpegthumbnailer" "mission-center" "wooz"
    "libsForQt5.qt5ct" "qt6Packages.qt6ct" "qadwaitadecorations-qt6" "kdePackages.qtwayland"
    "kdePackages.breeze" "pulseaudio"
  ]
  # keyboard layouts for Settings (evdev.lst), and gsettings for icon/theme settings
  # (icon_theme.sh, bar and Strata run `gsettings` by name)
  ++ [ pkgs.xkeyboard_config (lib.getBin pkgs.glib) ]
  # the icon themes behind kdePackages.breeze's style and YAMIS's Inherits (breeze, breeze-dark)
  ++ any [ "kdePackages.breeze-icons" "breeze-icons" ]
  ++ any [ "libsForQt5.qtwayland" "libsForQt5.qt5.qtwayland" "qt5.qtwayland" ]
  ++ any [ "tesseract" "tesseract5" ]
  # the file manager Mod+E and folders open: Strata with what it converts and previews with
  # (ffmpeg and ImageMagick are above), or Thunar with its previews
  ++ lib.optionals (cfg.fileManager == "strata") ([ strata ] ++ any [ "_7zz" "p7zip" ] ++ any [ "poppler-utils" "poppler_utils" ])
  ++ lib.optionals (cfg.fileManager == "thunar") (any [ "thunar" "xfce.thunar" ] ++ any [ "tumbler" "xfce.tumbler" ]);

  strata = self.packages.${pkgs.stdenv.hostPlatform.system}.strata;
  bedrock = self.packages.${pkgs.stdenv.hostPlatform.system}.bedrock;

  useNiri = cfg.compositor == "niri";
  useHyprland = cfg.compositor == "hyprland" || cfg.hyprland;
  useBedrock = cfg.compositor == "bedrock";
  useSway = cfg.compositor == "sway";
  useMango = cfg.compositor == "mango";
in
{
  options.programs.monolith = {
    enable = lib.mkEnableOption "Monolith, the desktop shell";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "monolith.packages.\${system}.default";
      description = "The Monolith package.";
    };

    compositor = lib.mkOption {
      type = lib.types.enum [ "niri" "bedrock" "hyprland" "sway" "mango" "none" ];
      default = "niri";
      description = "Main compositor/session for Monolith.";
    };

    niriConfig = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Install Monolith's niri setup as the system default (/etc/niri) when using niri.";
    };

    wallpapers = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Install Monolith starter wallpapers and copy them on first login.";
    };

    loginScreen = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "SDDM with Monolith's theme, unless another display manager is enabled.";
    };

    hyprland = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Also enable Hyprland support. Kept for compatibility; prefer compositor = \"hyprland\".";
    };

    fileManager = lib.mkOption {
      type = lib.types.enum [ "strata" "thunar" "none" ];
      default = "strata";
      description = "File manager to install: strata, thunar or none.";
    };

    browser = lib.mkOption {
      type = lib.types.either lib.types.bool (lib.types.enum [ "librewolf" "firefox" "none" ]);
      default = "librewolf";
      description = "Browser to install: librewolf, firefox or none. (true/false kept for compat.)";
    };

    terminal = lib.mkOption {
      type = lib.types.enum [ "kitty" "alacritty" "ghostty" "none" ];
      default = "kitty";
      description = "Terminal to install: kitty, alacritty, ghostty or none.";
    };

    settings = lib.mkOption {
      # (a set at the top: next.json is one, and a list here was dropped at login without a word)
      type = lib.types.attrsOf (pkgs.formats.json { }).type;
      default = { };
      example = lib.literalExpression ''{ theme.style = "frame"; bar.position = "top"; general.language = "es"; }'';
      description = "Settings merged into ~/.config/monolith/next.json at login.";
    };

    bootAnimation = {
      enable = lib.mkEnableOption "Monolith Plymouth boot animation theme";

      design = lib.mkOption {
        type = lib.types.enum [ "rise" "stack" "water" "gates" "prism" "comets" "console" "own" ];
        default = "rise";
        description = "Boot animation design (same names as Settings → Lock & login → Boot animation).";
      };

      logo = lib.mkOption {
        type = lib.types.enum [
          "auto" "monolith" "bedrock" "modos" "niri" "hyprland" "sway" "mango" "driftwm" "umbriel"
          "archlinux" "cachyos" "gentoo" "debian" "ubuntu" "fedora" "opensuse" "nixos" "alpinelinux"
          "voidlinux" "artixlinux" "endeavouros" "manjaro" "linuxmint" "popos" "nobaralinux"
          "garudalinux" "zorin" "chimera" "linux" "freebsd" "openbsd"
        ];
        default = "nixos";
        description = "Logo shown by the boot animation. \"auto\" detects from /etc/os-release; on NixOS builds prefer an explicit logo.";
      };

      resolution = lib.mkOption {
        type = lib.types.str;
        default = "1920x1080";
        example = "2560x1440";
        description = "Screen size used to render the Plymouth theme (WxH). Use your display's native resolution for best results.";
      };
    };
  };

  config = lib.mkIf cfg.enable {
    programs = {
      niri.enable = lib.mkIf useNiri (lib.mkDefault true);
      hyprland.enable = lib.mkIf useHyprland (lib.mkDefault true);
      sway.enable = lib.mkIf useSway (lib.mkDefault true);
    };

    # Mango has no standard NixOS module name across channels; install the package instead.
    warnings =
      lib.optional (useMango && compositorPkg == [ ])
        "programs.monolith.compositor = \"mango\" but no mango/mangowc package was found in pkgs.";

    # Start the shell at login on niri sessions.
    systemd.user.services.monolith = lib.mkIf config.programs.niri.enable {
      description = "Monolith, the desktop shell (started at login on niri)";
      wantedBy = [ "graphical-session.target" ];
      after = [ "graphical-session.target" ];
      unitConfig.ConditionEnvironment = "NIRI_SOCKET";
      serviceConfig = {
        Type = "oneshot";
        ExecStart = "${lib.getExe' config.programs.niri.package "niri"} msg action spawn -- ${cfg.package}/bin/monolith start --login";
      };
    };

    systemd.tmpfiles.rules = lib.mkIf cfg.loginScreen [
      "d /var/lib/monolith 0755 root root -"
      # writable by desktop users: login_sync writes wallpaper/colors/avatar here
      "d /var/lib/monolith/login 0777 root root -"
    ];

    environment = {
      etc = {
        "niri" = lib.mkIf (useNiri && cfg.niriConfig) { source = niriSetup; };
        "monolith/wallpapers" = lib.mkIf cfg.wallpapers { source = wallpapers; };
        # (programs.monolith.settings: read by `monolith start --login`, see system_settings there)
        "monolith/settings.json" = lib.mkIf (cfg.settings != { }) { text = builtins.toJSON cfg.settings; };
      };
      # shortcut: GTK IM rompe AltGr en latam sobre Wayland en Ghostty 1.4.0. Quitar cuando ghostty lo arregle.
      sessionVariables = lib.mkIf (cfg.terminal == "ghostty") {
        GTK_IM_MODULE = "simple";
      };
      systemPackages = [ cfg.package ] ++ runtime;
      # NixOS only links pathsToLink into /run/current-system/sw: without this, share/monolith
      # (styles.js, shell scripts) is unreachable through XDG_DATA_DIRS for apps like Strata
      pathsToLink = [ "/share/monolith" ];
    };

    # Plymouth boot animation (same themes as Settings → Lock & login → Boot animation).
    # Generated from monolith-bar because Monolith themes are rendered, not static files.
    boot.plymouth = lib.mkIf cfg.bootAnimation.enable {
      enable = lib.mkDefault true;
      theme = "monolith";
      themePackages = [ bootAnimationTheme ];
    };

    services = {
      displayManager = {
        # the login screen, when nothing else is one. The theme is part of the package
        # (share/sddm/themes/monolith); your look is handed to it through /var/lib/monolith/login,
        # which the shell writes to (scripts/login_sync.py) and SDDM reads
        sddm = lib.mkIf (cfg.loginScreen && !otherLogin) {
          enable = lib.mkDefault true;
          wayland.enable = lib.mkDefault true;
          theme = lib.mkDefault "monolith";
          extraPackages = [ cfg.package ];
        };
        sessionPackages =
          lib.mkIf useBedrock [ (pkgs.runCommand "monolith-bedrock-session" { passthru.providedSessions = [ "bedrock" ]; } ''
            mkdir -p $out/share/wayland-sessions
            cp ${bedrock}/share/wayland-sessions/bedrock.desktop $out/share/wayland-sessions/
          '') ];
      };
      # sound, network, Bluetooth, batteries, power profiles: what the shell's menus control
      pipewire = {
        enable = lib.mkDefault true;
        alsa.enable = lib.mkDefault true;
        pulse.enable = lib.mkDefault true;
        wireplumber.enable = lib.mkDefault true;
      };
      upower.enable = lib.mkDefault true;
      power-profiles-daemon.enable = lib.mkDefault true;
      gvfs.enable = lib.mkDefault true;
      tumbler.enable = lib.mkIf (cfg.fileManager == "thunar") (lib.mkDefault true);
      # (drives in Strata's side list: mounted and ejected through udisks)
      udisks2.enable = lib.mkIf (cfg.fileManager == "strata") (lib.mkDefault true);
    };

    # the lock screen checks your password with its own PAM service (as the installer makes it)
    security = {
      pam.services.monolith = { };
      polkit.enable = lib.mkDefault true;
      rtkit.enable = lib.mkDefault true;
    };

    networking.networkmanager.enable = lib.mkDefault true;
    hardware = {
      bluetooth.enable = lib.mkDefault true;
      i2c.enable = lib.mkDefault true; # ddcutil: external screens' brightness
    };

    xdg = {
      mime.defaultApplications = lib.mkIf (cfg.fileManager != "none") {
        "inode/directory" = lib.mkDefault (if cfg.fileManager == "strata" then "strata.desktop" else "thunar.desktop");
      };
      portal = {
        enable = lib.mkDefault true;
        extraPortals = [ pkgs.xdg-desktop-portal-gtk ];
        config.common = lib.mkIf (cfg.fileManager == "strata") {
          default = [ "gtk" ];
          "org.freedesktop.impl.portal.FileChooser" = [ "strata" "gtk" ];
        };
      };
    };

    fonts = {
      fontDir.enable = lib.mkDefault true;
      packages = [ cfg.package ] ++ lib.concatMap opt [
        "jetbrains-mono" "noto-fonts" "noto-fonts-cjk-sans" "noto-fonts-color-emoji"
      ];
    };
  };
}
