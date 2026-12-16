export function formatRequestSpend(value: string | null | undefined): string {
  if (!value) return '-'
  const [whole, fraction = ''] = value.split('.')
  const nanos = BigInt(whole + fraction.padEnd(9, '0'))
  const tiny = nanos > 0n && nanos < 1000n
  const precision = tiny ? 9 : 6
  const rounded = tiny ? nanos : (nanos + 500n) / 1000n
  const digits = rounded.toString().padStart(precision + 1, '0')
  const decimals = digits.slice(-precision).replace(/0+$/, '').padEnd(2, '0')
  return `¥${digits.slice(0, -precision)}.${decimals}`
}
