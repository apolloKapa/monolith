# Monolith for Nix: the shell (monolith-bar, built from monolith/native/bar), the `monolith` command,
# its data (monolith/shell: scripts, styles, palettes, sounds, translations), its fonts and its niri
# setup. What the shell runs at run time (jq, cliphist, grim, matugen...) is not wrapped in: the
# NixOS module (module.nix) puts it on the system's PATH, as every other distro has it.
{
  lib,
  rustPlatform,
  rustc,
  pkg-config,
  pam,
  libxkbcommon,
  mpv-unwrapped,
  wayland,
  libglvnd,
  niri,
  python3,
}:

let
  version = lib.removeSuffix "\n" (builtins.readFile ../monolith/version.txt);
  # only what the package is made of: a change to the README, the flake or the NixOS module
  # doesn't build the shell again
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [ ../monolith ../install ../config ../sddm ];
  };
  # opened when a live wallpaper plays (dlopen, by name): found through the program's own library
  # path. (They were on LD_LIBRARY_PATH through a wrapper once: every app the shell started got
  # that path too, and the wrapper gave the shell another process name: see below.)
  runtimeLibs = [ mpv-unwrapped wayland libglvnd ];
in
rustPlatform.buildRustPackage {
  pname = "monolith";
  inherit version src;

  sourceRoot = "source/monolith/native/bar";
  cargoLock.lockFile = ../monolith/native/bar/Cargo.lock;

  nativeBuildInputs = [ pkg-config niri python3 ];
  buildInputs = [ pam libxkbcommon ];

  # (the capture menu's text reader needs Rust 1.94: with an older one, tesseract reads the text)
  buildNoDefaultFeatures = lib.versionOlder rustc.version "1.94";

  # (its tests draw whole pages and want the fonts and a home of their own: run in the repository)
  doCheck = false;

  # Laid out as the installer lays it out in a home (bin, shell, install, version.txt), so the
  # `monolith` command and the shell find each other the same way.
  # monolith-bar is NOT wrapped: a wrapper runs it as ".monolith-bar-wrapped", and the `monolith`
  # command, which finds the running shell by its name, then said "Monolith isn't running" to
  # every `monolith settings`, started a second shell on `monolith start` and couldn't stop it.
  # The shell finds its data from where it is (<out>/bin → <out>/share/monolith/shell).
  postInstall = ''
    data=$out/share/monolith
    mkdir -p $data $out/share/fonts/monolith $out/share/applications $out/share/icons
    cp -r ${src}/monolith/shell $data/shell
    cp -r ${src}/monolith/bin $data/bin
    cp ${src}/monolith/version.txt ${src}/monolith/LICENSE $data/
    cp ${src}/monolith/fonts/* $out/share/fonts/monolith/
    # the installer's files: `monolith hyprland on` and `monolith mango on` are made of them, and
    # mango's key list is read from niri-keybinds.kdl (the installer itself stops on NixOS)
    cp -r ${src}/install $data/install
    # kitty's config for a home that has none (copied at the first login)
    cp -r ${src}/config/kitty $data/kitty
    # the icon packs that come with Monolith (Settings → Theme → Icons)
    cp -r ${src}/config/icons/. $out/share/icons/
    # and the cursor packs (Settings → Appearance → Cursor)
    tar -xJf ${src}/config/cursors/cursors.tar.xz -C $out/share/icons
    # (copies out of the store can't be written to: made writable before anything is added)
    chmod -R u+w $data $out/share/icons
    cp ${src}/config/niri/config/keybinds.kdl $data/install/niri-keybinds.kdl
    chmod +x $data/bin/* $data/shell/scripts/* $data/install/*.sh
    # (shebangs left as they are: /bin/sh and `env python3` are there on NixOS, and that python3 is
    # the module's, with the modules the scripts import)

    # niri's setup. Its config.kdl includes config/output.kdl and config/workspaces.kdl, which
    # the installer writes from the screens it finds. Without them niri refused the WHOLE config
    # and ran its built-in one: no Monolith keys, and no `monolith start` at login. Here they
    # come with the package: no screen pinned, workspaces 1-10 on whichever screen.
    cp -r ${src}/config/niri $data/niri
    chmod -R u+w $data/niri
    [ -e $data/niri/config/output.kdl ] || printf '%s\n' \
      "// Displays. Nothing is pinned here: niri uses each monitor's preferred mode." \
      "// Settings → Displays writes your choices to this file in ~/.config/niri." \
      > $data/niri/config/output.kdl
    [ -e $data/niri/config/workspaces.kdl ] || {
      echo "// Workspaces 1-10 always exist (they don't vanish when empty)."
      for i in 1 2 3 4 5 6 7 8 9 10; do echo "workspace \"$i\""; done
    } > $data/niri/config/workspaces.kdl
    # An older niri (a stable NixOS's) doesn't know every option of Monolith's config, and
    # refuses the whole config for one of them. What the niri this is built with doesn't know is
    # left out (install/modules/niri_fit.py, which asks `niri validate`); one niri won't take
    # even then stops the build, in the check below.
    python3 ${src}/install/modules/niri_fit.py $data/niri || true

    # "Monolith Settings" and "AppImages" in the launcher
    printf '%s\n' "[Desktop Entry]" "Type=Application" "Name=Monolith Settings" \
      "Comment=Appearance, displays, keyboard and mouse, startup apps and more" \
      "Exec=monolith settings" "Icon=preferences-system" "Categories=Settings;" \
      > $out/share/applications/monolith-settings.desktop
    printf '%s\n' "[Desktop Entry]" "Type=Application" "Name=Monolith Community" \
        "Exec=monolith-bar install-theme %u" "NoDisplay=true" "Terminal=false" \
        "MimeType=x-scheme-handler/monolith;" > $out/share/applications/monolith-theme.desktop
    printf '%s\n' "[Desktop Entry]" "Type=Application" "Name=Phone screen" "Name[es]=Pantalla del teléfono" \
      "Comment=Your Android phone's screen in a window" "Exec=monolith phone" "Icon=phone" \
      "Categories=Utility;" "Keywords=android;scrcpy;mirror;phone;móvil;teléfono;" > $out/share/applications/monolith-phone.desktop
    printf '%s\n' "[Desktop Entry]" "Type=Application" "Name=Clips" "GenericName=Screen clips" \
      "Comment=Watch, cut and share the clips you saved of your screen" "Comment[es]=Mira, corta y comparte los clips de tu pantalla" \
      "Exec=monolith clips" "Icon=video-x-generic" "Categories=AudioVideo;Utility;" \
      "Keywords=clip;replay;record;game;grabar;juego;" > $out/share/applications/monolith-clips.desktop
    printf '%s\n' "[Desktop Entry]" "Type=Application" "Name=AppImages" "GenericName=AppImage installer" \
      "Comment=Drop an AppImage and it's set up like an installed app, with its own icon" \
      "Exec=monolith appimages" "Icon=application-x-executable" "Categories=System;Utility;" \
      "Keywords=appimage;install;apps;" > $out/share/applications/monolith-appimages.desktop

    # the login screen's theme (SDDM, Qt 6), with the fonts it draws with; what the shell hands it
    # (wallpaper, colours, picture) is read through the link, from /var/lib/monolith/login
    theme=$out/share/sddm/themes/monolith
    mkdir -p $out/share/sddm/themes
    cp -r ${src}/sddm/themes/monolith $theme
    chmod -R u+w $theme
    cp ${src}/monolith/shell/fonts/MonolithSymbols-Rounded.ttf $theme/font/
    cp ${src}/sddm/themes/monolith/font/*.ttf $out/share/fonts/monolith/
    ln -s /var/lib/monolith/login/theme.conf.user $theme/theme.conf.user

    ln -s $data/bin/monolith $out/bin/monolith
  '';

  # (after the fixup's own pass, which drops library paths nothing is linked from)
  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath runtimeLibs} $out/bin/monolith-bar
  '';

  # the package as it will be used: niri takes the config (every included file is there), the
  # shell finds its data without being told where, and it runs under its own name
  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck
    niri validate -c $out/share/monolith/niri/config.kdl
    [ ! -e $out/bin/.monolith-bar-wrapped ]
    patchelf --print-rpath $out/bin/monolith-bar | grep -q mpv
    runHook postInstallCheck
  '';

  meta = {
    description = "Monolith: a desktop shell for niri, Hyprland and mango";
    homepage = "https://github.com/apolloKapa/monolith";
    license = lib.licenses.gpl3Only;
    platforms = lib.platforms.linux;
    mainProgram = "monolith";
  };
}
