import type { InboxStore } from './webhooks.ts'

export type InboxItem = Readonly<{ delivery: string; event: import('./webhooks.ts').CiRunEvent; attempts: number }>
export type CompletionHandler = (item: InboxItem) => Promise<void>

// Durable queue rows remain claimable after process restart or lease expiration.
// A terminal provider publication happens inside handle before the completed marker is committed.
export async function pollInboxOnce(inbox: InboxStore, handle: CompletionHandler): Promise<boolean> {
  const item = await inbox.claim()
  if (!item) return false
  try {
    await handle(item)
    await inbox.acknowledge(item.delivery)
    return true
  } catch {
    await inbox.retry(item.delivery)
    return false
  }
}
