packages:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.memo;
  defaults = packages.${pkgs.stdenv.hostPlatform.system};
  toml = pkgs.formats.toml { };

  agentConfig = toml.generate "memo-agent.toml" {
    platform = "linux";
    addresses = [ "dynamic" ];
    registry = {
      url = cfg.registry;
      cert_file = cfg.clientCert.certFile;
      key_file = cfg.clientCert.keyFile;
    }
    // lib.optionalAttrs (cfg.registryCaFile != null) { ca_file = cfg.registryCaFile; };
    syncthing.url = "http://${config.services.syncthing.guiAddress}";
    folder = {
      path = cfg.dataDir;
    }
    // lib.optionalAttrs (cfg.encryptionPasswordFile != null) {
      encryption_password_file = cfg.encryptionPasswordFile;
    };
    reminders.enable = cfg.reminders;
  };
in
{
  options.programs.memo = {
    enable = lib.mkEnableOption "memo, notes and todos in workspaces synced through Syncthing";

    registry = lib.mkOption {
      type = lib.types.strMatching "https://.+";
      example = "https://memo.example.org";
      description = "Registry base URL. Reached with the device certificate (mutual TLS).";
    };

    discovery = lib.mkOption {
      type = lib.types.str;
      example = "https://disco.example.org/?id=…";
      description = ''
        Own Syncthing discovery server (stdiscosrv). Append `?id=<server device ID>` when its certificate is
        self-signed.
      '';
    };

    relay = lib.mkOption {
      type = lib.types.strMatching "relay://.+";
      example = "relay://relay.example.org:22067/?id=…";
      description = "Own Syncthing relay (strelaysrv). Public relays stay off.";
    };

    clientCert = {
      certFile = lib.mkOption {
        type = lib.types.str;
        description = "Device client certificate (PEM). Read again for every registry request, so renewals apply.";
      };
      keyFile = lib.mkOption {
        type = lib.types.str;
        description = "Key of the device client certificate (PEM).";
      };
    };

    registryCaFile = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = "CA bundle that signed the registry's server certificate. Unset: system roots.";
    };

    encryptionPasswordFile = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = ''
        File holding the folder password for the untrusted server peer, e.g. a sops secret. Unset: the folder is
        never shared with server peers.
      '';
    };

    dataDir = lib.mkOption {
      type = lib.types.str;
      default = "${config.xdg.dataHome}/memo";
      defaultText = lib.literalExpression ''"''${config.xdg.dataHome}/memo"'';
      description = "Data folder. The CLI and the Noctalia plugin use this path by default; keep the default.";
    };

    reminders = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Show due todos as desktop notifications.";
    };

    package = lib.mkOption {
      type = lib.types.package;
      default = defaults.memo;
      defaultText = lib.literalMD "the memo CLI from this flake";
      description = "The memo CLI.";
    };

    agentPackage = lib.mkOption {
      type = lib.types.package;
      default = defaults.memo-agent;
      defaultText = lib.literalMD "memo-agent from this flake";
      description = "The memo agent.";
    };
  };

  config = lib.mkIf cfg.enable {
    home.packages = [ cfg.package ];

    services.syncthing = {
      enable = true;
      overrideDevices = false;
      overrideFolders = false;
      settings.options = {
        globalAnnounceServers = [ cfg.discovery ];
        globalAnnounceEnabled = true;
        listenAddresses = [
          "tcp://0.0.0.0:22000"
          "quic://0.0.0.0:22000"
          cfg.relay
        ];
        relaysEnabled = true;
        urAccepted = -1;
        crashReportingEnabled = false;
        autoUpgradeIntervalH = 0;
      };
    };

    systemd.user.services.memo-agent = {
      Unit = {
        Description = "memo agent: Syncthing membership and reminders";
        Wants = [ "syncthing.service" ];
        After = [
          "syncthing.service"
          "syncthing-init.service"
        ];
        X-Restart-Triggers = [ "${agentConfig}" ];
      };
      Service = {
        ExecStart = "${lib.getExe cfg.agentPackage} --config ${agentConfig}";
        Restart = "on-failure";
        RestartSec = 10;
      };
      Install.WantedBy = [ "default.target" ];
    };
  };
}
