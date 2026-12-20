#!/usr/bin/env bash
# Run only from a trusted tool checkout. The candidate is untrusted data.
set -euo pipefail

candidate=$(realpath "${1:?expected candidate repository}")
manager=${2:?expected npm or pnpm}
case "$manager" in
    npm) lock=package-lock.json ;;
    pnpm) lock=pnpm-lock.yaml ;;
    *) echo '::error::architecture-dependencies must be npm or pnpm.'; exit 1 ;;
esac
for file in package.json "$lock"; do
    if [[ ! -f "$candidate/$file" || -L "$candidate/$file" ]]; then
        echo "::error::Candidate dependencies require a regular $file at the repository root."
        exit 1
    fi
done
if [[ -e "$candidate/node_modules" || -L "$candidate/node_modules" ]]; then
    echo '::error::Candidate dependency installation requires a fresh checkout without node_modules.'
    exit 1
fi

staging=$(mktemp -d "${RUNNER_TEMP:?}/lint-gate-dependencies.XXXXXXXX")
trap 'rm -rf -- "$staging"' EXIT
mkdir "$staging/source" "$staging/output"
# Export only committed files. A caller's checkout may contain Git credentials or
# untracked files that must not enter the installation environment.
git -C "$candidate" archive HEAD | tar -xf - -C "$staging/source"
for file in package.json "$lock"; do
    cmp "$candidate/$file" "$staging/source/$file"
done

# Candidate configuration and package data may affect the package manager. Only
# this disposable container may see them during installation, without host
# credentials, scanner files, writable source, or Actions command files.
# Package-manager output is untrusted and must not be interpreted as Actions commands.
command_token=$(cat /proc/sys/kernel/random/uuid)
printf '::stop-commands::%s\n' "$command_token"
status=0
docker run --rm --cap-drop ALL --security-opt no-new-privileges \
    --user "$(id -u):$(id -g)" --env HOME=/tmp --env CI=true \
    --mount "type=bind,source=$staging/source,target=/candidate,readonly" \
    --mount "type=bind,source=$staging/output,target=/output" \
    node:26.15.1-bookworm-slim@sha256:91800df00693b328158b9ed5ed77eb28d63afdba500fed37789eed57dc17e214 bash -euc '
        manager=$1
        if [[ "$manager" == pnpm ]]; then
            npm install --prefix /tmp/tool --ignore-scripts --no-audit --no-fund pnpm@12.30.1
        fi
        mkdir /tmp/project
        cp -a /candidate/. /tmp/project/
        cd /tmp/project
        if [[ "$manager" == npm ]]; then
            npm ci --ignore-scripts --no-audit --no-fund
        else
            /tmp/tool/node_modules/.bin/pnpm install --frozen-lockfile --ignore-scripts --ignore-pnpmfile --config.manage-package-manager-versions=false
        fi
        [[ ! -L node_modules ]]
        mkdir -p node_modules
        cp -a node_modules /output/
    ' install "$manager" || status=$?
printf '::%s::\n' "$command_token"
if ((status != 0)); then
    echo '::error::Candidate dependency installation failed.'
    exit "$status"
fi

# Transfer only the root dependency tree; never promote modified candidate
# sources or links that would resolve against the host filesystem.
modules="$staging/output/node_modules"
[[ -d "$modules" && ! -L "$modules" ]]
special=$(find "$modules" ! -type d ! -type f ! -type l -print -quit)
if [[ -n "$special" ]]; then
    echo '::error::Candidate dependency tree contains an unsupported file type.'
    exit 1
fi
find "$modules" -type l -print0 > "$staging/links"
while IFS= read -r -d '' link; do
    target=$(readlink "$link")
    resolved=$(realpath -m "$link")
    if [[ "$target" == /* || "$resolved" != "$modules/"* ]]; then
        echo '::error::Candidate dependency tree contains a link outside node_modules.'
        exit 1
    fi
done < "$staging/links"
mv -T -- "$modules" "$candidate/node_modules"
