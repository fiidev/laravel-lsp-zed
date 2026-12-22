use std::fs;
use std::io::Write;
use std::path::Path;

use zed_extension_api::{self as zed, settings::LspSettings, LanguageServerId, Result, Worktree};

const SERVER_URL: &str =
    "https://github.com/fiidev/laravel-lsp/releases/latest/download/laravel-lsp.phar";
const SERVER_FILE: &str = "laravel-lsp.phar";
/// Version of the bundled PHP server expected by this extension. Bump alongside
/// `LaravelLsp\Server::VERSION` so stale downloads are refreshed.
const SERVER_VERSION: &str = "0.8.10";
const SERVER_VERSION_FILE: &str = "laravel-lsp.version";
const DOWNLOAD_TEMP_FILE: &str = "laravel-lsp.phar.download";
const LANGUAGE_SERVER_ID: &str = "laravel-lsp";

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
        let settings = LspSettings::for_worktree(LANGUAGE_SERVER_ID, worktree)?;
        let extra = ExtensionSettings::from_json(settings.settings.as_ref());
        let binary = settings.binary.as_ref();

        let mut env: Vec<(String, String)> = Vec::new();
        if let Some(binary_env) = binary.and_then(|binary| binary.env.as_ref()) {
            let mut entries: Vec<_> = binary_env.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            for (key, value) in entries {
                set_env(&mut env, key, value);
            }
        }
        if extra.debug == Some(true) {
            set_env(&mut env, "LARAVEL_LSP_DEBUG", "1");
        }
        if let Some(proxy) = extra.proxy {
            set_env(&mut env, "LARAVEL_LSP_PROXY", if proxy { "1" } else { "0" });
        }
        if let Some(phpactor) = extra.phpactor.as_deref() {
            set_env(&mut env, "LARAVEL_LSP_PHPACTOR", phpactor);
        }

        let extra_args = binary.and_then(|binary| binary.arguments.clone());
        let extra_path = extra
            .path
            .as_deref()
            .map(|path| expand_tilde(worktree, path));
        let binary_path = binary
            .and_then(|binary| binary.path.as_deref())
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(|path| expand_tilde(worktree, path));

        // 1. Explicit server script override (`settings.path`), then a
        //    `binary.path` pointing at a phar or PHP script. Both skip the
        //    download and run the script with PHP.
        if let Some(path) = extra_path {
            if is_usable_php_script(Path::new(&path)) {
                return php_command(worktree, &extra, path, extra_args, &env, None);
            }
            warn(&format!(
                "settings.path is not an existing PHP script or phar: {path}"
            ));
        }

        if let Some(path) = binary_path {
            let path_ref = Path::new(&path);
            if is_usable_php_script(path_ref) {
                return php_command(worktree, &extra, path, extra_args, &env, None);
            }
            if has_php_script_extension(path_ref) {
                return Err(format!(
                    "binary.path does not point to an existing PHP script or phar: {path}"
                ));
            }

            // Legacy behaviour: `binary.path` overrides the command itself
            // (for example a custom php binary or wrapper).
            let args = match extra_args {
                Some(mut args) => {
                    append_project_arg(&mut args, worktree);
                    args
                }
                None => {
                    let server = ensure_server(language_server_id)?;
                    default_args(&server, worktree)
                }
            };
            return Ok(zed::Command {
                command: path,
                args,
                env,
            });
        }

        // 2. Default path: make sure the expected server version is present and
        //    run it with PHP.
        if let Some(mut args) = extra_args {
            append_project_arg(&mut args, worktree);
            let php = resolve_php(worktree, &extra)?;
            return Ok(zed::Command {
                command: php,
                args,
                env,
            });
        }

        let server = ensure_server(language_server_id)?;
        php_command(worktree, &extra, server, None, &env, Some(worktree))
    }
}

fn php_command(
    worktree: &Worktree,
    extra: &ExtensionSettings,
    script: String,
    extra_args: Option<Vec<String>>,
    env: &[(String, String)],
    append_project: Option<&Worktree>,
) -> Result<zed::Command> {
    let php = resolve_php(worktree, extra)?;
    let mut args = vec![script];
    if let Some(extra_args) = extra_args {
        args.extend(extra_args);
    }
    if let Some(worktree) = append_project {
        append_project_arg(&mut args, worktree);
    }
    Ok(zed::Command {
        command: php,
        args,
        env: env.to_vec(),
    })
}

fn resolve_php(worktree: &Worktree, extra: &ExtensionSettings) -> Result<String> {
    if let Some(php) = extra.php.as_deref() {
        return Ok(expand_tilde(worktree, php));
    }
    worktree
        .which("php")
        .ok_or_else(|| "php was not found in PATH".to_string())
}

fn default_args(server: &str, worktree: &Worktree) -> Vec<String> {
    let mut args = vec![server.to_string()];
    append_project_arg(&mut args, worktree);
    args
}

fn append_project_arg(args: &mut Vec<String>, worktree: &Worktree) {
    let root = worktree.root_path();
    let root = root.trim();
    if root.is_empty() {
        return;
    }
    if args
        .iter()
        .any(|arg| arg == "--project" || arg.starts_with("--project="))
    {
        return;
    }
    args.push(format!("--project={root}"));
}

fn work_dir() -> std::path::PathBuf {
    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
}

fn server_path() -> std::path::PathBuf {
    work_dir().join(SERVER_FILE)
}

fn file_is_non_empty(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(metadata) => metadata.is_file() && metadata.len() > 0,
        Err(_) => false,
    }
}

fn has_php_script_extension(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    lower.ends_with(".phar") || lower.ends_with(".php")
}

