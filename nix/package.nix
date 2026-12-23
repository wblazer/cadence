{
  lib,
  rustPlatform,
  pkg-config,
  desktop-file-utils,
  makeBinaryWrapper,
  makeFontsConf,
  dejavu_fonts,
  symlinkJoin,
  alsa-lib,
  alsa-plugins,
  pipewire,
  fontconfig,
  freetype,
  vulkan-loader,
  wayland,
  libxkbcommon,
  libxcb,
  libx11,
  libxi,
  libxcursor,
  libxrandr,
  libxfixes,
  libxext,
  libxrender,
}:
let
  appId = "dev.cadence.Studio";
  fonts = makeFontsConf { fontDirectories = [ dejavu_fonts.minimal ]; };
  plugins = symlinkJoin {
    name = "cadence-alsa-plugins";
    paths = [
      "${pipewire}/lib/alsa-lib"
      "${alsa-plugins}/lib/alsa-lib"
    ];
  };
  libraries = lib.makeLibraryPath [
    alsa-lib
    pipewire
    fontconfig
    freetype
    vulkan-loader
    wayland
    libxkbcommon
    libxcb
    libx11
    libxi
    libxcursor
    libxrandr
    libxfixes
    libxext
    libxrender
  ];
in
rustPlatform.buildRustPackage {
  pname = "cadence-studio";
  version = (builtins.fromTOML (builtins.readFile ../Cargo.toml)).workspace.package.version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../skills/cadence/SKILL.md
      ../skills/cadence/START.md
      ../skills/cadence/references/five-past.md
      ../skills/cadence/references/extensions.md
      ../skills/cadence/references/arranging.md
      ../skills/cadence/references/scores.md
      (lib.fileset.fileFilter (file: file.name == "Cargo.toml" || file.hasExt "rs") ../crates)
      (lib.fileset.fileFilter (file: file.hasExt "rs") ../blood/score)
      ../blood/score/Example.score
      ../crates/clap/vst3
      ../crates/stretch/stereo.cpp
      ../crates/stretch/vendor
      (lib.fileset.fileFilter (file: file.hasExt "cadence") ../crates/core/src/library)
      (lib.fileset.fileFilter (file: file.hasExt "cadenza") ../crates/extensions)
      (lib.fileset.fileFilter (file: file.hasExt "png" || file.hasExt "svg") ../crates/studio/assets)
      ../crates/studio/tests/fixtures
    ];
  };

  cargoLock = {
    lockFileContents = builtins.readFile ../Cargo.lock;
    outputHashes."rune-0.0.1" = "sha256-vCszb9MdtLvoaCl9Q4xyYfX6FSdL6Hw8LisTZ42MbC8=";
  };
  cargoBuildFlags = [
    "--locked"
    "-p"
    "cadence"
  ];
  cargoTestFlags = [ "--locked" ];

  nativeBuildInputs = [
    pkg-config
    makeBinaryWrapper
    desktop-file-utils
  ];
  buildInputs = [ alsa-lib ];

  postInstall = ''
    mkdir -p "$out/libexec" "$out/share/applications"
    mv "$out/bin/cadence" "$out/libexec/cadence-studio"
    install -Dm644 crates/clap/vst3/pluginterfaces/LICENSE.txt "$out/share/doc/cadence/steinberg-license.txt"
    install -Dm644 crates/clap/vst3/README.md "$out/share/doc/cadence/steinberg-credits.md"
    cp -r skills "$out/libexec/"
    install -Dm644 crates/stretch/vendor/LICENSE.txt "$out/share/licenses/cadence/stretch.txt"
    install -Dm644 crates/stretch/vendor/signalsmith-linear/LICENSE.txt "$out/share/licenses/cadence/linear.txt"
    makeBinaryWrapper "$out/libexec/cadence-studio" "$out/bin/cadence-studio" \
      --prefix LD_LIBRARY_PATH : "${libraries}" \
      --set-default FONTCONFIG_FILE "${fonts}" \
      --set-default ALSA_PLUGIN_DIR "${plugins}" \
      --set-default DISABLE_RTKIT 1

    icons="$out/share/icons/hicolor"
    install -Dm644 crates/studio/assets/cadence.png "$icons/512x512/apps/${appId}.png"
    install -Dm644 crates/studio/assets/cadence.svg "$icons/scalable/apps/${appId}.svg"
    cat > "$out/share/applications/${appId}.desktop" <<EOF
    [Desktop Entry]
    Type=Application
    Name=Cadence Studio
    GenericName=Digital Audio Workstation
    Comment=Write, arrange, mix and export music
    Exec=$out/bin/cadence-studio
    Icon=${appId}
    StartupWMClass=${appId}
    Terminal=false
    Categories=AudioVideo;Audio;Music;Midi;Recorder;Sequencer;
    Keywords=DAW;Piano Roll;Synthesizer;MIDI;Mixer;
    EOF
  '';

  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck
    desktop-file-validate "$out/share/applications/${appId}.desktop"
    for file in SKILL.md START.md references/five-past.md references/extensions.md references/arranging.md references/scores.md; do
      cmp "skills/cadence/$file" "$out/libexec/skills/cadence/$file"
    done
    test "$("$out/bin/cadence-studio" --version)" = "Cadence Studio $version"
    "$out/bin/cadence-studio" --help
    "$out/libexec/cadence-studio" mcp </dev/null
    runHook postInstallCheck
  '';

  meta = {
    description = "Native music workstation with a local MCP bridge";
    mainProgram = "cadence-studio";
    platforms = [ "x86_64-linux" ];
  };
}
