# 同梱物とライセンス

mikandock 本体のライセンスは [MIT](LICENSE) です。以下の同梱物と依存関係には、それぞれのライセンスが適用されます。

- **OpenAction Discord 0.5.2**: [OpenActionPlugins/discord](https://github.com/OpenActionPlugins/discord) の改変版。[GPL-3.0](plugin-src/discord/LICENSE.md)。Rust ソースと設定画面のソースは `plugin-src/discord`、実行時に使う設定画面や画像は `runtime/plugins/me.amankhanna.oadiscord.sdPlugin` にあります。変更点とビルドについては [説明](plugin-src/discord/UPSTREAM.md) を参照してください。
- **discord-ipc-rust**: [nekename/discord-ipc-rust](https://github.com/nekename/discord-ipc-rust) の改変版を `plugin-src/discord-ipc-rust` に含みます。同梱の Cargo.toml は MIT を指定しています。元の配布ソースには独立したライセンス本文がありません。
- **Node.js**: Windows 配布物に同梱します。[ライセンス](runtime/NODE-LICENSE.txt)。
- **Lua**: [ライセンスと著作権表示](LUA-LICENSES.txt)。
- Rust と JavaScript の依存関係はそれぞれの `Cargo.lock`、`pnpm-lock.yaml` に記録しています。各依存物のライセンスも適用されます。
