export function walletMoney(
  value: string,
  mode: 'list' | 'balance' | 'delta' = 'balance',
) {
  const [whole, fraction = ''] = value.replace(/^-/, '').split('.')
  const cents =
    BigInt(whole + fraction.padEnd(2, '0').slice(0, 2)) +
    (fraction.charAt(2) >= '5' ? 1n : 0n)
  const negative = value.startsWith('-')
  if (mode !== 'list' && cents === 0n && /[1-9]/.test(fraction)) {
    return `${negative ? '-' : '+'}(<¥0.01)`
  }
  const digits = cents.toString().padStart(3, '0')
  const sign = cents === 0n ? '' : negative ? '-' : mode === 'delta' ? '+' : ''
  return `${mode === 'delta' ? '' : '¥'}${sign}${digits.slice(0, -2)}.${digits.slice(-2)}`
}
