import { Buffer } from 'node:buffer'
import type { IncomingMessage, ServerResponse } from 'node:http'
import { createNeonInbox } from '../postgres-inbox.ts'
import { ciRunWebhookHandler, type WebhookBinding } from '../webhooks.ts'

export const config = { api: { bodyParser: false } }

const binding: WebhookBinding = {
  installation: '2ae85415-007b-4e0b-9842-fa38c6055f4a',
  repository: '45a6afda-de1b-4377-8f25-fc660d5663d3',
  fullName: 'lhajoosten/lint-gate-canary-1942a5b',
  baseBranch: 'main',
  workflow: 'lint-gate-feedback',
  job: 'notify',
  appId: process.env.SOURCE_APP_ID ?? '',
}
const deliveryHeaders = [
  'x-source-event', 'x-source-delivery', 'x-source-hook-id',
  'x-source-installation-id', 'x-source-app-id', 'x-source-signature-256',
] as const

let handler: ReturnType<typeof ciRunWebhookHandler> | undefined
let initializing: Promise<ReturnType<typeof ciRunWebhookHandler>> | undefined

async function getHandler() {
  if (handler) return handler
  initializing ??= (async () => {
    const secret = process.env.SOURCE_WEBHOOK_SECRET
    const databaseUrl = process.env.DATABASE_URL
    if (!secret || secret.length < 32 || !databaseUrl || !binding.appId) {
      throw new Error('Source webhook environment is incomplete')
    }
    const inbox = await createNeonInbox(databaseUrl, binding.installation, binding.repository)
    return ciRunWebhookHandler(binding, secret, inbox)
  })()
  handler = await initializing
  return handler
}

export default async function sourceWebhook(request: IncomingMessage, response: ServerResponse) {
  if (request.method !== 'POST') { response.writeHead(405).end(); return }
  const url = new URL(request.url ?? '/', 'https://receiver.invalid')
  if (url.pathname !== '/api/v1/source/webhooks') { response.writeHead(404).end(); return }
  try {
    const chunks: Buffer[] = []
    let length = 0
    for await (const chunk of request) {
      const bytes = Buffer.from(chunk)
      length += bytes.length
      if (length > 65536) { response.writeHead(413).end(); return }
      chunks.push(bytes)
    }
    const headers = new Headers({ 'content-length': String(length) })
    for (const name of deliveryHeaders) {
      const value = request.headers[name]
      if (typeof value === 'string') headers.set(name, value)
    }
    const body = Buffer.concat(chunks)
    const result = await (await getHandler())(new Request('https://receiver.invalid/v1/source/webhooks', {
      method: 'POST', headers, body,
    }))
    response.writeHead(result.status).end()
  } catch {
    response.writeHead(503).end()
  }
}
