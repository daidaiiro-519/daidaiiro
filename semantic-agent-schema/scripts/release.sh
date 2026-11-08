#!/bin/sh
# 公開の手順。タグ semantic-agent-schema-v<版> の CI が成功したあとに、手元で実行する。
# 使い方: semantic-agent-schema/scripts/release.sh <版>      例: release.sh 1.0.0
# 必要なもの: gh（このリポジトリを読めて、配布リポジトリに書き込めるログイン）
set -eu

DISTRIBUTION_REPO="${DISTRIBUTION_REPO:-daidaiiro-519/agents-skills}"
version="${1:-}"
[ -n "$version" ] || { echo "使い方: $0 <版>（例: 1.0.0）" >&2; exit 1; }
tag="semantic-agent-schema-v$version"

run="$(gh run list --workflow semantic-agent-schema.yml --branch "$tag" --status success --limit 1 --json databaseId --jq '.[0].databaseId')"
[ -n "$run" ] && [ "$run" != "null" ] || { echo "$tag の CI が成功した実行が無い。タグを push して、CI の成功を待つ" >&2; exit 1; }

dir="$(mktemp -d)"
trap 'rm -rf "$dir"' EXIT
gh run download "$run" --name release-files --dir "$dir"

echo "== 取得したファイル"
ls -1 "$dir"
(cd "$dir" && if command -v sha256sum >/dev/null 2>&1; then sha256sum -c SHA256SUMS; else shasum -a 256 -c SHA256SUMS; fi)
for t in x86_64-unknown-linux-musl universal2-apple-darwin; do
  [ -f "$dir/semantic-agent-schema-$version-$t.tar.gz" ] || { echo "$t のアーカイブが無い" >&2; exit 1; }
done
[ -f "$dir/semantic-agent-schema-$version-x86_64-pc-windows-msvc.zip" ] || { echo "Windows のアーカイブが無い" >&2; exit 1; }

if gh release view "$tag" -R "$DISTRIBUTION_REPO" >/dev/null 2>&1; then
  echo "$DISTRIBUTION_REPO に $tag が、すでにある。載せ直さない" >&2; exit 1
fi
gh release create "$tag" "$dir"/* -R "$DISTRIBUTION_REPO" \
  --title "semantic-agent-schema $version" \
  --notes "semantic-agent-schema $version。導入は README の 1 行。"
echo "公開した: https://github.com/$DISTRIBUTION_REPO/releases/tag/$tag"
