# Both the Source archive and the local executable context include src/distribution.
FROM ubuntu:24.04@sha256:b70dd3c4c01054b2d52f59986b17a9b070612a0a8eee1bc8a8dde885bd120e18
RUN apt-get update && apt-get install -y --no-install-recommends git ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --chmod=755 lint-gate /usr/local/bin/lint-gate
COPY --chmod=644 src/distribution/LICENSE src/distribution/LICENSING.md src/distribution/NOTICE src/distribution/THIRD_PARTY_NOTICES.txt /usr/share/doc/lint-gate/
# Multi-source COPY can apply the file mode to a newly created directory.
RUN chmod 0755 /usr/share/doc/lint-gate
USER 65534:65534
WORKDIR /workspace
ENV GITHUB_WORKSPACE=/workspace RUNNER_TEMP=/tmp
ENTRYPOINT ["/usr/local/bin/lint-gate"]
CMD ["--help"]
