{
  nixpkgs,
  rust-overlay,
  system,
}:
let
  pkgs = import nixpkgs {
    inherit system;
    config = {
      allowUnfree = true;
      android_sdk.accept_license = true;
    };
    overlays = [ rust-overlay.overlays.default ];
  };

  buildTools = "36.0.0";
  compose =
    emulator:
    pkgs.androidenv.composeAndroidPackages {
      platformVersions = [ "36" ];
      buildToolsVersions = [ buildTools ];
      includeNDK = true;
      includeEmulator = emulator;
      includeSystemImages = emulator;
      systemImageTypes = [ "google_apis" ];
      abiVersions = [ "x86_64" ];
    };
  android = compose false;
  sdkOf = packages: "${packages.androidsdk}/libexec/android-sdk";
  sdk = sdkOf android;
  ndk = "${sdk}/ndk-bundle";

  rust = pkgs.rust-bin.stable.latest.default.override {
    targets = [
      "aarch64-linux-android"
      "armv7-linux-androideabi"
      "x86_64-linux-android"
    ];
  };

  abis = [
    {
      abi = "arm64-v8a";
      goarch = "arm64";
      clang = "aarch64-linux-android31-clang";
    }
    {
      abi = "armeabi-v7a";
      goarch = "arm";
      clang = "armv7a-linux-androideabi31-clang";
    }
    {
      abi = "x86_64";
      goarch = "amd64";
      clang = "x86_64-linux-android31-clang";
    }
  ];

  syncthingFor =
    {
      abi,
      goarch,
      clang,
    }:
    pkgs.syncthing.overrideAttrs (old: {
      pname = "syncthing-android-${abi}";
      env = old.env // {
        CGO_ENABLED = "1";
        GOARM = "7";
      };
      postPatch = ''
        substituteInPlace build.go --replace-fail 'b.WriteString("-w")' 'b.WriteString("-w -checklinkname=0")'
      '';
      buildPhase = ''
        runHook preBuild
        (
          export GOOS=linux GOARCH=amd64 CC=${pkgs.stdenv.cc}/bin/cc
          go build build.go
          go generate github.com/syncthing/syncthing/lib/api/auto github.com/syncthing/syncthing/cmd/infra/strelaypoolsrv/auto
        )
        ./build -goos android -goarch ${goarch} -cc ${ndk}/toolchains/llvm/prebuilt/linux-x86_64/bin/${clang} \
          -no-upgrade -version v${old.version} build syncthing
        runHook postBuild
      '';
      installPhase = ''
        install -Dm755 syncthing $out/${abi}/libsyncthing.so
      '';
      postInstall = "";
      meta = old.meta // {
        platforms = [ system ];
      };
    });

  syncthing = pkgs.symlinkJoin {
    name = "syncthing-android-${pkgs.syncthing.version}";
    paths = map syncthingFor abis;
  };
  shellFor =
    packages:
    let
      root = sdkOf packages;
    in
    pkgs.mkShell {
      packages = [
        rust
        pkgs.cargo-ndk
        pkgs.gradle
        pkgs.jdk17
        pkgs.android-tools
        packages.androidsdk
      ];
      ANDROID_HOME = root;
      ANDROID_SDK_ROOT = root;
      ANDROID_NDK_HOME = "${root}/ndk-bundle";
      JAVA_HOME = pkgs.jdk17.home;
      MEMO_SYNCTHING_LIBS = syncthing;
      GRADLE_OPTS = "-Dorg.gradle.project.android.aapt2FromMavenOverride=${root}/build-tools/${buildTools}/aapt2";
    };
in
{
  inherit syncthing;
  shell = shellFor (compose true);
  buildShell = shellFor android;
}
