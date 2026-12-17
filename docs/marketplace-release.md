# GitHub Marketplace releases

Rolling Release creates the version tag and GitHub release. **Verify Marketplace release** runs when a stable release is published and can also be dispatched with an existing tag. It checks that the repository is public and the tagged version matches Cargo, then builds the tagged code and runs the CLI and Action fixtures. The job summary links to the release editor.

After verification, open that link, select **Publish this Action to the GitHub Marketplace**, and save the release. For the first listing, the repository owner must accept the Marketplace Developer Agreement. GitHub requires two-factor authentication to publish. The Marketplace listing is for the root composite Action, which consumers can use as `lhajoosten/lint-gate@vX.Y.Z` with the selected version. [GitHub Marketplace publishing](https://docs.github.com/en/actions/how-tos/create-and-publish-actions/publish-in-github-marketplace)

To verify an older release or rerun verification after correcting its configuration, open **Actions → Verify Marketplace release → Run workflow** and enter the existing stable tag. Manual verification uses read-only access. The release editor is where you publish the listing.

## Container publication

On a stable release event in the provider repository, a separate job runs after verification. It builds the locked executable on Ubuntu 24.04, tests the Linux amd64 image against a passing checkout and a blocking PR, and pushes the version tag to `ghcr.io/lhajoosten/lint-gate`. It signs the pushed manifest digest with GitHub build provenance, verifies it, and publishes the same manifest as `sha-<full-release-commit>`. Only this job needs package, OIDC and attestation write permissions. A manual Marketplace dispatch never publishes an image.

For first publication, the package owner must check GHCR visibility and authorize public access before anonymous pulls can work. Check the release job summary for the digest. Verify it against the reviewed release commit using an authenticated GitHub CLI before pinning it in CI. For a private package, authenticate Docker to GHCR first.

```sh
image=ghcr.io/lhajoosten/lint-gate@sha256:REPLACE_WITH_VERIFIED_DIGEST
revision=REPLACE_WITH_RELEASE_COMMIT
gh attestation verify "oci://$image" --repo lhajoosten/lint-gate --bundle-from-oci \
  --signer-workflow lhajoosten/lint-gate/.github/workflows/marketplace-release.yml \
  --signer-digest "$revision" --source-digest "$revision" --deny-self-hosted-runners
```

The [container caller](../examples/container.yml) runs that digest directly. Roll back by restoring a previously verified digest. To rehearse locally, install Rust 1.88.0 and Docker, then run `bash scripts/build-image.sh` and `bash scripts/test-image.sh` from the checkout. Neither command pushes an image.

The composite Action and reusable workflows retain their native paths, outputs and App isolation. On Linux x86-64 with glibc 2.39 or newer they pull by exact provider commit, verify the manifest digest and extract only the executable from a stopped container. The publisher and independent scanner each use their own verified revision. Missing images, unavailable pulls, unsupported hosts, local or non-SHA composite references and source timing rehearsals use Cargo. A pulled image with missing or invalid provenance fails installation. Compare the install and scan step durations on a fresh runner after pinning both callers to a published commit. The installer logs the digest when it uses the image.

## Manage the consumer runtime

The [consumer template](../examples/consumer/.github/workflows/lint-gate.yml) delegates Docker execution to the [provider workflow](../.github/workflows/lint-gate.yml) on protected `main`. Publishing a release makes it available for review. Consumers move to it when a provider PR changes the approved pair.

1. Take the manifest digest from the successful container job and the full commit from its release tag. Verify the pair using the command above.
2. In one PR, change `IMAGE` and `RELEASE_SHA` together in the provider workflow. Check that the **Consumer workflow test** verifies the proposed image and scans with the trusted base policy. Keep existing policies, gate behavior and comment permissions compatible.
3. After merge, check the digest and source revision in the next consumer summary. To roll back, restore the previous pair in a provider PR. Consumers keep the same caller and policy.

If provenance verification or the pull fails, the job fails without running an alternate image or compiling from source. The separate [compatibility channel](compatibility-channel.md) covers the scanner and App publisher pair. The container template does not depend on its promotion infrastructure.
