import { createRoot } from 'react-dom/client'
import './api'
import App from './App'
import './style.css'
import '@cloudiful/ui/styles.css'
import '@cloudiful/ui/table.css'
import '@cloudiful/ui/filter.css'
import '@cloudiful/ui/controls.css'
import '@cloudiful/ui/menu.css'
import '@cloudiful/ui/overlay.css'
import '@cloudiful/ui/feedback.css'
import '@cloudiful/ui/form.css'
import '@cloudiful/ui/auth.css'
import '@cloudiful/ui/tabs.css'

const container = document.getElementById('app')
if (!container) throw new Error('Application mount element is missing')

createRoot(container).render(<App />)
