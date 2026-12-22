{
  description = "Cadence Studio · native music workstation";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/f4a03c008967841f2a0b3cb7c436fc6fc31671f6";

  outputs =
    { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      studio = pkgs.callPackage ./nix/package.nix { };
    in
    {
      packages.${system} = {
        default = studio;
        cadence-studio = studio;
      };

      checks.${system}.cadence-studio = studio;

      apps.${system}.default = {
        type = "app";
        program = pkgs.lib.getExe studio;
        meta.description = studio.meta.description;
      };
    };
}
