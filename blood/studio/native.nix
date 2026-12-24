{
  lib,
  llvmPackages,
  binutils-unwrapped,
  alsa-lib,
  libsndfile,
  ffmpeg-headless,
  openssl,
  python3,
  rsync,
  makeWrapper,
  makeFontsConf,
  dejavu_fonts,
  vulkan-loader,
  sdk,
}:
let
  repo = ../..;
  icon = repo + "/crates/studio/assets/cadence.png";
in
llvmPackages.stdenv.mkDerivation {
  pname = "cadence-native";
  version = "0.2.0";
  src = lib.fileset.toSource {
    root = repo;
    fileset = lib.fileset.unions [
      (lib.fileset.difference (repo + "/blood") (
        lib.fileset.fileFilter (f: f.hasExt "rs" || f.hasExt "nix") (repo + "/blood")
      ))
      (repo + "/crates/stretch/vendor")
      (repo + "/crates/clap/vst3")
      (repo + "/skills/cadence")
    ];
  };
  nativeBuildInputs = [
    sdk.blood
    binutils-unwrapped
    python3
    rsync
    makeWrapper
  ];
  buildInputs = [ alsa-lib libsndfile openssl ];
  postPatch = ''
    patchShebangs blood
    substituteInPlace blood/imports/movie.c \
      --replace-fail '"/usr/bin"' '"${lib.getBin ffmpeg-headless}/bin"'
  '';
  buildPhase = ''
    runHook preBuild
    export HOME="$NIX_BUILD_TOP/home" BLOOD_CC="$NIX_BUILD_TOP/clang"
    export CADENCE_BLOOD_SOURCE=${sdk.source}
    export BLOOD_JOBS=$NIX_BUILD_CORES
    ${sdk.compiler}
    export PATH=${binutils-unwrapped}/bin:$PATH
    blood/studio/build "$NIX_BUILD_TOP/bin"
    runHook postBuild
  '';
  installPhase = ''
    runHook preInstall
    mkdir -p $out/{bin,libexec/catalog,share/{applications,doc,icons/hicolor/256x256/apps,cadence}}
    install -m755 "$NIX_BUILD_TOP/bin"/cadence-{studio,plugin-worker} blood/studio/launch $out/libexec
    ln -s ${sdk.desk}/libexec/cadence-blood $out/libexec/cadence-window
    ln -s ${sdk.desk}/libexec/cadence-notation $out/bin/cadence-notation
    ln -s ${sdk.fonts} $out/libexec/fonts
    ln -s ${sdk.licenses} $out/share/doc/licenses
    cp -r ${sdk.blood}/share/doc/blood $out/share/doc/blood
    cp -r skills $out/share/cadence/skills
    cp crates/stretch/vendor/LICENSE.txt $out/share/doc/Signalsmith-Stretch.txt
    cp crates/stretch/vendor/signalsmith-linear/LICENSE.txt $out/share/doc/Signalsmith-Linear.txt
    cp blood/plugins/worker/clap/LICENSE $out/share/doc/CLAP.txt
    cp crates/clap/vst3/pluginterfaces/LICENSE.txt $out/share/doc/Steinberg.txt
    cp blood/score/Example.score $out/share/cadence/
    cp ${icon} $out/share/icons/hicolor/256x256/apps/dev.cadence.Native.png
    if [ -d blood/catalog/assets ]; then cp -R blood/catalog/assets/. $out/libexec/catalog; fi
    makeWrapper $out/libexec/launch $out/bin/cadence-native \
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath [ vulkan-loader ]} \
      --set-default FONTCONFIG_FILE ${makeFontsConf { fontDirectories = [ dejavu_fonts.minimal ]; }}
    cat > $out/share/applications/cadence-native.desktop <<EOF
    [Desktop Entry]
    Type=Application
    Name=Cadence Native
    GenericName=Digital Audio Workstation
    Exec=$out/bin/cadence-native %f
    Icon=dev.cadence.Native
    Terminal=false
    Categories=AudioVideo;Audio;Music;
    EOF
    runHook postInstall
  '';
  doInstallCheck = true;
  installCheckPhase = ''
    readelf -d $out/libexec/cadence-studio | grep -q 'NEEDED.*libasound.so'
    env -i LD_TRACE_LOADED_OBJECTS=1 $out/libexec/cadence-plugin-worker > worker-libs
    grep -q 'libcrypto.so.3 =>' worker-libs
    if grep -q 'not found' worker-libs; then cat worker-libs; exit 1; fi
    $out/bin/cadence-native ctl describe >/dev/null
    $out/bin/cadence-notation < blood/score/Example.score
  '';
  meta = {
    description = "Cadence desktop, studio, sequencer and renderer in Blood";
    mainProgram = "cadence-native";
    platforms = [ "x86_64-linux" ];
  };
}
