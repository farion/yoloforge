# Startup configuration

The supported upgrade bridge starts at YoloForge **0.2.142**, inclusively.
Earlier installations must first complete an upgrade to at least 0.2.142 using
the previous release line. See the [complete upgrade path](bridge-upgrade.md).
The obsolete `factoryd --check-storage-migration` preflight, which only accepted
storage schemas 72–76, is no longer a startup mode; the CLI rejects it as an
unknown argument before opening storage or starting services.

Current `factoryd` options remain:

| Option | Purpose / default |
| --- | --- |
| `--listen` | Listen address; `127.0.0.1:7432`. |
| `--database` | Local state prefix; `.factory-data/factory`. |
| `--project-sync-root` | Persistent bare Git repository directory. |
| `--allow-container-network` | Explicitly permit a non-loopback container bind. |
| `--push-config` | Private notification configuration file. |
| `--claude-agent-config-dir` | Explicit Claude Agent login directory for a single-user Factory. |

Use the binary's `--help` for the current interface. This cleanup does not
remove current `factory-cli` commands, runner startup modes, or desktop smoke
test options.
