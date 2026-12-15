//! Command-line interface definitions.

use clap::{Parser, Subcommand};
use clap_complete::Shell;

#[derive(Parser)]
#[command(
    name = "enva",
    version,
    about = "Enva — encrypted environment variable manager with per-app injection and web UI",
    long_about = "Enva manages encrypted secrets in a local vault and injects them as environment\n\
                   variables into applications.\n\n\
                   Usage patterns:\n  \
                   enva                          Start web UI and open browser (port from config/last used)\n  \
                   enva <APP> [ARGS...]          Launch app_path with secrets and forwarded args\n  \
                   enva --cmd \"<command>\" <APP> Inject env vars and exec a shell command\n  \
                   enva vault <subcommand>       Manage vault contents\n  \
                   enva serve [--no-open]        Start web UI (--no-open skips browser)\n  \
                   enva completions <shell>      Generate shell completion scripts\n  \
                   enva update                   Self-update from GitHub Releases\n  \
                   enva --env staging vault list Load .enva.staging.yaml overlay"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    /// Path to vault file
    #[arg(long, global = true, env = "ENVA_VAULT_PATH")]
    pub vault: Option<String>,

    /// Path to config file
    #[arg(long, global = true, env = "ENVA_CONFIG")]
    pub config: Option<String>,

    /// Environment name for config overlay (loads .enva.{env}.yaml)
    #[arg(long, global = true)]
    pub env: Option<String>,

    /// Vault password (prefer --password-stdin or ENVA_PASSWORD for scripts)
    #[arg(long, short = 'P', global = true, env = "ENVA_PASSWORD")]
    pub password: Option<String>,

    /// Read password from stdin
    #[arg(long, global = true)]
    pub password_stdin: bool,

    /// Run an arbitrary shell command with the selected app's injected env vars
    #[arg(long, global = true, value_name = "COMMAND")]
    pub cmd: Option<String>,

    /// Suppress non-essential output
    #[arg(short, long, global = true)]
    pub quiet: bool,

    /// Enable verbose output
    #[arg(short, long, global = true)]
    pub verbose: bool,
}

