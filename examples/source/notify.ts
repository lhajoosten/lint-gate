// Advisory only. Configure the HTTPS host in the app and this template together.
import { defineWorkflow, pullRequest } from '@tanstack-source/ci'

export default defineWorkflow('lint-gate-feedback', {
  on: [pullRequest({ branches: ['main'] })],
}).job('notify', {
  apps: ['lint-gate'],
  egress: ['lint-gate.example.invalid'],
  timeoutMinutes: 5,
  steps: [{
    name: 'Request a separate protected scan',
    run: 'curl --fail --silent --show-error --max-time 180 --request POST --header "Authorization: Bearer ${SOURCE_APP_TOKEN_LINT_GATE:?Missing Source app identity}" https://lint-gate.example.invalid/v1/source/jobs',
  }],
})
