let
  pkgs = (builtins.getFlake "nixpkgs").legacyPackages.${builtins.currentSystem};
  inherit (pkgs) lib;
  runtime = with pkgs; [
    vulkan-loader alsa-lib libxkbcommon wayland fontconfig libxcb libx11
    libxi libxcursor pipewire libxrandr libxfixes libxext libxrender
  ];
  plugins = pkgs.symlinkJoin {
    name = "cadence-alsa-plugins";
    paths = [ "${pkgs.pipewire}/lib/alsa-lib" "${pkgs.alsa-plugins}/lib/alsa-lib" ];
  };
in
pkgs.writeText "cadence-env" ''
  export LD_LIBRARY_PATH="${lib.makeLibraryPath runtime}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  export PKG_CONFIG_PATH="${pkgs.alsa-lib.dev}/lib/pkgconfig''${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
  export ALSA_PLUGIN_DIR="${plugins}"
  export DISABLE_RTKIT=1
''
