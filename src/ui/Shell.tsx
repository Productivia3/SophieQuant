import { NavLink, Route, Routes, useLocation } from 'react-router-dom'
import {
  LayoutDashboard, Database, Wand2, LibraryBig, RefreshCw,
  ArrowUpNarrowWide as ImproveIcon, SlidersHorizontal, Columns3, Workflow,
  Boxes, BarChart3, Import, Settings, FlaskConical, Activity,
  Download, Repeat, FileDown, Lightbulb, Menu, X, BookOpen, ChevronDown,
} from 'lucide-react'
import { useEffect, useState } from 'react'
import { api } from '../lib/api'
import { ErrorBoundary } from '../components/ErrorBoundary'

// Menú en dos niveles (reorganización visual 2026-12-26): el camino normal
// visible y el resto tras «Avanzado». Ninguna pantalla desaparece.
// Renombres: «Proyecto» → «Inicio» (para no confundirlo con «Proyectos»,
// ahora «Proyectos guardados») y «Gestor de datos» → «Importar datos»
// (para no confundirlo con «Datos»).
const mainItems = [
  { to: '/', label: 'Inicio', icon: LayoutDashboard },
  { to: '/build/new', label: 'Constructor', icon: Wand2 },
  { to: '/bank', label: 'Banco de estrategias', icon: LibraryBig },
  { to: '/data', label: 'Datos', icon: Database },
  { to: '/export', label: 'Exportar a MT5', icon: FileDown },
  { to: '/demo', label: 'Seguimiento demo', icon: FlaskConical },
  { to: '/docs', label: 'Documentación', icon: BookOpen },
]

const advancedItems = [
  { to: '/retester', label: 'Retesteo', icon: RefreshCw },
  { to: '/improver', label: 'Refinador', icon: ImproveIcon },
  { to: '/optimizer', label: 'Optimizador', icon: SlidersHorizontal },
  { to: '/wfmatrix', label: 'Matriz WF', icon: Columns3 },
  { to: '/montecarlo', label: 'Monte Carlo', icon: Repeat },
  { to: '/robustness', label: 'Robustez (SPP/Perf)', icon: Activity },
  { to: '/projects', label: 'Proyectos guardados', icon: Workflow },
  { to: '/portfolio', label: 'Cartera', icon: Boxes },
  { to: '/analyzer', label: 'Laboratorio', icon: BarChart3 },
  { to: '/data-manager', label: 'Importar datos', icon: Import },
  { to: '/ideas', label: 'Ideas futuras', icon: Lightbulb },
  { to: '/design', label: 'Sistema de diseño', icon: Download },
  { to: '/settings', label: 'Ajustes', icon: Settings },
]

