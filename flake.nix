{
  description = "Cadence Native · music workstation in Blood";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/f4a03c008967841f2a0b3cb7c436fc6fc31671f6";

  outputs =
    { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      sdk = pkgs.callPackage ./blood/platform/package.nix { };
      native = pkgs.callPackage ./blood/studio/native.nix { inherit sdk; };
    in
    {
      packages.${system} = {
        default = native;
        inherit native;
        inherit (sdk) blood desk;
      };

      checks.${system}.desktop = native;
      devShells.${system}.default = sdk.shell;

      apps.${system}.default = {
        type = "app";
        program = pkgs.lib.getExe native;
        meta.description = native.meta.description;
      };
    };
}
