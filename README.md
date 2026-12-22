# Laravel LSP for Zed

Laravel-aware PHP language server: models, facades, routes, requests, validation,
endpoints, diagnostics and code actions.

The extension downloads `laravel-lsp.phar` from the latest release of
[fiidev/laravel-lsp](https://github.com/fiidev/laravel-lsp) into its work directory
and runs it with `php` from your `PATH` (or the configured `php` path).

The download is version-aware: `laravel-lsp.version` records the server version
this extension expects (`0.6.0`). When the expected version changes or the phar
is missing/empty, the extension shows the `Downloading` status and replaces
`laravel-lsp.phar` atomically via a temporary file. If the download or update
fails and a previous phar exists, the existing phar is used; otherwise the
installation status is set to `Failed` and an error is returned.

## Settings

```json
{
  "lsp": {
    "laravel-lsp": {
      "binary": {
        "path": "/home/me/laravel-lsp/laravel-lsp.phar",
        "arguments": [],
        "env": {}
      },
      "settings": {
        "debug": true,
        "proxy": true,
        "phpactor": "/home/me/.local/share/zed/extensions/work/php/phpactor-2026.11.22.0/phpactor.phar",
        "php": "/usr/bin/php",
        "path": "/home/me/laravel-lsp/laravel-lsp.phar"
      }
    }
  }
}
```

- `binary.path`: if it points at a `.phar` or `.php` script (or a PHP script
  with a `#!/usr/bin/env php` shebang), that script is run with `php` and the
  download is skipped. `binary.arguments` are appended after the script.
  Any other path keeps the legacy behaviour of overriding the command itself
  (for example a custom `php` binary or wrapper), with the default server path
  passed as its argument unless `binary.arguments` is set.
- `settings.path`: explicit server phar/script override, same as above, and
  skips the download. `binary.arguments` are appended after it.
- `settings.php`: path to the `php` binary; defaults to `php` from `PATH`.
- `settings.debug`: when `true`, sets `LARAVEL_LSP_DEBUG=1`.
- `settings.proxy`: sets `LARAVEL_LSP_PROXY=1` (`true`) or `LARAVEL_LSP_PROXY=0`
  (`false`). When unset, the server default (proxy enabled) applies.
- `settings.phpactor`: sets `LARAVEL_LSP_PHPACTOR` to a specific phpactor
  binary/phar path.
- `binary.env`: extra environment variables; `settings` overrides win over
  `binary.env` for the keys above.
- `~` and `~/...` in paths are expanded using `HOME`.

By default the server is started as `php <phar> --project=<worktree-root>`
(unless `binary.arguments` replaces the default arguments, or the arguments
already contain `--project`).

## phpactor integration

The Laravel LSP server can proxy phpactor for PHP diagnostics and completion.
phpactor discovery order in the server:

1. `LARAVEL_LSP_PHPACTOR` environment variable (set via `settings.phpactor`).
2. `~/.local/share/zed/extensions/work/php/phpactor-*/phpactor.phar`
   (installed by the Zed PHP extension).
3. `phpactor` on `PATH`.

Set `LARAVEL_LSP_PROXY=0` (`settings.proxy: false`) to disable the proxy
entirely. Set `LARAVEL_LSP_DEBUG=1` (`settings.debug: true`) to enable server
stderr logging (visible in Zed's extension/language server logs).

## Building

Requires the `wasm32-wasip2` target (`rustup target add wasm32-wasip2`):

```sh
cargo build --target wasm32-wasip2 --release
```

The output is `target/wasm32-wasip2/release/laravel_lsp_zed.wasm`.

Note: `zed_extension_api` 0.7.0 has no filesystem or logging module, so the
extension uses `std::fs`/`stderr` inside the WASI sandbox. Paths outside the
extension work directory may not be inspectable there; the extension trusts
`.phar`/`.php` extensions in that case.
