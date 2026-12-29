#!/bin/sh
# arm64 stable build 5333c1dd. SHA-256 from Microsoft's 1.151.1 update manifest.
set -eu
test "$(uname -sm)" = 'Darwin arm64'
folder=$(mktemp -d "$RUNNER_TEMP/rscode-reference.XXXXXX")
archive="$folder/reference.zip"
curl --proto '=https' --proto-redir '=https' -fsSL --retry 3 \
  https://update.code.visualstudio.com/1.151.1/darwin-arm64/stable -o "$archive"
echo "c802ae7f615d363eb5c1b7e69618b8abf5d7423be6cf513966054431a018e643  $archive" | shasum -a 256 -c -
ditto -x -k "$archive" "$folder"
app="$folder/Visual Studio Code.app"
codesign --verify --deep --strict "$app"
npm install --prefix "$folder" --ignore-scripts --no-audit --no-fund playwright@1.66.1
{
  echo "PLAYWRIGHT_PATH=$folder/node_modules/playwright"
  echo "VSCODE_ELECTRON_BIN=$app/Contents/MacOS/Code"
  echo "VSCODE_APP_RESOURCES=$app/Contents/Resources/app"
} >> "$GITHUB_ENV"
