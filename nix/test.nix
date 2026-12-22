# A whole NixOS, booted in a virtual machine, with nothing but `programs.monolith.enable = true`
# and a user: the login screen logs in, niri starts with Monolith's keys, the shell starts by
# itself, the wallpapers are there, and the `monolith` command talks to the running shell.
#   nix build .#checks.x86_64-linux.vm -L        (needs KVM; pictures of the screen are in ./result)
{ pkgs, self }:

let
  common = { ... }: {
    imports = [ self.nixosModules.default ];
    programs.monolith.enable = true;
    programs.monolith.browser = false; # (a browser adds nothing to check, and a lot to download)

    users.users.alice = { isNormalUser = true; uid = 1000; password = "alice"; };
    services.displayManager.autoLogin = { enable = true; user = "alice"; };
    services.displayManager.defaultSession = "niri";

    # (the Nix store as a disk image of the machine's own, not shared from the host: a desktop
    # opens more files than the share's helper may hold open where the limit is the usual 4096,
    # and from then on nothing in the machine could be started)
    virtualisation.useNixStoreImage = true;
    virtualisation.writableStore = false;
    virtualisation.memorySize = 3072;
    virtualisation.cores = 4;
    virtualisation.qemu.options = [ "-vga none -device virtio-gpu-pci" ];
  };
