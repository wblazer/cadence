{
  description = "Cadence with the Blood desktop";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/f4a03c008967841f2a0b3cb7c436fc6fc31671f6";

  outputs =
    { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      hybrid = builtins.pathExists (../.. + "/Cargo.toml");
      sdk = pkgs.callPackage ./package.nix { sdkOnly = true; };
      native = pkgs.callPackage ../studio/native.nix { inherit sdk; };
      cadence = pkgs.callPackage ./package.nix { };
    in
    {
      packages.${system} = {
        default = if hybrid then cadence else native;
        inherit native;
        inherit (sdk) desk blood;
      }
      // pkgs.lib.optionalAttrs hybrid { inherit (cadence) engine; }
      // pkgs.lib.optionalAttrs (hybrid && cadence ? bloodSound) { blood-sound = cadence.bloodSound; };
      devShells.${system}.default = sdk.shell;
      checks.${system}.desktop = if !hybrid then native else pkgs.callPackage ./check/nixos.nix (
        if cadence ? bloodSound then
          {
            cadence = cadence.bloodSound;
            grid = [
              "blood"
              "rust"
            ];
          }
        else
          { inherit cadence; }
      );
      apps.${system}.default = {
        type = "app";
        program = pkgs.lib.getExe (if hybrid then cadence else native);
        meta.description = if hybrid then cadence.meta.description else native.meta.description;
      };
    };
}