export function Shell() {
  const location = useLocation()
  const inAdvanced = advancedItems.some(i => location.pathname.startsWith(i.to))
  const [advancedOpen, setAdvancedOpen] = useState(inAdvanced)
  useEffect(() => { if (inAdvanced) setAdvancedOpen(true) }, [inAdvanced])
  const [navOpen, setNavOpen] = useState(false)
  const [appError, setAppError] = useState<string | null>(null)
  const closeNav = () => setNavOpen(false)

  useEffect(() => {
    const handleRejection = (event: PromiseRejectionEvent) => {
      const reason = event.reason
      setAppError(reason instanceof Error ? reason.message : String(reason))
      event.preventDefault()
    }
    const handleError = (event: ErrorEvent) => {
      setAppError(event.message || 'Se produjo un error inesperado.')
    }
    window.addEventListener('unhandledrejection', handleRejection)
    window.addEventListener('error', handleError)
    return () => {
      window.removeEventListener('unhandledrejection', handleRejection)
      window.removeEventListener('error', handleError)
    }
  }, [])

  return (
    <div className="flex h-full">
      {appError && (
        <div role="alert" aria-live="assertive"
          className="fixed left-1/2 top-3 z-[100] flex w-[min(90vw,720px)] -translate-x-1/2 items-start gap-3 rounded-md border border-danger/50 bg-surface p-3 text-sm text-danger shadow-pop">
          <span className="flex-1">No se pudo completar la operación: {appError}</span>
          <button type="button" aria-label="Cerrar mensaje de error" onClick={() => setAppError(null)}>
            <X size={16} aria-hidden />
          </button>
        </div>
      )}
      {/* drawer móvil: overlay + nav deslizante <760px; fijo desde 760px (BUG-005) */}
      {navOpen && (
        <button type="button" aria-label="Cerrar menú" onClick={closeNav}
          className="fixed inset-0 z-30 bg-black/50 md:hidden" data-testid="nav-overlay" />
      )}
      <button type="button" onClick={() => setNavOpen(true)}
        aria-expanded={navOpen} aria-controls="side-nav" aria-label="Abrir menú de módulos"
        className="fixed left-2 top-1.5 z-50 rounded-md border border-border bg-surface p-1.5 md:hidden"
        data-testid="nav-burger">
        {navOpen ? <X size={16} aria-hidden /> : <Menu size={16} aria-hidden />}
      </button>

      <nav id="side-nav" aria-label="Módulos"
        className={`flex w-[224px] shrink-0 flex-col border-r border-border bg-surface qf-scroll
          max-md:fixed max-md:inset-y-0 max-md:left-0 max-md:z-40 max-md:transition-transform
          ${navOpen ? 'max-md:translate-x-0' : 'max-md:-translate-x-full'}`}
      >
        <div className="flex h-[44px] items-center gap-2 border-b border-border px-3">
          <FlaskConical aria-hidden className="text-accent" size={18} />
          <span className="text-base font-semibold tracking-tight">SophieQuant</span>
          <span className="ml-auto rounded-pill bg-surface-raised px-1.5 text-xs text-muted">v0.1</span>
        </div>
        <div className="flex-1 overflow-y-auto p-2 qf-scroll">
          <ul>
            {mainItems.map(({ to, label, icon: Icon }) => (
              <li key={to}>
                <NavLink
                  to={to}
                  end={to === '/'}
                  onClick={closeNav}
                  className={({ isActive }) =>
                    `flex items-center gap-2.5 rounded-md px-2 py-1.5 text-sm transition-fast ${
                      isActive
                        ? 'bg-surface-raised text-text shadow-[inset_2px_0_0_var(--color-accent)]'
                        : 'text-muted hover:bg-surface-raised hover:text-text'
                    }`
                  }
                >
                  <Icon aria-hidden size={16} />
                  {label}
                </NavLink>
              </li>
            ))}
          </ul>
          <button
            type="button"
            aria-expanded={advancedOpen}
            aria-controls="advanced-nav"
            onClick={() => setAdvancedOpen(o => !o)}
            className="mt-3 flex w-full items-center gap-2.5 rounded-md px-2 py-1.5 text-sm text-muted transition-fast hover:bg-surface-raised hover:text-text"
          >
            <SlidersHorizontal aria-hidden size={16} />
            Avanzado
            <ChevronDown aria-hidden size={14}
              className={`ml-auto transition-transform ${advancedOpen ? 'rotate-180' : ''}`} />
          </button>
          {advancedOpen && (
            <ul id="advanced-nav">
              {advancedItems.map(({ to, label, icon: Icon }) => (
                <li key={to}>
                  <NavLink
                    to={to}
                    onClick={closeNav}
                    className={({ isActive }) =>
                      `flex items-center gap-2.5 rounded-md py-1.5 pl-7 pr-2 text-sm transition-fast ${
                        isActive
                          ? 'bg-surface-raised text-text shadow-[inset_2px_0_0_var(--color-accent)]'
                          : 'text-muted hover:bg-surface-raised hover:text-text'
                      }`
                    }
                  >
                    <Icon aria-hidden size={15} />
                    {label}
                  </NavLink>
                </li>
              ))}
            </ul>
          )}
        </div>
      </nav>

      <div className="flex min-w-0 flex-1 flex-col">
        <main className="min-h-0 flex-1">
          <ErrorBoundary key={location.pathname}>
          <Routes>
            <Route path="/" element={<S01Dashboard />} />
            <Route path="/build/new" element={<S02BuildConfig />} />
            <Route path="/build/run" element={<S03BuildRun />} />
            <Route path="/build/run/:buildId" element={<S03BuildRun />} />
            <Route path="/bank" element={<S04Bank />} />
            <Route path="/strategy/:id" element={<S05Strategy />} />
            <Route path="/strategy/:id/chart" element={<S06Chart />} />
            <Route path="/strategy/:id/edit" element={<S07Editor />} />
            <Route path="/retester" element={<S08Retester />} />
            <Route path="/improver" element={<S09Improver />} />
            <Route path="/optimizer" element={<S10Optimizer />} />
            <Route path="/strategy/:id/opt3d" element={<S11Opt3D />} />
            <Route path="/wfmatrix" element={<S12WfMatrix />} />
            <Route path="/montecarlo" element={<S13MonteCarlo />} />
            <Route path="/robustness" element={<S14Robustness />} />
            <Route path="/profile" element={<S15OptProfile />} />
            <Route path="/projects" element={<S16Projects />} />
            <Route path="/portfolio" element={<S18Portfolio />} />
            <Route path="/portfolio/results" element={<S19PortfolioResults />} />
            <Route path="/data" element={<S20Data />} />
            <Route path="/data-manager" element={<S21DataManager />} />
            <Route path="/export" element={<S22Export />} />
            <Route path="/design" element={<DesignPage />} />
            <Route path="/ideas" element={<S25IdeasFuturas />} />
            <Route path="/settings" element={<S23Settings />} />
            <Route path="/analyzer" element={<S24Analyzer />} />
            <Route path="/docs" element={<S26Docs />} />
            <Route path="/demo" element={<S27Demo />} />
            <Route path="*" element={<NotFound />} />
          </Routes>
          </ErrorBoundary>
        </main>

        <footer role="contentinfo"
          className="flex h-6 shrink-0 items-center gap-4 border-t border-border bg-surface px-3 text-xs text-muted">
          <span>SophieQuant 0.1 · datos locales</span>
          <span className="ml-auto flex items-center gap-1">
            <span aria-hidden className={`h-1.5 w-1.5 rounded-full ${api.isDesktop() ? 'bg-success' : 'bg-warning'}`} />
            <span>{api.isDesktop() ? 'aplicación de escritorio' : 'núcleo simulado (navegador)'}</span>
          </span>
        </footer>
      </div>
    </div>
  )
}

/* ── páginas stub (se rellenan una a una en los siguientes pasos) ── */
import { S01Dashboard, S02BuildConfig, S03BuildRun, S04Bank, S05Strategy, S06Chart,
  S07Editor, S08Retester, S09Improver, S10Optimizer, S11Opt3D, S12WfMatrix,
  S13MonteCarlo, S14Robustness, S15OptProfile, S16Projects, S18Portfolio,
  S19PortfolioResults, S20Data,
  S21DataManager, S22Export, S23Settings, S24Analyzer, S25IdeasFuturas, DesignPage } from '../pages'
import { S26Docs } from '../pages/docs'
import { S27Demo } from '../pages/demo'
import { EmptyState } from '../components/EmptyState'
export function NotFound() {
  return (
    <EmptyState
      title="Página no encontrada"
      hint="La ruta que buscas no existe en esta versión."
    />
  )
}