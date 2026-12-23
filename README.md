# mikandock

Stream Dock N3 の液晶キー・ボタン・ノブに操作を割り当てる Windows アプリです。GUI と CLI を用意しています。公式ソフトのインストールは不要です。

## 主な機能

- キー、ショートカット、アプリ起動、Lua スクリプトなどの割り当て
- プロファイルの作成・並べ替えとページの切り替え、前面アプリに応じた切り替え
- 画像・GIF・APNG と、6キーを使った動画表示
- Discord、komorebi などのプラグイン、一部 Stream Deck プラグインとの互換性
- ログイン時の自動起動と通知領域への格納

対応機器は有線 Stream Dock N3 の検証済みファームウェアです。macOS と Linux は未検証です。[対応範囲と使い方](docs/guide.md)を確認してください。

## Windows で始める

1. Releases の Windows x64 ZIP を展開し、`mikandock.exe` を起動します。`runtime` フォルダーも一緒に置いてください。
2. 「割り当て」でキーやノブに操作を設定し、「変更を保存」を押します。
3. N3 を接続し、「開始」を押します。CLI は `mikandock-cli.exe --help` で使い方を確認できます。

設定は `%APPDATA%\mikandock` に保存します。動画モードには別途 PATH 上の FFmpeg が必要です。Discord の音声操作には Discord 側の認可とアプリの利用資格が必要です。インストールしたプラグインはユーザー権限で実行されます。

## ドキュメント

- [使い方・設定・ビルド](docs/guide.md)
- [Lua リファレンス](LUA.md)
- [検証記録](VERIFICATION.md)
- [同梱物とライセンス](THIRD_PARTY.md)
- [LampSmart プラグイン](plugin-src/mikandock.lampsmart.sdPlugin/README.md)

## 開発

Windows x64 MSVC、Rust 1.98.1、Node.js 24.22.3、pnpm 11.24.0 を使用します。ローカルの Node.js は fnm で管理します。

```powershell
fnm use 24.22.3
pnpm install --frozen-lockfile
cargo test --workspace --locked
cargo build --workspace --release --locked
cargo build --manifest-path plugin-src/discord/Cargo.toml --release --locked
./packaging/windows.ps1
```

GitHub Actions は手動実行で Windows 向け ZIP を作成し、`v` と Cargo バージョンが一致するタグの push で GitHub Releases に公開します。main への push でもテストとビルドを実行し、次のビルド用にキャッシュを更新します（アーティファクトとリリースは作成しません）。配布物は未署名です。

## ライセンス

mikandock 本体は [MIT License](LICENSE) です。同梱する Discord プラグインなどには[別のライセンス](THIRD_PARTY.md)が適用されます。