in
pkgs.testers.runNixOSTest {
  name = "monolith";

  # a new home: nothing in it
  nodes.machine = common;

  # For pictures of the desktop. niri on a real screen refuses to draw without a graphics card
  # (software rendering is skipped), and the machine has none: the screen stays black, though
  # everything runs. Here niri runs as a window (where it does draw in software) inside cage, a
  # compositor that needs no graphics card, so the pictures show what a person would see:
  # wallpaper, bar, fonts, icons, Settings.
  nodes.look = { pkgs, lib, config, ... }:
    let
      nested = (pkgs.writeTextDir "share/wayland-sessions/nested.desktop" ''
        [Desktop Entry]
        Name=niri in a window
        Type=Application
        Exec=${pkgs.writeShellScript "nested-niri" ''
          export WLR_RENDERER=pixman WLR_RENDERER_ALLOW_SOFTWARE=1 WLR_NO_HARDWARE_CURSORS=1
          exec ${pkgs.cage}/bin/cage -s -- ${config.programs.niri.package}/bin/niri
        ''}
      '').overrideAttrs (_: { passthru.providedSessions = [ "nested" ]; });
    in
    {
      imports = [ common ];
      services.displayManager.sessionPackages = [ nested ];
      services.displayManager.defaultSession = lib.mkForce "nested";
    };

  # the login screen shown (no automatic login)
  nodes.greeter = { lib, ... }: {
    imports = [ common ];
    services.displayManager.autoLogin.enable = lib.mkForce false;
  };

  # someone with a niri config of their own, without Monolith in it. The shell still starts and
  # their config stays; `monolith niri-config` changes to Monolith's (its keys work then), and
  # `monolith niri-config restore` back
  nodes.before = { ... }: {
    imports = [ common ];
    systemd.tmpfiles.rules = [
      "d /home/alice/.config 0755 alice users -"
      "d /home/alice/.config/niri 0755 alice users -"
      "f /home/alice/.config/niri/config.kdl 0644 alice users - binds { Mod+Shift+E { quit; } }"
    ];
  };

  testScript = ''
    import json

    # as alice, in her session
    def alice(cmd):
        return "su - alice -c " + json.dumps(
            "export XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-1 "
            "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus; "
            "export NIRI_SOCKET=$(ls /run/user/1000/niri.*.sock 2>/dev/null | head -n 1); " + cmd)

    machine.wait_for_unit("multi-user.target")

    with subtest("the login screen is Monolith's, and it logs in to niri"):
        machine.wait_for_unit("display-manager.service")
        print(machine.execute("cat /etc/sddm.conf.d/*")[1])
        machine.succeed("grep -Rqs 'Current=monolith' /etc/sddm.conf.d")
        machine.succeed("test -f /run/current-system/sw/share/sddm/themes/monolith/Main.qml")
        machine.succeed("test -d /var/lib/monolith/login")
        machine.wait_until_succeeds("pgrep -u alice -x niri", timeout=180)
        machine.wait_until_succeeds("ls /run/user/1000/niri.*.sock", timeout=60)

    with subtest("niri took Monolith's config"):
        machine.succeed("niri validate -c /etc/niri/config.kdl")
        machine.succeed("grep -q '\"monolith\" \"start\" \"--login\"' /etc/niri/config/autostart.kdl")

    with subtest("the shell started by itself, under its own name"):
        machine.wait_until_succeeds("pgrep -u alice -x monolith-bar", timeout=120)
        machine.sleep(5)
        machine.succeed("test $(pgrep -u alice -x monolith-bar | wc -l) -eq 1")
        machine.succeed("test $(pgrep -u alice -f 'monolith native-run' | wc -l) -eq 1")
        machine.succeed(alice("monolith native") + " | grep -q running")

    with subtest("the first login set the home up"):
        machine.wait_until_succeeds("test -f /home/alice/.config/niri/config.kdl", timeout=60)
        machine.succeed(alice("niri validate"))
        machine.succeed("test $(ls /home/alice/Pictures/Wallpapers/*.jpg | wc -l) -eq 3")
        machine.succeed("test $(ls /home/alice/Pictures/Wallpapers/Live/*.mp4 | wc -l) -eq 1")
        machine.succeed("test -w /home/alice/Pictures/Wallpapers/Live")
        machine.succeed("test -f /home/alice/.config/kitty/kitty.conf")
        # (the shell picks the first picture as the wallpaper)
        machine.wait_until_succeeds(alice("monolith get wallpaper.path") + " | grep -q Pictures/Wallpapers", timeout=90)

    machine.sleep(8)

    with subtest("the monolith command reaches the running shell"):
        machine.succeed(alice("monolith settings"))
        machine.sleep(4)
        machine.succeed(alice("niri msg -j layers") + " > /tmp/layers.json; cat /tmp/layers.json >&2")
        machine.send_key("esc")

    with subtest("Monolith's keys work"):
        # Mod+C: a terminal (kitty)
        machine.send_key("meta_l-c")
        machine.wait_until_succeeds(alice("niri msg -j windows") + " | grep -q kitty", timeout=60)
        machine.sleep(4)
        # Mod+Z: the launcher (the shell's)
        machine.send_key("meta_l-z")
        machine.sleep(4)
        machine.send_key("esc")

    with subtest("stop, start and restart"):
        machine.succeed(alice("monolith stop"))
        machine.wait_until_fails("pgrep -u alice -x monolith-bar", timeout=30)
        machine.fail(alice("monolith settings"))
        machine.succeed(alice("monolith start"))
        machine.wait_until_succeeds("pgrep -u alice -x monolith-bar", timeout=60)
        machine.sleep(3)
        machine.succeed("test $(pgrep -u alice -x monolith-bar | wc -l) -eq 1")
        machine.succeed(alice("monolith start"))  # (a second start: still one shell)
        machine.sleep(3)
        machine.succeed("test $(pgrep -u alice -x monolith-bar | wc -l) -eq 1")
        machine.succeed(alice("monolith restart"))
        machine.wait_until_succeeds("pgrep -u alice -x monolith-bar", timeout=60)
        machine.sleep(5)
        machine.succeed(alice("monolith settings"))
        machine.sleep(3)

    with subtest("what the shell said"):
        print(machine.execute("tail -n 60 /home/alice/.local/state/monolith/shell.log 2>&1")[1])
        print(machine.execute("journalctl -b --no-pager -u display-manager | tail -n 20")[1])
        print(machine.execute("journalctl -b --no-pager _UID=1000 | grep -i -E 'niri|monolith' | grep -v 'early import' | tail -n 40")[1])
        print(machine.execute(alice("monolith install"))[1])

    machine.shutdown()

    with subtest("what it looks like (niri in a window, drawn in software)"):
        look.wait_until_succeeds("pgrep -u alice -x niri", timeout=180)
        look.wait_until_succeeds("pgrep -u alice -x monolith-bar", timeout=120)
        look.wait_until_succeeds(alice("monolith get wallpaper.path") + " | grep -q Pictures/Wallpapers", timeout=90)
        look.sleep(25)
        look.screenshot("1-desktop")
        look.succeed(alice("monolith settings"))
        look.sleep(8)
        look.screenshot("2-settings")
        look.send_key("esc")
        look.sleep(2)
        look.succeed(alice("monolith msg toggle launcher"))
        look.sleep(6)
        look.screenshot("3-launcher")
        look.send_key("esc")
        look.sleep(2)
        look.succeed(alice("niri msg action spawn -- kitty"))
        look.wait_until_succeeds(alice("niri msg -j windows") + " | grep -q kitty", timeout=60)
        look.sleep(8)
        look.screenshot("4-terminal")
        print(look.execute("tail -n 40 /home/alice/.local/state/monolith/shell.log 2>&1")[1])
    look.shutdown()

    with subtest("the login screen itself (no automatic login): Monolith's theme, and a password logs in"):
        greeter.wait_for_unit("display-manager.service")
        greeter.sleep(25)
        greeter.screenshot("5-login-screen")
        print(greeter.execute("journalctl -b --no-pager -u display-manager | tail -n 40; pgrep -a -f sddm-greeter")[1])
        greeter.send_chars("alice\n")
        greeter.wait_until_succeeds("pgrep -u alice -x niri", timeout=120)
        greeter.wait_until_succeeds("pgrep -u alice -x monolith-bar", timeout=120)
        greeter.sleep(10)
    greeter.shutdown()

    with subtest("a niri config from before: the shell starts all the same"):
        before.wait_for_unit("multi-user.target")
        before.succeed("grep -q quit /home/alice/.config/niri/config.kdl")
        before.wait_until_succeeds("pgrep -u alice -x niri", timeout=180)
        before.wait_until_succeeds("pgrep -u alice -x monolith-bar", timeout=120)
        before.sleep(5)
        before.succeed("test $(pgrep -u alice -x monolith-bar | wc -l) -eq 1")

    with subtest("their config stays, until they ask for Monolith's"):
        before.wait_until_succeeds("test -e /home/alice/.local/state/monolith/niri.seeded", timeout=60)
        before.succeed("grep -q quit /home/alice/.config/niri/config.kdl")
        before.succeed(alice("monolith niri-config"))
        before.succeed("grep -q include /home/alice/.config/niri/config.kdl")
        before.succeed("grep -rq quit /home/alice/.config/niri_backup/*/config.kdl")
        before.succeed(alice("niri validate"))
        before.succeed("test $(ls /home/alice/Pictures/Wallpapers/*.jpg | wc -l) -eq 3")
        before.sleep(10)
        before.send_key("meta_l-c")
        before.wait_until_succeeds(alice("niri msg -j windows") + " | grep -q kitty", timeout=60)
        before.succeed(alice("monolith settings"))
        before.sleep(4)
        before.succeed(alice("monolith niri-config restore"))
        before.succeed("grep -q quit /home/alice/.config/niri/config.kdl")
        print(before.execute("tail -n 30 /home/alice/.local/state/monolith/shell.log 2>&1")[1])
        print(before.execute("journalctl -b --no-pager _UID=1000 | grep -i -E 'monolith' | tail -n 30")[1])
  '';
}
