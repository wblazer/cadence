{
  description = "Cadence with the Blood desktop";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/f4a03c008967841f2a0b3cb7c436fc6fc31671f6";

  outputs =
    { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      cadence = pkgs.callPackage ./package.nix { };
    in
    {
      packages.${system} = {
        default = cadence;
        native = pkgs.callPackage ../studio/native.nix { sdk = cadence; };
        inherit (cadence) engine desk blood;
      }
      // pkgs.lib.optionalAttrs (cadence ? bloodSound) { blood-sound = cadence.bloodSound; };
      devShells.${system}.default = cadence.shell;
      checks.${system}.desktop = pkgs.callPackage ./check/nixos.nix (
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
        program = pkgs.lib.getExe cadence;
        meta.description = cadence.meta.description;
      };
    };
}
