# A NixOS desktop in a virtual machine: Sway, PipeWire on an emulated sound card, software Vulkan.
{
  testers,
  lib,
  cadence,
  grid ? [ "" ],
}:
testers.nixosTest {
  name = "cadence-blood";
  skipTypeCheck = true;

  nodes.machine =
    { pkgs, ... }:
    {
      virtualisation = {
        cores = 4;
        memorySize = 3072;
        qemu.options = [
          "-cpu max"
          "-audiodev none,id=null"
          "-device intel-hda"
          "-device hda-duplex,audiodev=null"
        ];
      };
      users.users.alice = {
        isNormalUser = true;
        extraGroups = [ "video" ];
      };
      services.getty.autologinUser = "alice";
      services.pipewire = {
        enable = true;
        alsa.enable = true;
        pulse.enable = true;
      };
      security.rtkit.enable = true;
      hardware.graphics.enable = true;
      programs.sway.enable = true;
      environment = {
        systemPackages = [
          cadence
          pkgs.jq
          pkgs.grim
          pkgs.pipewire
          pkgs.wtype
          pkgs.desktop-file-utils
        ];
        variables = {
          SWAYSOCK = "/tmp/sway.sock";
          WLR_BACKENDS = "headless";
          WLR_LIBINPUT_NO_DEVICES = "1";
          WLR_RENDERER = "pixman";
        };
        etc."song.cadence".source = ../../../crates/core/src/library/six-forty-six.cadence;
        etc."sway/config".text = lib.mkForce "xwayland disable\ndefault_border none\noutput * mode 1440x900\n";
      };
      programs.bash.loginShellInit = ''
        if [ "$(tty)" = /dev/tty1 ]; then exec sway 2>/tmp/sway.log; fi
      '';
    };

  testScript = ''
    import json
    import shlex
    from datetime import timedelta

    def alice(command):
        env = "export XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-1; "
        return "su - alice -c " + shlex.quote(env + command)

    def status():
        return json.loads(machine.succeed(alice("cadence ctl status")))["data"]

    machine.wait_for_unit("multi-user.target")
    startup = timedelta(minutes=10)
    machine.wait_for_file("/tmp/sway.sock", timeout=startup)
    machine.succeed("desktop-file-validate /run/current-system/sw/share/applications/cadence-blood.desktop")
    machine.wait_until_succeeds(alice("pw-dump | grep -q alsa_output"), timeout=startup)
    machine.succeed(alice("cp /etc/song.cadence /tmp/song.cadence"))
    print(machine.succeed(alice("cadence score export /tmp/song.cadence /tmp/test.score && cadence score check /tmp/test.score")))
    ${lib.optionalString (builtins.pathExists ../../score/Example.score) ''
      machine.succeed(alice("install -m 600 ${cadence}/share/cadence/Example.score /tmp/Sketch.score"))
      print(machine.succeed(alice("cadence score check /tmp/Sketch.score && cadence score build /tmp/Sketch.score /tmp/Sketch.cadence")))
    ''}

    space = alice("wtype -s 2000 -k space -s 1000")
    for grid in ${builtins.toJSON grid}:
        name = grid or "rust"
        launch = f"env CADENCE_GRID_DSP={grid} CADENCE_BLOOD_PROJECT=/tmp/song.cadence cadence-blood 2>/tmp/{name}.log"
        machine.succeed(alice("swaymsg exec " + shlex.quote(shlex.quote(launch))))
        machine.wait_until_succeeds(alice("swaymsg -t get_tree | grep -q cadence-blood"), timeout=startup)
        machine.wait_until_succeeds(alice("cadence ctl status"), timeout=startup)
        machine.sleep(20)
        current = status()
        audio = current["transport"]["audio_io"]["output"]
        print("Song:", current["name"], "Audio:", audio)
        print(machine.succeed(f"cat /tmp/{name}.log"))
        assert audio["state"] == "streaming", audio
        if grid:
            print(machine.succeed(f"grep -i 'Grid DSP: {grid}' /tmp/{name}.log"))
        machine.succeed(space)
        machine.sleep(10)
        beat = status()["transport"]["beat"]
        assert beat > 0.3, beat
        print("Space played to beat", beat)
        machine.succeed(alice(f"grim /tmp/{name}.png"))
        machine.copy_from_machine(f"/tmp/{name}.png")
        machine.succeed(space)
        engine = int(machine.succeed("pgrep -u alice -f ' --blood$'"))
        machine.succeed(alice("swaymsg '[app_id=cadence-blood] kill'"))
        machine.wait_until_fails(f"kill -0 {engine}", timeout=timedelta(minutes=2))
        print("Window and engine closed")
  '';
}
