{
  description = "Cadence Native (compatibility entry point)";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/f4a03c008967841f2a0b3cb7c436fc6fc31671f6";
  outputs = inputs: (import ../../flake.nix).outputs inputs;
}
