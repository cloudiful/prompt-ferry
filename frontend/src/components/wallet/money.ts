import { formatTransactionMagnitude } from '../../lib/money'

export function walletMoney(
  value: string,
  mode: 'list' | 'balance' | 'delta' = 'balance',
) {
  const negative = value.startsWith('-')
  const magnitude = value.replace(/^-/, '')
  if (mode === 'delta') {
    const amount = formatTransactionMagnitude(magnitude)
    return amount === '0.00' ? amount : `${negative ? '-' : '+'}${amount}`
  }
  const [whole, fraction = ''] = magnitude.split('.')
  const cents =
    BigInt(whole + fraction.padEnd(2, '0').slice(0, 2)) +
    (fraction.charAt(2) >= '5' ? 1n : 0n)
  if (mode !== 'list' && cents === 0n && /[1-9]/.test(fraction)) {
    return `${negative ? '-' : '+'}(<¥0.01)`
  }
  const digits = cents.toString().padStart(3, '0')
  const sign = negative && cents !== 0n ? '-' : ''
  return `¥${sign}${digits.slice(0, -2)}.${digits.slice(-2)}`
}
