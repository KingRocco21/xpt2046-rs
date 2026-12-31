{
  tackOverrides ? {},
  inputs ? import ./.tack {overrides = tackOverrides;},
}: let
  pkgs = import inputs.nixpkgs {
    overlays = [(import inputs.rust-overlay)];
  };
in
  pkgs.mkShell {
    packages = with pkgs; [
      (rust-bin.stable.latest.default.override {
        extensions = [
          "rust-src"
          "rust-analyzer"
        ];
      })
    ];
  }