/// True when `path` names or contains a PHP script / phar. If the WASI sandbox
/// hides a path outside the extension work directory we trust the extension so
/// user-supplied paths still work.
fn is_usable_php_script(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(metadata) => {
            metadata.is_file() && metadata.len() > 0 && looks_like_php_script(path)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => has_php_script_extension(path),
    }
}

fn looks_like_php_script(path: &Path) -> bool {
    if has_php_script_extension(path) {
        return true;
    }
    match fs::read(path) {
        Ok(contents) => {
            let head = &contents[..contents.len().min(256)];
            let head = String::from_utf8_lossy(head);
            head.starts_with("#!/usr/bin/env php")
                || head.starts_with("#!/usr/bin/php")
                || head.trim_start().starts_with("<?php")
        }
        Err(_) => false,
    }
}

fn expansion_home(worktree: &Worktree) -> Option<String> {
    worktree
        .shell_env()
        .into_iter()
        .find(|(key, _)| key == "HOME")
        .map(|(_, value)| value)
        .or_else(|| std::env::var("HOME").ok())
}

fn expand_tilde(worktree: &Worktree, raw: &str) -> String {
    let raw = raw.trim();
    if raw == "~" || raw.starts_with("~/") {
        if let Some(home) = expansion_home(worktree) {
            let home = home.trim_end_matches(['/', '\\']).to_string();
            if raw == "~" {
                return home;
            }
            return format!("{home}{}", &raw[1..]);
        }
    }
    raw.to_string()
}

fn ensure_server(language_server_id: &LanguageServerId) -> Result<String> {
    let server = server_path();
    let marker = work_dir().join(SERVER_VERSION_FILE);
    let installed_version = fs::read_to_string(&marker)
        .ok()
        .map(|version| version.trim().to_string());
    let has_current_server = file_is_non_empty(&server);

    if has_current_server && installed_version.as_deref() == Some(SERVER_VERSION) {
        return Ok(server.to_string_lossy().into_owned());
    }

    zed::set_language_server_installation_status(
        language_server_id,
        &zed::LanguageServerInstallationStatus::Downloading,
    );

    let temp = work_dir().join(DOWNLOAD_TEMP_FILE);
    let _ = fs::remove_file(&temp);

    let download_result = zed::download_file(
        SERVER_URL,
        DOWNLOAD_TEMP_FILE,
        zed::DownloadedFileType::Uncompressed,
    )
    .and_then(|_| {
        if !file_is_non_empty(&temp) {
            return Err(format!("downloaded file {DOWNLOAD_TEMP_FILE} is missing or empty"));
        }
        if let Err(err) = fs::rename(&temp, &server) {
            warn(&format!(
                "could not replace {SERVER_FILE} directly ({err}); retrying after removing the old file"
            ));
            match fs::remove_file(&server) {
                Ok(()) => {}
                Err(remove_err) if remove_err.kind() == std::io::ErrorKind::NotFound => {}
                Err(remove_err) => {
                    return Err(format!("failed to replace existing {SERVER_FILE}: {remove_err}"));
                }
            }
            fs::rename(&temp, &server).map_err(|rename_err| {
                format!("failed to move downloaded server into place: {rename_err}")
            })?;
        }
        Ok(())
    });

    match download_result {
        Ok(()) => {
            if let Err(err) = fs::write(&marker, format!("{SERVER_VERSION}\n")) {
                warn(&format!("failed to write {SERVER_VERSION_FILE}: {err}"));
            }
            zed::set_language_server_installation_status(
                language_server_id,
                &zed::LanguageServerInstallationStatus::None,
            );
            Ok(server.to_string_lossy().into_owned())
        }
        Err(error) => {
            let _ = fs::remove_file(&temp);
            if file_is_non_empty(&server) {
                warn(&format!(
                    "failed to update {SERVER_FILE} to {SERVER_VERSION}: {error}; using the existing server"
                ));
                zed::set_language_server_installation_status(
                    language_server_id,
                    &zed::LanguageServerInstallationStatus::None,
                );
                Ok(server.to_string_lossy().into_owned())
            } else {
                let message = format!("failed to download {SERVER_FILE}: {error}");
                zed::set_language_server_installation_status(
                    language_server_id,
                    &zed::LanguageServerInstallationStatus::Failed(message.clone()),
                );
                Err(message)
            }
        }
    }
}

fn set_env(env: &mut Vec<(String, String)>, key: &str, value: &str) {
    if let Some(existing) = env.iter_mut().find(|(existing_key, _)| existing_key == key) {
        existing.1 = value.to_string();
    } else {
        env.push((key.to_string(), value.to_string()));
    }
}

/// zed_extension_api 0.7 has no logging or filesystem module; stderr is the
/// only channel available from the WASI sandbox.
fn warn(message: &str) {
    let _ = writeln!(std::io::stderr(), "[laravel-lsp] {message}");
}

#[derive(Default)]
struct ExtensionSettings {
    path: Option<String>,
    php: Option<String>,
    phpactor: Option<String>,
    debug: Option<bool>,
    proxy: Option<bool>,
}

impl ExtensionSettings {
    fn from_json(value: Option<&zed::serde_json::Value>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        let string = |key: &str| {
            value
                .get(key)
                .and_then(|entry| entry.as_str())
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .map(ToOwned::to_owned)
        };
        let boolean = |key: &str| value.get(key).and_then(|entry| entry.as_bool());

        Self {
            path: string("path"),
            php: string("php"),
            phpactor: string("phpactor"),
            debug: boolean("debug"),
            proxy: boolean("proxy"),
        }
    }
}

zed::register_extension!(LaravelLspExtension);
