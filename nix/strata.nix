# Strata, Monolith's own file manager (monolith/native/strata), for Nix: the program, its launcher
# entry and icon, and its "show in folder" service (org.freedesktop.FileManager1, started on demand
# by the session bus). What it runs to convert files (ffmpeg, ImageMagick, 7-Zip, poppler) the
# NixOS module puts on the system's PATH.
{
  lib,
  pkgs,
  rustPlatform,
}:

let
  manifest = lib.importTOML ../monolith/native/strata/Cargo.toml;
  src = lib.fileset.toSource {
    root = ../.;
    fileset = ../monolith/native/strata;
  };
  # opened by name when its window opens (winit and glow dlopen them): on the program's own
  # library path, as monolith-bar's are
  pick = names: lib.concatMap (n: lib.optional (lib.hasAttrByPath (lib.splitString "." n) pkgs) (lib.getAttrFromPath (lib.splitString "." n) pkgs)) names;
  first = names: lib.take 1 (pick names);
  runtimeLibs = [ pkgs.libxkbcommon pkgs.wayland pkgs.libglvnd ]
    ++ first [ "libx11" "xorg.libX11" ]
    ++ first [ "libxcursor" "xorg.libXcursor" ]
    ++ first [ "libxi" "xorg.libXi" ]
    ++ first [ "libxrandr" "xorg.libXrandr" ];
in
rustPlatform.buildRustPackage {
  pname = "strata";
  inherit (manifest.package) version;
  inherit src;

  sourceRoot = "source/monolith/native/strata";
  cargoLock.lockFile = ../monolith/native/strata/Cargo.lock;

  # (its tests that draw want a GPU and a home of their own: they run in the repository)
  doCheck = false;

  postInstall = ''
    install -Dm644 data/strata.desktop $out/share/applications/strata.desktop
    substituteInPlace $out/share/applications/strata.desktop --replace-fail "Exec=strata " "Exec=$out/bin/strata "
    install -Dm644 data/strata.svg $out/share/icons/hicolor/scalable/apps/strata.svg
    mkdir -p $out/share/dbus-1/services
    printf '%s\n' "[D-BUS Service]" "Name=org.freedesktop.FileManager1" "Exec=$out/bin/strata --service" \
      > $out/share/dbus-1/services/org.freedesktop.FileManager1.service
  '';

  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath runtimeLibs} $out/bin/strata
  '';

  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck
    $out/bin/strata --version
    patchelf --print-rpath $out/bin/strata | grep -q wayland
    runHook postInstallCheck
  '';

  meta = {
    description = manifest.package.description;
    homepage = "https://github.com/apolloKapa/monolith";
    license = lib.licenses.gpl3Plus;
    platforms = lib.platforms.linux;
    mainProgram = "strata";
  };
}
