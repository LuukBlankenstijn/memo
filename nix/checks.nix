{
  pkgs,
  home-manager,
  module,
  packages,
}:
let
  lib = pkgs.lib;

  pki = pkgs.runCommand "memo-test-pki" { nativeBuildInputs = [ pkgs.openssl ]; } ''
    mkdir $out && cd $out
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -keyout ca.key -out ca.pem \
      -days 3650 -subj /CN=memo-test-ca
    leaf() {
      openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -keyout $1.key -out $1.csr -subj /CN=$1
      printf 'subjectAltName=DNS:memo.test\nextendedKeyUsage=%s\n' $2 > $1.ext
      openssl x509 -req -in $1.csr -CA ca.pem -CAkey ca.key -CAcreateserial -out $1.pem -days 3650 -extfile $1.ext
    }
    leaf server serverAuth
    leaf device clientAuth
  '';

  memoSettings = {
    enable = true;
    registry = "https://memo.test:8443";
    discovery = "https://disco.test/";
    relay = "relay://relay.test:22067";
    clientCert = {
      certFile = "${pki}/device.pem";
      keyFile = "${pki}/device.key";
    };
    registryCaFile = "${pki}/ca.pem";
    encryptionPasswordFile = "/run/secrets/memo-password";
  };

  home = home-manager.lib.homeManagerConfiguration {
    inherit pkgs;
    modules = [
      module
      {
        home = {
          username = "alice";
          homeDirectory = "/home/alice";
          stateVersion = "25.11";
        };
        programs.memo = memoSettings;
      }
    ];
  };

  hm = home.config;
  execStart = hm.systemd.user.services.memo-agent.Service.ExecStart;
  agentConfig = lib.last (lib.splitString " " (toString execStart));