#[derive(Debug, Subcommand)]
pub enum LanCommands {
    /// Show LAN discovery/pairing state
    Status {
        /// Output JSON instead of human-readable text
        #[arg(long)]
        json: bool,
    },
    /// Browse for nearby Enva peers
    Discover {
        /// How long to listen, in seconds
        #[arg(long, default_value_t = 5)]
        timeout: u64,
        /// Output JSON
        #[arg(long)]
        json: bool,
    },
    /// Show paired peers
    Peers {
        /// Output JSON
        #[arg(long)]
        json: bool,
    },
    /// Start a pairing session and print its one-time code
    Pair {
        /// Seconds to wait for the other device
        #[arg(long, default_value_t = 120)]
        timeout: u64,
    },
    /// Accept a pairing code shown on another device
    Accept {
        /// Peer id, name, or host:port
        peer: String,
        /// One-time code shown on the other device
        #[arg(long)]
        code: String,
    },
    /// Remove a paired peer
    Unpair {
        /// Peer id
        peer: String,
    },
    /// Set the device name advertised to nearby peers
    Rename {
        /// New 1-64 character device name
        name: String,
    },
    /// Preview or apply vault/config sync with a paired peer
    Sync {
        /// Peer id or name
        peer: String,
        /// vault, config, or all
        #[arg(long, default_value = "vault")]
        scope: String,
        /// Merge remote vault into local (required to apply vault changes)
        #[arg(long)]
        merge: bool,
        /// Replace local vault with the remote vault
        #[arg(long, conflicts_with = "merge")]
        overwrite: bool,
        /// Keep local values for vault conflicts
        #[arg(long, requires = "merge")]
        prefer_local: bool,
        /// Keep remote values for vault conflicts
        #[arg(long, requires = "merge", conflicts_with = "prefer_local")]
        prefer_remote: bool,
        /// Push the resulting local vault/config back to the peer
        #[arg(long)]
        push: bool,
        /// Apply config changes (config scope)
        #[arg(long)]
        apply: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Vault management operations (init, set, get, list, delete, assign, etc.)
    Vault {
        #[command(subcommand)]
        cmd: VaultCommands,
    },
    /// Print local configuration and vault diagnostics
    Doctor {
        /// Emit diagnostics as JSON
        #[arg(long)]
        json: bool,
        /// Exit non-zero when the vault file is missing
        #[arg(long)]
        strict: bool,
    },
    /// Generate shell completion scripts
    Completions {
        /// Shell to generate completions for
        #[arg(value_enum)]
        shell: Shell,
    },
    /// Update the installed enva binary from GitHub Releases
    Update {
        /// Target release tag (defaults to the latest published release)
        #[arg(long)]
        version: Option<String>,
        /// Force reinstall the current version or allow downgrades
        #[arg(long)]
        force: bool,
        /// Check for an update without downloading or replacing the binary
        #[arg(long)]
        check: bool,
        /// Emit update check result as JSON (requires --check)
        #[arg(long)]
        json: bool,
    },
    /// Discover, pair with, and sync peers on the local network
    Lan {
        #[command(subcommand)]
        cmd: LanCommands,
    },
    /// Start the web configuration UI
    Serve {
        /// Port to listen on
        #[arg(short = 'p', long, default_value = "8080")]
        port: u16,
        /// Host to bind to
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Do not open the browser automatically
        #[arg(long)]
        no_open: bool,
        /// Enable LAN discovery and peer sync for this run
        #[arg(long)]
        lan: bool,
    },
    #[command(external_subcommand)]
    External(Vec<String>),
}

#[derive(Debug, Subcommand)]
pub enum VaultCommands {
    /// Create a new encrypted vault
    Init {
        /// Path for the new vault file
        #[arg(long)]
        vault: String,
    },
    /// Add or update a secret in the vault
    Set {
        /// Unique alias for the secret
        alias: String,
        /// Environment variable name
        #[arg(short, long)]
        key: String,
        /// Secret value
        #[arg(short = 'V', long, required_unless_present = "value_stdin")]
        value: Option<String>,
        /// Read the secret value from stdin (preserves the value; strips one
        /// trailing newline) and avoids OS argv length limits
        #[arg(long)]
        value_stdin: bool,
        /// Description
        #[arg(short, long, default_value = "")]
        description: String,
        /// Comma-separated tags
        #[arg(short, long, default_value = "")]
        tags: String,
    },
    /// Edit an existing secret (update individual fields without replacing all)
    Edit {
        /// Secret alias to edit
        alias: String,
        /// New environment variable name
        #[arg(short, long)]
        key: Option<String>,
        /// New secret value
        #[arg(short = 'V', long)]
        value: Option<String>,
        /// Read the new secret value from stdin (strips one trailing newline)
        #[arg(long)]
        value_stdin: bool,
        /// New description
        #[arg(short, long)]
        description: Option<String>,
        /// New comma-separated tags (replaces existing)
        #[arg(short, long)]
        tags: Option<String>,
    },
    /// Decrypt and print a secret
    Get {
        /// Secret alias
        alias: String,
    },
    /// List secrets in the vault
    List {
        /// Filter by app
        #[arg(short, long)]
        app: Option<String>,
        /// Emit metadata as JSON
        #[arg(long)]
        json: bool,
    },
    /// Delete a secret from the vault
    Delete {
        /// Secret alias
        alias: String,
        /// Skip confirmation
        #[arg(short, long)]
        yes: bool,
    },
    /// Assign a secret to an app
    Assign {
        /// Secret alias
        alias: String,
        /// App name
        #[arg(short, long)]
        app: String,
        /// Override env var name for injection
        #[arg(long = "as")]
        override_key: Option<String>,
    },
    /// Remove a secret from an app
    Unassign {
        /// Secret alias
        alias: String,
        /// App name
        #[arg(short, long)]
        app: String,
    },
    /// Export secrets or portable bundles
    Export {
        /// App name to export. Omit for all-secrets export.
        #[arg(short, long)]
        app: Option<String>,
        /// Output format (env, json, enva-json, yaml)
        #[arg(short, long, default_value = "env")]
        format: String,
        /// Write plaintext output to a file instead of stdout (0600 on Unix)
        #[arg(short, long)]
        output: Option<String>,
        /// Overwrite an existing output file
        #[arg(long)]
        force: bool,
    },
    /// Import secrets or portable bundles
    #[command(name = "import", visible_alias = "import-env")]
    Import {
        /// Path to the import file
        #[arg(long = "from")]
        from_file: String,
        /// Input format. Inferred from the file extension when omitted.
        #[arg(short, long)]
        format: Option<String>,
        /// App to assign flat env/json imports to. Omit to import into the pool only.
        #[arg(short, long)]
        app: Option<String>,
    },
    /// Upload the current vault to a remote SSH server
    Deploy {
        /// Remote target in the form user@host:/path/to/vault.json
        #[arg(long)]
        to: String,
        /// SSH port
        #[arg(long, default_value_t = 22)]
        ssh_port: u16,
        /// SSH password (falls back to SSH agent when omitted)
        #[arg(long, env = "ENVA_SSH_PASSWORD")]
        ssh_password: Option<String>,
        /// SSH private key path
        #[arg(long)]
        ssh_key: Option<String>,
        /// SSH private key passphrase
        #[arg(long, env = "ENVA_SSH_PASSPHRASE")]
        ssh_passphrase: Option<String>,
        /// Replace the remote vault if it already exists
        #[arg(long)]
        overwrite: bool,
    },
    /// Download a vault from a remote SSH server
    SyncFrom {
        /// Remote target in the form user@host:/path/to/vault.json
        #[arg(long = "from")]
        from: String,
        /// SSH port
        #[arg(long, default_value_t = 22)]
        ssh_port: u16,
        /// SSH password (falls back to SSH agent when omitted)
        #[arg(long, env = "ENVA_SSH_PASSWORD")]
        ssh_password: Option<String>,
        /// SSH private key path
        #[arg(long)]
        ssh_key: Option<String>,
        /// SSH private key passphrase
        #[arg(long, env = "ENVA_SSH_PASSPHRASE")]
        ssh_passphrase: Option<String>,
        /// Replace the local vault if it already exists
        #[arg(long, conflicts_with = "merge")]
        overwrite: bool,
        /// Merge remote vault into local instead of replacing
        #[arg(long)]
        merge: bool,
        /// Auto-resolve all conflicts by keeping local values (requires --merge)
        #[arg(long, requires = "merge", conflicts_with = "prefer_remote")]
        prefer_local: bool,
        /// Auto-resolve all conflicts by keeping remote values (requires --merge)
        #[arg(long, requires = "merge", conflicts_with = "prefer_local")]
        prefer_remote: bool,
    },
    /// Verify installation integrity
    SelfTest,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serve_short_port_flag_is_accepted() {
        let cli = Cli::try_parse_from(["enva", "serve", "-p", "9091"]).unwrap();
        assert!(cli.password.is_none());
        match cli.command.as_ref() {
            Some(Commands::Serve {
                port,
                host,
                no_open,
                lan,
            }) => {
                assert_eq!(*port, 9091);
                assert_eq!(host, "127.0.0.1");
                assert!(!no_open);
                assert!(!*lan);
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn serve_no_open_flag_is_accepted() {
        let cli = Cli::try_parse_from(["enva", "serve", "--no-open"]).unwrap();
        match cli.command.as_ref() {
            Some(Commands::Serve {
                port,
                host,
                no_open,
                lan,
            }) => {
                assert_eq!(*port, 8080);
                assert_eq!(host, "127.0.0.1");
                assert!(*no_open);
                assert!(!*lan);
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn password_short_flag_uses_uppercase_p() {
        let cli = Cli::try_parse_from(["enva", "-P", "secret", "vault", "list"]).unwrap();
        assert_eq!(cli.password.as_deref(), Some("secret"));
    }

    #[test]
    fn update_command_parses_version_and_force() {
        let cli =
            Cli::try_parse_from(["enva", "update", "--version", "v0.3.0", "--force"]).unwrap();
        match cli.command.as_ref() {
            Some(Commands::Update {
                version,
                force,
                check,
                json,
            }) => {
                assert_eq!(version.as_deref(), Some("v0.3.0"));
                assert!(*force);
                assert!(!*check);
                assert!(!*json);
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn update_command_parses_check_only() {
        let cli = Cli::try_parse_from(["enva", "update", "--check"]).unwrap();
        match cli.command.as_ref() {
            Some(Commands::Update {
                version,
                force,
                check,
                json,
            }) => {
                assert!(version.is_none());
                assert!(!*force);
                assert!(*check);
                assert!(!*json);
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn external_app_launch_arguments_preserve_leading_hyphen() {
        let cli = Cli::try_parse_from(["enva", "backend", "--port", "3000"]).unwrap();
        match cli.command.as_ref() {
            Some(Commands::External(args)) => {
                assert_eq!(
                    args,
                    &vec![
                        "backend".to_string(),
                        "--port".to_string(),
                        "3000".to_string()
                    ]
                );
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn external_app_launch_arguments_preserve_literal_separator() {
        let cli = Cli::try_parse_from(["enva", "backend", "--", "--literal"]).unwrap();
        match cli.command.as_ref() {
            Some(Commands::External(args)) => {
                assert_eq!(
                    args,
                    &vec![
                        "backend".to_string(),
                        "--".to_string(),
                        "--literal".to_string()
                    ]
                );
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn cmd_option_parses_before_external_app() {
        let cli = Cli::try_parse_from(["enva", "--cmd", "echo ok", "backend"]).unwrap();
        assert_eq!(cli.cmd.as_deref(), Some("echo ok"));
        match cli.command.as_ref() {
            Some(Commands::External(args)) => {
                assert_eq!(args, &vec!["backend".to_string()]);
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }
}
