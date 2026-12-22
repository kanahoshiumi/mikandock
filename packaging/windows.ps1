$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$stage = Join-Path $root 'target/package-windows'
if (Test-Path $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item target/release/mikandock.exe,target/release/mikandock-cli.exe,README.md,LICENSE,THIRD_PARTY.md,LUA.md,LUA-LICENSES.txt,VERIFICATION.md,example.lua $stage
Copy-Item docs (Join-Path $stage 'docs') -Recurse
Copy-Item runtime (Join-Path $stage 'runtime') -Recurse
$plugin = Join-Path $stage 'runtime/plugins/me.amankhanna.oadiscord.sdPlugin'
Get-ChildItem -LiteralPath $plugin -File | Where-Object { $_.Name -like 'oadiscord-*' -or $_.Name -eq 'source-v0.5.2.zip' } | Remove-Item -Force
Copy-Item plugin-src/discord/target/release/oadiscord.exe (Join-Path $plugin 'oadiscord-x86_64-pc-windows-msvc.exe')
Copy-Item (Get-Command node -CommandType Application | Select-Object -First 1 -ExpandProperty Source) (Join-Path $stage 'runtime/node.exe')
Copy-Item node_modules (Join-Path $stage 'runtime/node_modules') -Recurse
$source = Join-Path $stage 'plugin-src/discord'
New-Item -ItemType Directory -Force $source | Out-Null
Copy-Item plugin-src/discord/Cargo.toml,plugin-src/discord/Cargo.lock,plugin-src/discord/LICENSE.md,plugin-src/discord/UPSTREAM.md $source
Copy-Item plugin-src/discord/src (Join-Path $source 'src') -Recurse
Copy-Item plugin-src/discord/pi (Join-Path $source 'pi') -Recurse
Copy-Item plugin-src/discord-ipc-rust (Join-Path $stage 'plugin-src/discord-ipc-rust') -Recurse
Copy-Item plugin-src/mikandock.lampsmart.sdPlugin (Join-Path $stage 'plugin-src/mikandock.lampsmart.sdPlugin') -Recurse
# A hoisted pnpm installation is required; a ZIP cannot preserve pnpm junctions.
if (Get-ChildItem (Join-Path $stage 'runtime/node_modules') -Recurse -Force | Where-Object { $_.LinkType }) { throw 'node_modules contains links. Reinstall with pnpm install --frozen-lockfile.' }
$zip = Join-Path $root 'target/mikandock-windows-x64.zip'
if (Test-Path $zip) { Remove-Item -LiteralPath $zip -Force }
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -CompressionLevel Optimal
Write-Output "Package: $zip"
