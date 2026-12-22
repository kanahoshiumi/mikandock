# OpenAction Discord について

このディレクトリは [OpenAction Discord 0.5.2](https://github.com/OpenActionPlugins/discord) の改変版です。元のライセンスは [GPL-3.0](LICENSE.md) です。

`src/` に mikandock の RPC 認証・通話応答・切断に対応した Rust の変更を含みます。`pi/` は元の 0.5.2 に含まれていた設定画面のソースです。配布時に実際に使用するビルド済み設定画面とプラグインのメタデータ・画像は `../../runtime/plugins/me.amankhanna.oadiscord.sdPlugin/` にあります。Lua アダプターと一部の操作定義は mikandock 側で追加しています。

Windows バイナリはリポジトリルートで `cargo build --manifest-path plugin-src/discord/Cargo.toml --release --locked` としてビルドします。設定画面の元のビルドには `pi/package.json` と `pi/deno.lock` があり、元のプロジェクトでは `deno task build` を使用しています。このリポジトリの Windows 配布処理は、設定画面の再ビルドはせず、同梱されたビルド済みファイルを使います。
