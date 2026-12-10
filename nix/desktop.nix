{
  pkgs,
  version,
  rust,
  src,
}:
let
  libraries = with pkgs; [
    wayland
    libxkbcommon
    vulkan-loader
    libxcb
    libx11
    fontconfig
    freetype
  ];
  rustPlatform = pkgs.makeRustPlatform {
    cargo = rust;
    rustc = rust;
  };
  desktopItem = pkgs.makeDesktopItem {
    name = "memo-desktop";
    desktopName = "memo";
    genericName = "Notes and todos";
    comment = "Notes and todos in workspaces, synced with Syncthing";
    exec = "memo-desktop";
    icon = "memo-desktop";
    startupWMClass = "memo-desktop";
    categories = [
      "Office"
      "Utility"
    ];
  };
in
{
  package = rustPlatform.buildRustPackage {
    pname = "memo-desktop";
    inherit version src;
    cargoRoot = "desktop";
    buildAndTestSubdir = "desktop";
    cargoLock.lockFile = ../desktop/Cargo.lock;
    nativeBuildInputs = [ pkgs.pkg-config ];
    buildInputs = libraries;
    MEMO_FC_MATCH = "${pkgs.fontconfig.bin}/bin/fc-match";
    doCheck = false;
    postInstall = ''
      install -Dm644 ${desktopItem}/share/applications/memo-desktop.desktop -t $out/share/applications
      install -Dm644 ${src}/desktop/assets/memo.svg $out/share/icons/hicolor/scalable/apps/memo-desktop.svg
    '';
    postFixup = ''
      patchelf --add-rpath ${pkgs.lib.makeLibraryPath libraries} $out/bin/memo-desktop
    '';
    meta.mainProgram = "memo-desktop";
  };

  shell = pkgs.mkShell {
    packages = with pkgs; [
      rust
      pkg-config
      xvfb-run
      mesa
    ];
    buildInputs = libraries;
    LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath libraries;
  };
}
