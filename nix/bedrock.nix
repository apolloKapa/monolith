# Bedrock, Monolith's Wayland compositor (monolith/native/bedrock).
{
  lib,
  rustPlatform,
  pkg-config,
  libinput,
  libdisplay-info,
  mesa,
  libglvnd,
  pixman,
  libxkbcommon,
  libdrm,
  wayland,
  seatd,
  systemdLibs,
  fontconfig,
  makeWrapper,
  xwayland,
}:

let
  manifest = lib.importTOML ../monolith/native/bedrock/Cargo.toml;
  src = lib.fileset.toSource {
    root = ../.;
    fileset = ../monolith/native/bedrock;
  };
in
rustPlatform.buildRustPackage {
  pname = "bedrock";
  inherit (manifest.package) version;
  inherit src;

  sourceRoot = "source/monolith/native/bedrock";
  cargoLock.lockFile = ../monolith/native/bedrock/Cargo.lock;

  nativeBuildInputs = [ pkg-config makeWrapper ];
  buildInputs = [
    libinput
    libdisplay-info
    mesa
    libglvnd
    pixman
    libxkbcommon
    libdrm
    wayland
    seatd
    systemdLibs
    fontconfig
  ];

  # (tests need a running session/GPU; run upstream in CI)
  doCheck = false;

  postInstall = ''
    install -Dm755 session/start-bedrock $out/bin/start-bedrock
    substituteInPlace $out/bin/start-bedrock \
      --replace-fail '"$HOME/.local/bin/bedrock"' "$out/bin/bedrock"
    install -Dm644 session/bedrock.desktop $out/share/wayland-sessions/bedrock.desktop
    substituteInPlace $out/share/wayland-sessions/bedrock.desktop \
      --replace-fail 'Exec=bedrock' "Exec=$out/bin/start-bedrock"
  '';

  postFixup = ''
    wrapProgram $out/bin/bedrock --prefix PATH : ${lib.makeBinPath [ xwayland ]}
  '';

  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck
    $out/bin/bedrock --version
    runHook postInstallCheck
  '';

  meta = {
    description = manifest.package.description;
    homepage = "https://github.com/apolloKapa/monolith";
    license = lib.licenses.gpl3Plus;
    platforms = lib.platforms.linux;
    mainProgram = "bedrock";
  };
}
