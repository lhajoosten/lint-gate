# Docker Hub build metadata

Run `src ci start docker-hub-metadata --ref main` to prepare a three-day Bake artifact from protected main. The job has no registry login, network access or write permissions. Verify the artifact against the same revision before use. From a clean checkout, reproduce the definition and inspect the resolved tags with Docker Buildx.

```sh
sh .source/docker-hub.sh > docker-hub.json
docker buildx bake -f docker-hub.json --print
```

The CLI Dockerfile expects a prebuilt executable. Use a fresh directory for this exact revision, then build the CLI image. The separate offline CI scanner uses its own `source-ci-<revision>` tag and a digest pin.

```sh
cargo build --release --locked --bin lint-gate
mkdir .docker-hub-cli
cp Dockerfile target/release/lint-gate .docker-hub-cli/
```

`docker buildx bake -f docker-hub.json --load` builds locally for Linux amd64. Inspect the revision and description labels and test the resulting images before distributing them. Only publish a version tag for a verified release of the same commit. This job never moves `latest` or creates release tags.
