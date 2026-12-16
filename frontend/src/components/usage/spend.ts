import { formatTransactionMagnitude } from '../../lib/money'

export function formatRequestSpend(value: string | null | undefined): string {
  return value ? `¥${formatTransactionMagnitude(value)}` : '-'
}
