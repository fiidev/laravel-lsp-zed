use zed_extension_api::{self as zed, settings::LspSettings, LanguageServerId, Result, Worktree};

const SERVER_URL: &str =
    "https://github.com/fiidev/laravel-lsp/releases/latest/download/laravel-lsp.phar";
const SERVER_FILE: &str = "laravel-lsp.phar";

struct LaravelLspExtension;

impl zed::Extension for LaravelLspExtension {
    fn new() -> Self {
        Self
    }

    fn language_server_command(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &Worktree,
    ) -> Result<zed::Command> {
        let php = worktree
            .which("php")
            .ok_or_else(|| "php was not found in PATH".to_string())?;

        if !std::path::Path::new(SERVER_FILE).exists() {
            zed::set_language_server_installation_status(
                language_server_id,
                &zed::LanguageServerInstallationStatus::Downloading,
            );
            zed::download_file(SERVER_URL, SERVER_FILE, zed::DownloadedFileType::Uncompressed)
                .map_err(|error| format!("failed to download {SERVER_FILE}: {error}"))?;
            zed::set_language_server_installation_status(
                language_server_id,
                &zed::LanguageServerInstallationStatus::None,
            );
        }

        let settings = LspSettings::for_worktree(language_server_id.as_ref(), worktree)?;
        let (command, args) = match settings.binary {
            Some(binary) => (
                binary.path.unwrap_or(php),
                binary.arguments.unwrap_or_else(default_args),
            ),
            None => (php, default_args()),
        };

        Ok(zed::Command {
            command,
            args,
            env: Default::default(),
        })
    }
}

fn default_args() -> Vec<String> {
    let server = std::env::current_dir()
        .map(|dir| dir.join(SERVER_FILE))
        .unwrap_or_else(|_| std::path::PathBuf::from(SERVER_FILE));

    vec![server.to_string_lossy().to_string()]
}

zed::register_extension!(LaravelLspExtension);
