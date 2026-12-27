#!/bin/sh
# Print a Docker Buildx Bake definition for exactly this checkout.
set -eu
rev=$(git rev-parse --verify HEAD)
case "$rev" in ''|*[!0-9a-f]*) exit 1 ;; esac
test "${#rev}" = 40
test "$#" -eq 0
test -z "$(git status --porcelain --untracked-files=no)"
cat <<RECIPE
{
  "group": {
    "default": {
      "targets": [
        "cli"
      ]
    }
  },
  "target": {
    "cli": {
      "context": ".docker-hub-cli",
      "dockerfile": "Dockerfile",
      "platforms": [
        "linux/amd64"
      ],
      "tags": [
        "docker.io/lhajoosten/lint-gate:sha-$rev"
      ],
      "labels": {
        "org.opencontainers.image.title": "Lint Gate",
        "org.opencontainers.image.description": "Check code complexity, duplication and dependency boundaries in pull requests.",
        "org.opencontainers.image.source": "https://source.tanstack.com/@lhajoosten/lint-gate",
        "org.opencontainers.image.revision": "$rev",
        "org.opencontainers.image.version": "sha-$rev"
      }
    }
  }
}
RECIPE
