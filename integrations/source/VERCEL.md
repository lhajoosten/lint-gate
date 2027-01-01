# Source webhook ingress and local outbound poller

Vercel ingress environment variable names:
- SOURCE_APP_ID: the registered ID of the existing Source app with slug lint-gate. Do not use its installation ID.
- SOURCE_WEBHOOK_SECRET: the Source webhook signing secret.
- DATABASE_URL: the isolated Neon free Postgres connection string.

Local Node worker environment variable names:
- SOURCE_APP_SECRET: the existing Lint Gate Source App secret.
- DATABASE_URL: the same Neon free Postgres connection string.

Keep SOURCE_APP_SECRET only on the local worker host. The Vercel function needs the signing secret and database URL, not the Source App secret. This repository contains no environment values.

Configure one Source webhook on the existing lint-gate app: event ci_run, delivery URL https://<owner-selected-vercel-host>/v1/source/webhooks, and the same signing secret stored as SOURCE_WEBHOOK_SECRET in Vercel. Authenticated canary app metadata currently lists slug lint-gate, events [], and installation ID 2ae85415-007b-4e0b-9842-fa38c6055f4a; it does not expose the registered app ID. Obtain SOURCE_APP_ID from the existing app settings and subscribe that app to ci_run. Do not substitute the installation ID.

The Vercel route validates the raw HMAC, app/install headers, exact canary IDs and workflow, then durably inserts normalized terminal events into Neon. It returns 202 only after Postgres confirms the insert (including duplicate delivery/run cases); database errors return 503 so Source retries. Started events are acknowledged without queue writes.

The local Node process has no listener. It polls the same Neon inbox over outbound HTTPS, validates each terminal run and its current PR/base/head/job attempt with the existing Source App token, reruns the pinned scanner, publishes the idempotent per-run comment and head status, then atomically records a minimal terminal run key and removes the queue row. A stopped worker leaves events durable; after restart it claims queued work or leases expired after 180 seconds. A retry after publication but before acknowledgement safely repeats the keyed comment/status write, then records terminal completion.

Run the worker on the authorized local host with Node 24+, Git, Docker and the approved scanner image. Use the systemd example and a protected config file containing only canary configuration, never credentials. No public worker URL, inbound port, tunnel or separate scheduler is needed. This setup is for private canary qualification and depends on the local worker host being online; it is not independent production hosting.
