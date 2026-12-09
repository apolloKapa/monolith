# Monolith for Nix: the shell (monolith-bar, built from monolith/native/bar), the `monolith` command,
# its data (monolith/shell: scripts, styles, palettes, sounds, translations), its fonts and its niri
# setup. What the shell runs at run time (jq, cliphist, grim, matugen...) is not wrapped in: the
# NixOS module (module.nix) puts it on the system's PATH, as every other distro has it.
{
  lib,
  rustPlatform,
  pkg-config,
  makeWrapper,
  pam,
  libxkbcommon,
  mpv-unwrapped,
  src ? ../.,
}:

let
  version = lib.removeSuffix "\n" (builtins.readFile ../monolith/version.txt);
in
rustPlatform.buildRustPackage {
  pname = "monolith";
  inherit version src;

  sourceRoot = "source/monolith/native/bar";
  cargoLock.lockFile = ../monolith/native/bar/Cargo.lock;

  nativeBuildInputs = [ pkg-config makeWrapper ];
  buildInputs = [ pam libxkbcommon ];

  # (its tests draw whole pages and want the fonts and a home of their own: run in the repository)
  doCheck = false;

  postInstall = ''
    data=$out/share/monolith
    mkdir -p $data $out/share/fonts/monolith
    cp -r ${src}/monolith/shell $data/shell
    cp -r ${src}/monolith/bin $data/bin
    cp ${src}/monolith/version.txt $data/version.txt
    cp -r ${src}/config/niri $data/niri
    cp ${src}/monolith/fonts/* $out/share/fonts/monolith/
    chmod -R u+w $data
    # (shebangs left as they are: /bin/sh and `env python3` are there on NixOS, and that python3 is
    # the module's, with the modules the scripts import)

    # the shell: its data in the store, libmpv for live wallpapers (opened at run time)
    wrapProgram $out/bin/monolith-bar \
      --set-default MONOLITH_DATA $data/shell \
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath [ mpv-unwrapped ]}
    ln -s $data/bin/monolith $out/bin/monolith
  '';

  meta = {
    description = "Monolith: a desktop shell for niri, Hyprland and mango";
    homepage = "https://github.com/apolloKapa/monolith";
    license = lib.licenses.gpl3Only;
    platforms = lib.platforms.linux;
    mainProgram = "monolith";
  };
}
