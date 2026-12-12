export type AppChartTheme = {
  text: string
  muted: string
  grid: string
  axis: string
  bg: string
  border: string
  accent: string
  info: string
  warn: string
  input: string
  output: string
  cached: string
  error: string
  categorical: string[]
}

export const DARK_CHART_THEME: AppChartTheme = {
  text: '#d8fce2',
  muted: '#8bcf9f',
  grid: 'rgba(88, 232, 121, 0.28)',
  axis: 'rgba(88, 232, 121, 0.5)',
  bg: 'rgba(3, 8, 5, 0.95)',
  border: '#1c5d35',
  accent: '#58e879',
  info: '#1fbf9c',
  warn: '#facc15',
  input: '#58e879',
  output: '#1fbf9c',
  cached: '#3fb35f',
  error: '#f87171',
  categorical: ['#60a5fa', '#c084fc', '#2dd4bf', '#fb923c', '#f472b6'],
}