in
assert hm.services.syncthing.settings.folders == { };
assert hm.services.syncthing.settings.devices == { };
assert !hm.services.syncthing.overrideDevices && !hm.services.syncthing.overrideFolders;
assert hm.services.syncthing.settings.options.globalAnnounceServers == [ "https://disco.test/" ];
assert lib.elem "relay://relay.test:22067" hm.services.syncthing.settings.options.listenAddresses;
assert lib.elem packages.memo hm.home.packages;
{
  ffi-kotlin =
    let
      jna = pkgs.fetchurl {
        url = "https://repo1.maven.org/maven2/net/java/dev/jna/jna/5.19.1/jna-5.19.1.jar";
        hash = "sha256-T7FB3Y72sFhf/O6kvElgL7xjEvqXfixIh5TqPmqv7K4=";
      };
    in
    pkgs.runCommand "memo-ffi-kotlin"
      {
        nativeBuildInputs = [
          pkgs.kotlin
          pkgs.jdk21_headless
          pkgs.cargo
        ];
      }
      ''
        cp -r ${../.} source && chmod -R u+w source
        (cd source && HOME=$TMPDIR ${lib.getExe packages.memo-ffi} generate \
          ${packages.memo-ffi}/lib/libmemo_ffi.so --metadata-no-deps --language kotlin --no-format \
          --out-dir ../kotlin)
        kotlinc -nowarn -cp ${jna} $(find kotlin -name '*.kt') source/bindings/ffi/tests/kotlin/MemoTest.kt \
          -include-runtime -d test.jar
        HOME=$TMPDIR java -Djna.library.path=${packages.memo-ffi}/lib -Djava.io.tmpdir=$TMPDIR \
          -cp test.jar:${jna} MemoTestKt
        touch $out
      '';

  ffi-c = pkgs.runCommandCC "memo-ffi-c" { } ''
    cc -std=c11 -Wall -Wextra -Werror -D_DEFAULT_SOURCE -I${packages.memo-ffi}/include \
      ${../bindings/ffi/tests/c/memo_test.c} -L${packages.memo-ffi}/lib -lmemo_ffi -o memo-test
    LD_LIBRARY_PATH=${packages.memo-ffi}/lib TMPDIR=$TMPDIR ./memo-test
    touch $out
  '';

  home-manager-module =
    pkgs.runCommand "memo-home-manager-module" { nativeBuildInputs = [ pkgs.remarshal ]; }
      ''
        toml2json ${agentConfig} > config.json
        cat config.json
        check() { grep -q "$1" config.json || { echo "missing: $1"; exit 1; }; }
        check '"platform":"linux"'
        check '"url":"https://memo.test:8443"'
        check '"cert_file":"${pki}/device.pem"'
        check '"ca_file":"${pki}/ca.pem"'
        check '"path":"/home/alice/.local/share/memo"'
        check '"encryption_password_file":"/run/secrets/memo-password"'
        check '"url":"http://127.0.0.1:8384"'
        ${lib.getExe packages.memo-agent} --help > /dev/null
        test -f ${packages.noctalia-plugin}/memo/plugin.toml
        test ! -L ${packages.noctalia-plugin}/memo/lib/tokens.luau
        grep -q 'priority' ${packages.noctalia-plugin}/memo/lib/tokens.luau
        touch $out
      '';

  home-manager-vm = pkgs.testers.runNixOSTest {
    name = "memo-home-manager";
    nodes.machine = {
      imports = [ home-manager.nixosModules.home-manager ];
      home-manager.useUserPackages = true;
      virtualisation.memorySize = 2048;
      networking.hosts."127.0.0.1" = [ "memo.test" ];
      environment.systemPackages = [
        pkgs.curl
        pkgs.jq
      ];
      users.users.alice = {
        isNormalUser = true;
        uid = 1000;
        linger = true;
      };

      systemd.services.memo-registry = {
        wantedBy = [ "multi-user.target" ];
        serviceConfig = {
          ExecStart = "${lib.getExe packages.memo-registry} --db /var/lib/memo-registry/registry.db --listen 127.0.0.1:8080 --probe-listen 127.0.0.1:8081";
          StateDirectory = "memo-registry";
          DynamicUser = true;
        };
      };
      systemd.services.memo-registry-tls = {
        wantedBy = [ "multi-user.target" ];
        after = [ "memo-registry.service" ];
        serviceConfig = {
          ExecStart = "${lib.getExe pkgs.ghostunnel} server --listen 127.0.0.1:8443 --target 127.0.0.1:8080 --cert ${pki}/server.pem --key ${pki}/server.key --cacert ${pki}/ca.pem --allow-all";
          DynamicUser = true;
        };
      };

      home-manager.users.alice = {
        imports = [ module ];
        home.stateVersion = "25.11";
        programs.memo = memoSettings // {
          encryptionPasswordFile = null;
          reminders = false;
        };
      };
    };

    testScript = ''
      def as_alice(command):
          return f"su alice -c 'XDG_RUNTIME_DIR=/run/user/1000 {command}'"

      machine.wait_for_unit("memo-registry-tls.service")
      machine.wait_for_unit("user@1000.service")
      machine.wait_until_succeeds(as_alice("systemctl --user is-active syncthing.service"))
      machine.wait_until_succeeds(as_alice("systemctl --user is-active memo-agent.service"))

      registry = "curl -sf --cacert ${pki}/ca.pem --cert ${pki}/device.pem --key ${pki}/device.key https://memo.test:8443/devices"
      machine.wait_until_succeeds(f"{registry} | jq -e '.devices | length == 1'")
      print(machine.succeed(registry))

      key = "$(grep -o \"<apikey>[^<]*\" /home/alice/.local/state/syncthing/config.xml | cut -d\\> -f2)"
      syncthing = f"curl -sf -H X-API-Key:{key} http://127.0.0.1:8384"
      machine.wait_until_succeeds(f"{syncthing}/rest/config/folders/memo | jq -e '.type == \"sendreceive\" and .maxConflicts == -1 and .path == \"/home/alice/.local/share/memo\"'")
      machine.succeed(f"{syncthing}/rest/db/ignores?folder=memo | jq -e '.ignore == [\"(?d).memo-*.tmp\"]'")
      machine.succeed(f"{syncthing}/rest/config/options | jq -e '.urAccepted == -1 and (.listenAddresses | index(\"relay://relay.test:22067\"))'")

      machine.succeed("su - alice -c 'memo workspace add work'")
      machine.succeed("test -d /home/alice/.local/share/memo/work")
    '';
  };
}
