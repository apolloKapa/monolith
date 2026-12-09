# A few of Monolith's wallpapers for NixOS: three pictures and one live wallpaper (a video), the
# starter set the installer gives on other distros. There it picks them at random from the
# wallpapers repository; a Nix build can't download "whatever comes", so these are fixed ones.
# The NixOS module puts them in /etc/monolith/wallpapers, and the first login copies them to
# ~/Pictures/Wallpapers (yours from then on: change or delete them as you like).
#
# The pictures come from around the web and belong to their makers (see the wallpapers
# repository's README); they are not covered by Monolith's licence.
{ lib, stdenvNoCC, fetchurl }:

let
  rev = "1444e3c2e6f2ba701d019354c2bcc61035d9ff3e";
  picture = name: sha256: fetchurl {
    inherit name sha256;
    url = "https://raw.githubusercontent.com/apolloKapa/wallpapers/${rev}/images/${name}";
  };
  pictures = [
    (picture "daniel-leone-v7daTKlZzaw-unsplash.jpg" "acbd8dfcd13f12e9bd94b66f9137f648dae2060da4bcf5c50a263c2f611e54c6")
    (picture "ken-cheung-KonWFWUaAuk-unsplash.jpg" "be87b042edd071de87842b3b4b4d6b42fe10e70c3bfdade1ddd5d19c01664623")
    (picture "tyler-lastovich-ddLiNMqWAOM-unsplash.jpg" "fa98e10425708eecf1febd759ea64923bf453e1b8f1aaaf30f51ddf749c4432b")
  ];
  # (videos are attached to the repository's `live` release; sizes and sums in its live/files.tsv)
  live = [
    (fetchurl {
      name = "abstract-chrome.3840x2160.mp4";
      url = "https://github.com/apolloKapa/wallpapers/releases/download/live/abstract-chrome.3840x2160.mp4";
      sha256 = "ce5ff16f696d2af37698075a41433c04083f2ffcb0dcad554046cad281e435b0";
    })
  ];
in
stdenvNoCC.mkDerivation {
  pname = "monolith-wallpapers";
  version = "2026-11-12";
  dontUnpack = true;
  installPhase = ''
    mkdir -p $out/Live
    ${lib.concatMapStringsSep "\n" (p: "cp ${p} $out/${p.name}") pictures}
    ${lib.concatMapStringsSep "\n" (p: "cp ${p} $out/Live/${p.name}") live}
  '';
  meta = {
    description = "Starter wallpapers for Monolith (three pictures, one live wallpaper)";
    homepage = "https://github.com/apolloKapa/wallpapers";
    platforms = lib.platforms.all;
  };
}
