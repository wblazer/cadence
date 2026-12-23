{
  lib,
  callPackage,
  fetchurl,
  runCommand,
  mkShell,
  llvmPackages,
  autoPatchelfHook,
  makeBinaryWrapper,
  makeFontsConf,
  dejavu_fonts,
  python3,
  rsync,
  wgpu-native,
  harfbuzz,
  freetype,
  fontconfig,
  wayland,
  libxkbcommon,
  libxcb,
  vulkan-loader,
  sdkOnly ? false,
}:
let
  pins = lib.importJSON ./pins.json;
  fetch = name: fetchurl { inherit (pins.${name}) url sha256; };
  repo = ../..;
  hasScore = builtins.pathExists (repo + "/blood/score/package.blood");
  example = repo + "/blood/score/Example.score";
  hasSound = builtins.pathExists (repo + "/blood/sound/package.blood");
  libraries = [
    wgpu-native
    harfbuzz
    freetype
    fontconfig
    wayland
    libxkbcommon
    libxcb
  ];

  blood = llvmPackages.stdenv.mkDerivation {
    pname = "blood";
    version = "0.0.19";
    src = fetch "blood-0.0.19-linux-x86_64.tar.gz";
    sourceRoot = ".";
    nativeBuildInputs = [ autoPatchelfHook ];
    dontConfigure = true;
    dontBuild = true;
    dontStrip = true;
    installPhase = ''
      mkdir -p $out/bin
      cp -r blood blood-dev share std-store $out/bin/
      install -Dm644 -t $out/share/doc/blood LICENSE THIRD-PARTY-NOTICES.md UNICODE-LICENSE.txt
    '';
  };

  # The released standard library and UI, with this repository's Linux host patch.
  source = runCommand "blood-ui-source" { } ''
    mkdir $out
    tar -xzf ${fetch "src.tar.gz"} -C $out --strip-components=1 \
      blood-0.0.19/{std,pkg/ui,pkg/abi,pkg/verify,LICENSE}
    patch -d $out -p1 --fuzz=0 < ${./linux-host.patch}
  '';

  fonts = runCommand "cadence-fonts" { } (
    "mkdir $out\n"
    + lib.concatMapStrings (name: "cp ${fetch name} $out/${name}\n") (
      lib.filter (lib.hasSuffix ".ttf") (lib.attrNames pins)
    )
  );

  licenses = runCommand "cadence-licenses" { } (
    "mkdir $out\n"
    + lib.concatMapStrings (name: "cp ${fetch name} $out/${name}\n") (
      lib.filter (lib.hasSuffix ".txt") (lib.attrNames pins)
    )
  );

  # Blood clears the environment that Nix's compiler wrapper relies on, so restore it here.
  compiler = ''
    {
      echo '#!${llvmPackages.stdenv.shell}'
      export -p | grep -E '^declare -x NIX_(BINTOOLS|CC|CFLAGS|LDFLAGS|HARDENING|ENFORCE|STORE)(_|=)'
      echo 'export CPATH=${lib.getDev freetype}/include/freetype2:${lib.getDev harfbuzz}/include/harfbuzz'
      echo 'exec ${llvmPackages.stdenv.cc}/bin/clang "$@"'
    } > "$BLOOD_CC"
    chmod +x "$BLOOD_CC"
  '';

  bloodFiles = lib.fileset.toSource {
    root = repo;
    fileset = lib.fileset.intersection (lib.fileset.fileFilter (
      file: file.hasExt "blood" || file.hasExt "c" || file.hasExt "h"
    ) (repo + "/blood")) (
      lib.fileset.unions (
        lib.mapAttrsToList (name: _: repo + "/blood/${name}") (
          lib.filterAttrs (
            name: kind: kind == "regular" || builtins.elem name [ "link" "platform" "score" "sound" ]
          ) (builtins.readDir (repo + "/blood"))
        )
      )
    );
  };

  prepare = ''
    export HOME=$NIX_BUILD_TOP/home BLOOD_CC=$NIX_BUILD_TOP/clang BLOOD_JOBS=$NIX_BUILD_CORES
    ${compiler}
    cp -r ${source} $NIX_BUILD_TOP/work
    chmod -R u+w $NIX_BUILD_TOP/work
    rm -rf blood/platform
    cp -r blood $NIX_BUILD_TOP/work/
    cd $NIX_BUILD_TOP/work
  '';

  desk = llvmPackages.stdenv.mkDerivation {
    name = "cadence-blood-desk";
    src = bloodFiles;
    nativeBuildInputs = [ blood ];
    buildInputs = libraries;
    buildPhase = ''
      runHook preBuild
      ${prepare}
      mkdir -p $out/libexec
      build() {
        echo "$1" > workspace.blood
        blood build --release "$2" -o "$out/libexec/$3"
      }
      build ${lib.escapeShellArg "Workspace { members: ${builtins.toJSON (lib.importJSON ./members.json ++ [ "blood" ])} }"} cadence.main cadence-blood
      ${lib.optionalString hasScore ''
        build 'Workspace { members: ["std", "blood/score"] }' notation.main cadence-notation
      ''}
      runHook postBuild
    '';
    dontInstall = true;
    # Blood swaps in a stub for any library whose headers it cannot see, so check what was linked.
    doInstallCheck = true;
    installCheckPhase = ''
      for name in wayland-client xkbcommon xcb xcb-randr wgpu_native harfbuzz fontconfig freetype; do
        readelf -d $out/libexec/cadence-blood | grep -q "NEEDED.*lib$name\.so" || { echo "missing $name"; exit 1; }
      done
    '';
  };

  sound = llvmPackages.stdenv.mkDerivation {
    name = "cadence-blood-sound-library";
    src = lib.fileset.toSource {
      root = repo;
      fileset = lib.fileset.fileFilter (file: file.hasExt "blood") (repo + "/blood/sound");
    };
    nativeBuildInputs = [ blood ];
    buildPhase = ''
      runHook preBuild
      ${prepare}
      mkdir $out
      echo 'Workspace { members: ["std", "blood/sound"] }' > workspace.blood
      blood build --release cadence_sound --emit staticlib \
        --emit-header $out/cadence_sound.h -o $out/libcadence_sound.a
      runHook postBuild
    '';
    dontInstall = true;
  };

  engine = (callPackage (repo + "/nix/package.nix") { }).overrideAttrs {
    pname = "cadence-engine";
    doCheck = false;
  };

  gridEngine = engine.overrideAttrs (old: {
    pname = "cadence-engine-grid-blood";
    cargoBuildFlags = old.cargoBuildFlags ++ [
      "--features"
      "cadence-grid/blood-sound"
    ];
    CADENCE_BLOOD_SOUND = sound;
  });

  shell = mkShell.override { inherit (llvmPackages) stdenv; } {
    packages = [
      blood
      python3
      rsync
    ];
    buildInputs = libraries;
    CADENCE_BLOOD_SOURCE = source;
    BLOOD_UI_FONTS = fonts;
    LD_LIBRARY_PATH = lib.makeLibraryPath [ vulkan-loader ];
    shellHook = ''
      export BLOOD_CC=''${XDG_CACHE_HOME:-$HOME/.cache}/cadence-blood/nix-clang
      mkdir -p "$(dirname "$BLOOD_CC")"
      ${compiler}
    '';
  };

  notation = lib.optionalString hasScore "--set-default CADENCE_NOTATION ${desk}/libexec/cadence-notation";

  package =
    name: engine:
    runCommand "${name}-${engine.version}"
      {
        nativeBuildInputs = [ makeBinaryWrapper ];
        passthru = {
          inherit
            blood
            desk
            engine
            fonts
            licenses
            shell
            source
            compiler
            ;
        }
        // lib.optionalAttrs hasSound {
          bloodSound = package "cadence-blood-sound" gridEngine;
        };
        meta = {
          description = "Cadence with the Blood desktop and the Rust audio engine";
          mainProgram = "cadence-blood";
          platforms = [ "x86_64-linux" ];
        };
      }
      ''
        mkdir -p $out/bin $out/share/applications $out/share/doc
        ${lib.optionalString hasScore ''
          ln -s ${desk}/libexec/cadence-notation $out/bin/cadence-notation
        ''}
        ${lib.optionalString (builtins.pathExists example) ''
          install -Dm444 ${example} $out/share/cadence/Example.score
        ''}
        makeBinaryWrapper ${engine}/bin/cadence-studio $out/bin/cadence \
          ${notation}
        makeBinaryWrapper ${desk}/libexec/cadence-blood $out/bin/cadence-blood \
          --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath [ vulkan-loader ]} \
          --set-default CADENCE_ENGINE ${engine}/bin/cadence-studio \
          ${notation} \
          --set-default BLOOD_UI_FONTS ${fonts} \
          --set-default FONTCONFIG_FILE ${makeFontsConf { fontDirectories = [ dejavu_fonts.minimal ]; }}
        cp -r ${blood}/share/doc/blood $out/share/doc/blood
        ln -s ${engine}/share/doc/cadence $out/share/doc/cadence
        ln -s ${licenses} $out/share/doc/licenses
        ln -s ${engine}/share/icons $out/share/icons
        cat > $out/share/applications/cadence-blood.desktop <<EOF
        [Desktop Entry]
        Type=Application
        Name=Cadence Blood
        GenericName=Digital Audio Workstation
        Exec=$out/bin/cadence-blood
        Icon=dev.cadence.Studio
        StartupWMClass=cadence-blood
        Terminal=false
        Categories=AudioVideo;Audio;Music;
        EOF
      '';
in
if sdkOnly then
  { inherit blood desk fonts licenses shell source compiler; }
else
  package "cadence-blood" engine
