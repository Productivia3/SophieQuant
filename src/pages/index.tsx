import { memo, useCallback, useEffect, useMemo, useState, type ReactNode } from 'react'
import { useLocation, useNavigate, useParams, Link } from 'react-router-dom'
import {
  Play, Pause, Square, Database, Download, Wand2, ChevronRight, FileCode2,
  AlertTriangle, Info, LibraryBig, Lightbulb, Trash2,
  ArrowDown, ArrowUp, ArrowUpDown,
} from 'lucide-react'
import { api, onBuildEvent } from '../lib/api'
import { nombreFicheroMq5 } from '../lib/exportFile'
import type {
  BuildRec, BuildStatus, DataFileRec, Platform, StrategyRec, TickBacktestResult, Timeframe,
} from '../lib/types'
import { Page } from '../components/Page'
import { Button } from '../components/Button'
import { Badge } from '../components/Badge'
import { StatCard, StatRow } from '../components/StatCard'
import { EmptyState } from '../components/EmptyState'
import { EquityChart } from '../components/EquityChart'
import { StrategyTradesChart } from '../components/StrategyTradesChart'
import { VerdictCard } from '../components/VerdictCard'
import { HistoryPanel } from '../components/HistoryPanel'
import { estadoTone, estadoTexto } from '../lib/verdicts'
import type { ChartSeries, StrategyVerdicts, MetricFilter, BuildMetric, RobustnessWeight, ExportVerificacion } from '../lib/api'
import { BuildLog } from '../components/BuildLog'
import { HelpTip } from '../components/HelpTip'
import { fmtBytes, fmtDate, fmtMoney, fmtNum } from '../lib/utils'

const selectCls = 'h-8 rounded-md border border-border-input bg-surface px-2 text-sm text-text'
const inputCls = selectCls

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <fieldset className="rounded-md border border-border bg-surface p-3">
      <legend className="px-1 text-sm font-semibold text-muted">{title}</legend>
      <div className="space-y-2">{children}</div>
    </fieldset>
  )
}
function Row({ label, children }: { label: ReactNode; children: ReactNode }) {
  return (
    <div className="flex items-center gap-3">
      <span className="w-48 shrink-0 text-sm text-muted">{label}</span>
      {children}
    </div>
  )
}
function symName(id: number) {
  const map: Record<number, string> = { 1: 'EURUSD', 2: 'GBPUSD', 3: 'USDJPY', 4: 'AAPL', 5: 'ES' }
  return map[id] ?? `#${id}`
}
function kindLabel(k: BuildRec['kind']) {
  return ({
    builder: 'Constructor', retester: 'Retesteo', improver: 'Refinador',
    optimizer: 'Optimizador', monte_carlo: 'Monte Carlo', custom_project: 'Proyecto',
  })[k]
}
function StatusBadge({ status }: { status: BuildStatus }) {
  const tone = status === 'running' ? 'running' : status === 'done' ? 'pass' : 'pending'
  const label = ({ running: 'Corriendo', done: 'Completado', paused: 'Pausado', queued: 'En cola', error: 'Error', cancelled: 'Cancelado' })[status]
  return <Badge tone={tone} label={label} />
}
type BankSortKey = 'name' | 'symbol' | 'tf' | 'created' | 'net' | 'pf' | 'wr' | 'dd' | 'trades' | 'sharpe' | 'rob' | 'score'
type BankSort = { key: BankSortKey; direction: 'asc' | 'desc' }

function TableSkeleton({ rows = 8, height = 34 }: { rows?: number; height?: number }) {
  return (
    <div className="space-y-2 p-4" aria-hidden="true">
      {Array.from({ length: rows }).map((_, i) => (
        <div key={i} className="animate-pulse rounded-md bg-surface" style={{ height, opacity: 1 - i * 0.1 }} />
      ))}
    </div>
  )
}
// nota: la versión compartida vive en components/TableSkeleton (usada también por phase2)
function Progressbar({ value }: { value: number }) {
  return (
    <div role="progressbar" aria-label="Progreso de la generación" aria-valuenow={Math.round(value * 100)} aria-valuemin={0} aria-valuemax={100}
      className="h-1 flex-1 overflow-hidden rounded-pill bg-border">
      <div className="h-full bg-accent transition-base" style={{ width: `${value * 100}%` }} />
    </div>
  )
}

function Placeholder({ title, icon, hint }: { title: string; icon?: ReactNode; hint: string }) {
  return (
    <Page title={title} icon={icon}>
      <EmptyState title="Pendiente en esta fase" hint={hint} />
    </Page>
  )
}

/* ───────────────────────── S01 · Dashboard ─────────────────────── */

export function S01Dashboard() {
  const [builds, setBuilds] = useState<BuildRec[] | null>(null)
  const [bankSize, setBankSize] = useState<number | null>(null)
  const navigate = useNavigate()

  useEffect(() => {
    let alive = true
    const refresh = async () => {
      const [b, s] = await Promise.all([api.listBuilds(), api.listBank({})])
      if (alive) { setBuilds(b); setBankSize(s.length) }
    }
    refresh()
    const iv = setInterval(refresh, 1000)
    return () => { alive = false; clearInterval(iv) }
  }, [])

  return (
    <Page
      title="Inicio"
      icon={<Database size={16} />}
      actions={
        <Button variant="primary" onClick={() => navigate('/build/new')}>
          <Wand2 aria-hidden size={14} /> Nueva generación
        </Button>
      }
    >
      <div className="grid gap-4 p-4 xl:grid-cols-3">
        <div className="rounded-md border border-border bg-surface p-4 xl:col-span-2 min-h-[280px]">
          <h2 className="mb-3 text-base font-semibold">Generaciones</h2>
          {!builds ? <TableSkeleton /> : builds.length === 0 ? (
            <EmptyState
              title="Aún no hay generaciones"
              hint="Configura tu primera generación: símbolo, datos, método de búsqueda y filtros. El motor genera y filtra automáticamente."
              action={<Button variant="primary" onClick={() => navigate('/build/new')}>Empezar una generación</Button>}
            />
          ) : (
            <ul className="divide-y divide-border">
              {builds.map(b => (
                <li key={b.id} className="flex items-center gap-3 py-2">
                  <span className="font-mono text-sm text-muted">#{b.id}</span>
                  <span className="flex-1 truncate text-sm">{kindLabel(b.kind)}</span>
                  <span className="font-mono text-xs text-muted">{b.nPassed}/{b.nTotal}</span>
                  <StatusBadge status={b.status} />
                  <Button size="sm" variant="ghost" onClick={() => navigate(`/build/run/${b.id}`)}>
                    Abrir <ChevronRight size={12} aria-hidden />
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </div>

        <div className="rounded-md border border-border bg-surface p-4">
          <h2 className="mb-3 text-base font-semibold">Resumen</h2>
          <StatRow className="flex-col items-stretch">
            <StatCard label="Estrategias en el banco" value={String(bankSize ?? 0)} />
            <StatCard label="Generaciones totales" value={String(builds?.length ?? 0)} />
            <StatCard
              label="Núcleo"
              value={api.isDesktop() ? 'Rust (motor real)' : 'simulado (navegador)'}
              mono={false} />
          </StatRow>
          <Link to="/data" className="mt-4 inline-flex items-center gap-1 text-sm text-accent hover:underline">
            <Database size={13} aria-hidden /> Gestionar datos históricos
          </Link>
        </div>
      </div>
    </Page>
  )
}

/* ───────────────────────── S02 · Constructor config ────────────────── */

export function S02BuildConfig() {
  const navigate = useNavigate()
  const [symbols, setSymbols] = useState<Awaited<ReturnType<typeof api.listSymbols>>>([])
  const [dataFiles, setDataFiles] = useState<Awaited<ReturnType<typeof api.listDataFiles>>>([])
  const [templates, setTemplates] = useState<Awaited<ReturnType<typeof api.listTemplates>>>([])
  const [busy, setBusy] = useState(false)
  const [startError, setStartError] = useState<string | null>(null)
  const [form, setForm] = useState({
    symbolId: 1,
    timeframe: 'm1' as Timeframe,
    templateId: 1,
    nTarget: 100,
    minTrades: 20,
    porRobustez: true,
    monteCarlo: true,
    seed: 1000,
    coberturaMatriz: true,
  })
  const [filters, setFilters] = useState<MetricFilter[]>([
    { metric: 'profitFactor', op: '>=', value: 1.15 },
    { metric: 'maxDD', op: '<=', value: 35 },
  ])
  const [metricas, setMetricas] = useState<BuildMetric[]>([])
  const [pesos, setPesos] = useState<RobustnessWeight[]>([])

  useEffect(() => {
    api.listSymbols().then(setSymbols)
    api.listDataFiles().then(setDataFiles)
    api.listTemplates().then(setTemplates)
    api.listBuildMetrics().then(r => { setMetricas(r.metrics); setPesos(r.pesos) })
  }, [])

  const tfList: Timeframe[] = ['m1', 'm5', 'm15', 'm30', 'h1', 'h4', 'd1']
  const dataForTimeframe = dataFiles.find(d =>
    d.symbolId === form.symbolId && d.timeframe === form.timeframe && d.status === 'ready')
  const hasData = dataForTimeframe != null

  async function start() {
    if (!hasData || busy) return
    setBusy(true)
    setStartError(null)
    try {
      const buildId = await api.startBuild({
        kind: 'builder', symbolId: form.symbolId, timeframe: form.timeframe,
        nTarget: form.nTarget, templateId: form.templateId,
        filters, minTrades: form.minTrades, porRobustez: form.porRobustez,
        monteCarlo: form.porRobustez || form.monteCarlo,
        seed: form.seed, coberturaMatriz: form.coberturaMatriz,
      })
      navigate(`/build/run/${buildId}`)
    } catch (e) {
      setStartError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Page title="Constructor — nueva generación" icon={<Wand2 size={16} />}
      actions={
        <Button variant="primary" loading={busy} disabled={!hasData} onClick={start}>
          <Play size={14} aria-hidden /> Generar estrategias
        </Button>
      }>
      <form className="mx-auto max-w-3xl space-y-4 p-4" onSubmit={e => e.preventDefault()}>
        {startError && (
          <div className="rounded-md border border-danger/40 bg-danger/10 p-3 text-sm text-danger" role="alert">
            No se pudo iniciar la generación: {startError}
          </div>
        )}
        <Section title="Datos">
          <Row label="Símbolo">
            <select className={selectCls} value={form.symbolId}
              onChange={e => setForm({ ...form, symbolId: +e.target.value })} aria-label="Símbolo">
              {symbols.map(s => <option key={s.id} value={s.id}>{s.name}</option>)}
            </select>
          </Row>
          <Row label={<>Timeframe<HelpTip termId="timeframe" /></>}>
            <div className="flex gap-1">
              {tfList.map(tf => (
                <button key={tf} type="button" onClick={() => setForm({ ...form, timeframe: tf })}
                  className={`rounded-md border px-2 py-1 font-mono text-sm ${
                    form.timeframe === tf ? 'border-accent text-accent' : 'border-border text-muted hover:border-border-input'}`}>
                  {tf}
                </button>
              ))}
            </div>
          </Row>
          {hasData ? (
            <p className="flex items-center gap-1 text-xs text-success">
              <Info size={12} aria-hidden /> Datos listos: {fmtBytes(dataForTimeframe.compressedBytes)} · {fmtDate(dataForTimeframe.dateFrom)} → {fmtDate(dataForTimeframe.dateTo)} (hora del servidor de MT5)
            </p>
          ) : (
            <p className="flex items-center gap-1 text-xs text-warning">
              <AlertTriangle size={12} aria-hidden /> No hay datos históricos para este símbolo/TF. Descárgalos en <Link to="/data" className="underline">Datos</Link>.
            </p>
          )}
        </Section>

        {hasData && (
          <details className="rounded-md border border-border bg-surface">
            <summary className="cursor-pointer px-3 py-2.5 text-sm text-muted hover:text-text">
              Opciones avanzadas
              <span className="ml-2 text-xs">método, semilla, filtros y robustez — los valores de serie ya son seguros</span>
            </summary>
            <div className="space-y-4 p-3 pt-1">
            <Section title="Búsqueda y volumen">
              <Row label={<>Método de búsqueda<HelpTip termId="metodo-busqueda" /></>}>
                <select className={selectCls} value={form.templateId}
                  onChange={e => setForm({ ...form, templateId: +e.target.value })} aria-label="Método de búsqueda">
                  {templates.map(t => <option key={t.id} value={t.id}>{t.name}</option>)}
                </select>
              </Row>
              <p className="text-xs text-muted">
                La búsqueda explora todo el catálogo (8 indicadores y 11 patrones de velas,
                en compra y en venta) combinando como máximo 3 condiciones de entrada por
                estrategia. El método de búsqueda solo orienta parte de las candidatas; no
                encierra la búsqueda en una plantilla.
              </p>
              <Row label="Estrategias objetivo">
                <input type="number" min={10} max={2000} className={inputCls} aria-label="Estrategias objetivo"
                  value={form.nTarget} onChange={e => setForm({ ...form, nTarget: Math.max(10, +e.target.value) })} />
              </Row>
              <Row label={<>Semilla de búsqueda<HelpTip termId="semilla-busqueda" /></>}>
                <input type="number" min={0} max={999999999} className={`${inputCls} w-36`} aria-label="Semilla de búsqueda"
                  value={form.seed}
                  onChange={e => setForm({ ...form, seed: Math.min(999999999, Math.max(0, Math.trunc(+e.target.value) || 0)) })} />
                <span className="text-xs text-muted">misma semilla y mismos datos = mismas candidatas</span>
              </Row>
              <Row label={<>Cobertura equilibrada<HelpTip termId="cobertura-equilibrada" /></>}>
                <label className="flex items-center gap-2 text-sm">
                  <input type="checkbox" checked={form.coberturaMatriz} aria-label="Cobertura equilibrada"
                    onChange={e => setForm({ ...form, coberturaMatriz: e.target.checked })} />
                  <span>método de búsqueda elegido y exploración libre, en compra y en venta, por igual</span>
                </label>
              </Row>
            </Section>

            <Section title="Filtros por cualquier métrica">
              <div className="space-y-2">
                {filters.map((f, i) => (
                  <div key={i} className="flex flex-wrap items-center gap-2">
                    <select className={selectCls} aria-label={`Métrica del filtro ${i + 1}`}
                      value={f.metric}
                      onChange={e => setFilters(filters.map((x, j) => j === i ? { ...x, metric: e.target.value } : x))}>
                      {metricas.map(m => <option key={m.key} value={m.key}>{m.label}</option>)}
                    </select>
                    <select className={selectCls} aria-label={`Operador del filtro ${i + 1}`}
                      value={f.op}
                      onChange={e => setFilters(filters.map((x, j) => j === i ? { ...x, op: e.target.value as MetricFilter['op'] } : x))}>
                      <option value=">=">&ge;</option>
                      <option value="<=">&le;</option>
                      <option value=">">&gt;</option>
                      <option value="<">&lt;</option>
                    </select>
                    <input type="number" step={0.05} className={`${inputCls} w-28`}
                      aria-label={`Valor del filtro ${i + 1}`} value={f.value}
                      onChange={e => setFilters(filters.map((x, j) => j === i ? { ...x, value: +e.target.value } : x))} />
                    {filters.length > 1 && (
                      <Button size="sm" variant="ghost" aria-label={`Quitar filtro ${i + 1}`}
                        onClick={() => setFilters(filters.filter((_, j) => j !== i))}>&times;</Button>
                    )}
                  </div>
                ))}
                <Button size="sm" variant="secondary"
                  onClick={() => setFilters([...filters, { metric: 'sharpe', op: '>=', value: 0.5 }])}>
                  + filtro
                </Button>
              </div>
              <p className="mt-2 text-xs text-muted">
                Todas las métricas del motor se pueden filtrar. Si no pasa ninguna estrategia, el
                registro del build dice qué filtro está bloqueando.
              </p>
            </Section>

            <Section title="Filtro de robustez estricta">
              <Row label="Criterio">
                <label className="flex items-center gap-2 text-sm">
                  <input type="checkbox" checked={form.porRobustez} aria-label="Exigir robustez estricta"
                    onChange={e => setForm({ ...form, porRobustez: e.target.checked })} />
                  <span>Exigir robustez estricta</span>
                </label>
              </Row>
              <Row label="Operaciones mínimas">
                <input type="number" min={1} className={`${inputCls} w-28`} aria-label="Operaciones mínimas"
                  value={form.minTrades} onChange={e => setForm({ ...form, minTrades: +e.target.value })} />
              </Row>
              <Row label={<>Monte Carlo integrado<HelpTip termId="monte-carlo" /></>}>
                <input type="checkbox" checked={form.porRobustez || form.monteCarlo}
                  disabled={form.porRobustez} aria-label="Monte Carlo integrado"
                  onChange={e => setForm({ ...form, monteCarlo: e.target.checked })} />
                {form.porRobustez && <span className="text-xs text-muted">obligatorio en modo estricto</span>}
              </Row>
              {form.porRobustez && pesos.length > 0 && (
                <div className="mt-2 rounded-md border border-border bg-surface-raised p-2">
                  <p className="mb-1 text-xs font-semibold text-muted">
                    Solo se guardan las que pasan todos los criterios
                  </p>
                  <p className="mb-1 text-xs text-muted">
                    Validación OOS ≥ 30 operaciones y rentable con drawdown ≤ 30 %, WFE ≥ 50 %,
                    Monte Carlo 6/6, SPP de parámetros aprobado y perfil sin picos puntuales.
                    La búsqueda solo lee el entrenamiento (50 %); el holdout final (20 %) no se usa para buscar.
                    Si ninguna cumple, no se guarda ninguna.
                    El score solo ordena las calificadas.
                  </p>
                  <ul className="space-y-0.5">
                    {pesos.map(w => (
                      <li key={w.key} className="text-xs text-muted">
                        <span className="font-mono text-text">{Math.round(w.peso * 100)} %</span> · {w.desc}
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </Section>
            </div>
          </details>
        )}
      </form>
    </Page>
  )
}

/* ───────────────────────── S03 · Build en vivo ─────────────────── */

export function S03BuildRun() {
  const params = useParams()
  const buildId = params.buildId ? +params.buildId : 1
  const navigate = useNavigate()
  const [b, setB] = useState<BuildRec | null>(null)
  const [lines, setLines] = useState<Array<{ level: 'info' | 'warn' | 'error'; message: string; ts: number }>>([])
  const [progress, setProgress] = useState(0)

  useEffect(() => {
    const iv = setInterval(async () => {
      const all = await api.listBuilds()
      setB(all.find(x => x.id === buildId) ?? null)
    }, 700)
    return () => clearInterval(iv)
  }, [buildId])

  useEffect(() => {
    const off = onBuildEvent(e => {
      if (e.buildId !== buildId && e.buildId !== 0) return
      setLines(prev => [{ level: e.level, message: e.message, ts: e.ts }, ...prev].slice(0, 300))
      if (e.progress != null) setProgress(p => Math.max(p, e.progress!))
    })
    return off
  }, [buildId])

  const running = b?.status === 'running'
  const finished = b != null && ['done', 'cancelled', 'error'].includes(b.status)
  const statusLabel = b?.status === 'running' ? 'EN CURSO'
    : b?.status === 'paused' ? 'PAUSADA'
      : b?.status === 'done' ? 'COMPLETADO'
        : b?.status === 'cancelled' ? 'CANCELADO'
          : b?.status === 'error' ? 'ERROR' : 'PENDIENTE'
  const summary = b?.resultSummary ?? (finished
    ? `Generación ${statusLabel.toLowerCase()}. Pasaron ${b.nPassed} de ${b.nTotal} estrategias.`
    : null)

  return (
    <Page title={`Generación #${buildId}`} icon={<Wand2 size={16} />}
      actions={
        <>
          <Button size="sm" variant="ghost" onClick={() => api.pauseBuild(buildId)} disabled={!running}>
            <Pause size={14} aria-hidden /> Pausar
          </Button>
          <Button size="sm" variant="ghost" onClick={() => api.resumeBuild(buildId)} disabled={running}>
            <Square size={14} aria-hidden /> Reanudar
          </Button>
          <Button size="sm" variant="danger" onClick={() => api.cancelBuild(buildId)} disabled={!running}>
            Detener
          </Button>
        </>
      }>
      <div className="flex h-full flex-col">
        <div className="shrink-0 border-b border-border bg-surface p-4">
          <div className="mb-2 flex items-center gap-3">
            <Progressbar value={finished ? 1 : progress} />
            <Badge
              tone={running ? 'running' : b?.status === 'done' ? 'pass' : b?.status === 'error' ? 'fail' : 'pending'}
              label={statusLabel}
            />
          </div>
          <div className="flex gap-3 text-sm text-muted">
            <span>Pasadas: <b className="text-text">{b?.nPassed ?? 0}</b></span>
            <span>Objetivo: <b className="text-text">{b?.nTotal ?? '—'}</b></span>
          </div>
        </div>
        {summary && (
          <section
            className={`shrink-0 border-b border-border p-3 text-sm ${b?.status === 'error' ? 'bg-danger/10 text-danger' : 'bg-surface-raised text-text'}`}
            role={b?.status === 'error' ? 'alert' : 'status'}
            aria-label="Resultado de la generación"
          >
            <h2 className="mb-1 font-semibold">Resumen de la generación</h2>
            {/* Informe con formato: primera línea como titular y el resto
                como lista, no un muro de texto plano (2026-12-28). */}
            {summary.split('\n').filter(Boolean).map((linea, i) => (
              i === 0
                ? <p key={i} className="mb-2 font-medium">{linea}</p>
                : <p key={i} className={linea.startsWith('·') ? 'ml-4 leading-6' : 'mb-1 leading-6'}>{linea}</p>
            ))}
          </section>
        )}
        <div className="min-h-0 flex-1">
          <BuildLog lines={lines} running={running} className="h-full" />
        </div>
        <div className="shrink-0 border-t border-border p-2">
          <Button size="sm" variant="primary" onClick={() => navigate('/bank')}>
            <LibraryBig aria-hidden size={14} /> Ver Banco de estrategias
          </Button>
        </div>
      </div>
    </Page>
  )
}

/* ───────────────────────── S04 · Bank ──────────────────────────── */


/**
 * Eliminar una estrategia, discreto y con confirmación en el sitio, en la
 * línea de eliminar datos: un clic nunca borra. La confirmación dice qué
 * se borra y qué no se toca.
 */
function DeleteStrategyButton({ id, name, onDeleted }: {
  id: number
  name: string
  onDeleted: (id: number, name: string) => void
}) {
  const [confirmando, setConfirmando] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function eliminar() {
    setBusy(true); setError(null)
    try {
      await api.deleteStrategy(id)
      onDeleted(id, name)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
      setBusy(false)
    }
  }

  if (!confirmando) {
    return (
      <Button size="sm" variant="ghost"
        onClick={e => { e.stopPropagation(); setConfirmando(true) }}
        aria-label={`Eliminar ${name}`}>
        <Trash2 size={13} aria-hidden /> Eliminar
      </Button>
    )
  }
  return (
    <span className="flex flex-wrap items-center gap-1" onClick={e => e.stopPropagation()}>
      <span className="text-xs text-danger">
        ¿Eliminar «{name}»? Se borran la estrategia, sus corridas, veredictos
        y resultados guardados. Tus datos importados y el .mq5 ya guardado
        fuera no se tocan.
      </span>
      <Button size="sm" variant="danger" loading={busy}
        onClick={() => void eliminar()}
        aria-label={`Confirmar eliminar ${name}`}>
        Sí, eliminar
      </Button>
      <Button size="sm" variant="ghost" disabled={busy}
        onClick={() => { setConfirmando(false); setError(null) }}>
        Cancelar
      </Button>
      {error && <span className="text-xs text-danger" role="alert">{error}</span>}
    </span>
  )
}

/** Fila del Banco memorizada: sin esto, cada llegada de veredictos o cambio
 * de orden repintaba la tabla entera y se notaba un tirón (2026-12-28). */
const BankRow = memo(function BankRow({ s, verdict, onOpen, onDeleted, selected, onToggle }: {
  s: StrategyRec
  verdict?: StrategyVerdicts
  onOpen: (id: number) => void
  onDeleted: (id: number, name: string) => void
  selected: boolean
  onToggle: (id: number, checked: boolean) => void
}) {
  const m = s.lastRun?.metrics
  return (
    <tr className="cursor-pointer hover:bg-surface-raised"
      onClick={() => onOpen(s.id)}
      tabIndex={0}
      onKeyDown={e => { if (e.key === 'Enter') onOpen(s.id) }}>
      <td className="px-3 py-2" onClick={e => e.stopPropagation()}>
        <input type="checkbox" checked={selected}
          aria-label={`Seleccionar ${s.name}`}
          onChange={e => onToggle(s.id, e.target.checked)} />
      </td>
      <td className="px-3 py-2">
        <span className="flex items-center gap-2">
          {s.status === 'dirty' && <AlertTriangle aria-hidden size={13} className="text-danger" />}
          {s.name}
          <Badge tone="pending"
            label={s.direction === 'short' ? 'Venta' : 'Compra'} />
        </span>
      </td>
      <td className="px-3 py-2 font-mono">{s.symbol ?? symName(s.symbolId)}</td>
      <td className="px-3 py-2 font-mono text-muted">{s.timeframe}</td>
      <td className="px-3 py-2 whitespace-nowrap text-muted">
        {s.createdAt ? fmtDate(s.createdAt) : '—'}
      </td>
      <td className={`px-3 py-2 text-right font-mono ${(m?.netProfit ?? 0) >= 0 ? 'text-success' : 'text-danger'}`}>
        {fmtMoney(m?.netProfit)}
      </td>
      <td className="px-3 py-2 text-right font-mono">{fmtNum(m?.profitFactor)}</td>
      <td className="px-3 py-2 text-right font-mono">{m ? `${(m.winRate * 100).toFixed(0)}%` : '—'}</td>
      <td className="px-3 py-2 text-right font-mono">{fmtNum(m?.maxDD, 1)}%</td>
      <td className="px-3 py-2 text-right font-mono">{m?.nTrades ?? '—'}</td>
      <td className="px-3 py-2 text-right font-mono">{fmtNum(m?.sharpe)}</td>
      <td className="px-3 py-2">
        {verdict
          ? <Badge tone={estadoTone(verdict.overall)} label={estadoTexto(verdict.overall)} />
          : <span className="text-xs text-muted">sin calcular</span>}
      </td>
      <td className="px-3 py-2 text-right font-mono text-xs text-muted">
        {s.robustScore != null ? fmtNum(s.robustScore, 0) : '—'}
      </td>
      <td className="px-3 py-2">
        <DeleteStrategyButton id={s.id} name={s.name} onDeleted={onDeleted} />
      </td>
    </tr>
  )
})

export function S04Bank() {
  const [rows, setRows] = useState<StrategyRec[] | null>(null)
  const navigate = useNavigate()
  const location = useLocation()
  const abrirEstrategia = useCallback((id: number) => navigate(`/strategy/${id}`), [navigate])
  const [aviso, setAviso] = useState<string | null>(
    () => (location.state as { aviso?: string } | null)?.aviso ?? null)
  const [selected, setSelected] = useState<Set<number>>(new Set())
  const [confirmMulti, setConfirmMulti] = useState(false)
  const [multiBusy, setMultiBusy] = useState(false)
  const [multiError, setMultiError] = useState<string | null>(null)
  const alternarSeleccion = useCallback((id: number, checked: boolean) => {
    setSelected(current => {
      const next = new Set(current)
      if (checked) next.add(id); else next.delete(id)
      return next
    })
    setConfirmMulti(false)
    setMultiError(null)
  }, [])
  const alEliminar = useCallback((id: number, name: string) => {
    setRows(current => current?.filter(r => r.id !== id) ?? current)
    setVerdicts(current => {
      const next = { ...current }
      delete next[id]
      return next
    })
    setSelected(current => {
      const next = new Set(current)
      next.delete(id)
      return next
    })
    setAviso(`Estrategia «${name}» eliminada del Banco.`)
  }, [])

  async function eliminarSeleccionadas() {
    if (!selected.size || multiBusy) return
    setMultiBusy(true); setMultiError(null)
    try {
      const n = await api.deleteStrategies([...selected])
      setRows(current => current?.filter(r => !selected.has(r.id)) ?? current)
      setVerdicts(current => {
        const next = { ...current }
        for (const id of selected) delete next[id]
        return next
      })
      setSelected(new Set())
      setConfirmMulti(false)
      setAviso(`${n} estrategias eliminadas del Banco.`)
    } catch (e) {
      setMultiError(e instanceof Error ? e.message : String(e))
    } finally {
      setMultiBusy(false)
    }
  }

  useEffect(() => { api.listBank({}).then(setRows) }, [])

  const cols = useMemo(() => ([
    { key: 'name', label: 'Estrategia', help: undefined },
    { key: 'symbol', label: 'Símbolo', help: undefined },
    { key: 'tf', label: 'TF', help: 'timeframe' },
    { key: 'created', label: 'Construida', help: undefined },
    { key: 'net', label: 'Beneficio neto', help: 'beneficio-neto' },
    { key: 'pf', label: 'PF', help: 'profit-factor' },
    { key: 'wr', label: 'Tasa de acierto', help: 'tasa-acierto' },
    { key: 'dd', label: 'Max DD', help: 'max-dd' },
    { key: 'trades', label: 'Trades', help: undefined },
    { key: 'sharpe', label: 'Sharpe', help: 'sharpe' },
    { key: 'rob', label: 'Robustez', help: 'robustez' },
    { key: 'score', label: 'Score', help: 'score' },
  ] as const), [])

  const [verdicts, setVerdicts] = useState<Record<number, StrategyVerdicts>>({})
  const [calcBusy, setCalcBusy] = useState(false)
  const [calcMsg, setCalcMsg] = useState<string | null>(null)
  const [calcProgress, setCalcProgress] = useState<{ completed: number; total: number } | null>(null)
  const [sort, setSort] = useState<BankSort | null>(null)

  // veredictos ya calculados (cache) para las estrategias del banco
  useEffect(() => {
    if (!rows?.length) return
    let alive = true
    api.listVerdicts(rows.map(r => r.id)).then(res => {
      if (!alive) return
      const map: Record<number, StrategyVerdicts> = {}
      for (const v of res) map[v.strategyId] = v
      setVerdicts(map)
    })
    return () => { alive = false }
  }, [rows])

  const sortedRows = useMemo(() => {
    if (!rows || !sort) return rows ?? []
    const sortValue = (strategy: StrategyRec): string | number | null => {
      const metrics = strategy.lastRun?.metrics
      switch (sort.key) {
        case 'name': return strategy.name
        case 'symbol': return strategy.symbol ?? symName(strategy.symbolId)
        case 'tf': return strategy.timeframe
        case 'created': return strategy.createdAt || null
        case 'net': return metrics?.netProfit ?? null
        case 'pf': return metrics?.profitFactor ?? null
        case 'wr': return metrics?.winRate ?? null
        case 'dd': return metrics?.maxDD ?? null
        case 'trades': return metrics?.nTrades ?? null
        case 'sharpe': return metrics?.sharpe ?? null
        case 'rob': {
          const overall = verdicts[strategy.id]?.overall
          return overall === 'pass' ? 3 : overall === 'warn' ? 2 : overall === 'fail' ? 1 : 0
        }
        case 'score': return strategy.robustScore ?? null
      }
    }
    return [...rows].sort((a, b) => {
      const aValue = sortValue(a)
      const bValue = sortValue(b)
      if (aValue == null) return bValue == null ? 0 : 1
      if (bValue == null) return -1
      const comparison = typeof aValue === 'string' && typeof bValue === 'string'
        ? aValue.localeCompare(bValue, 'es')
        : Number(aValue) - Number(bValue)
      if (comparison === 0) return a.name.localeCompare(b.name, 'es')
      return sort.direction === 'asc' ? comparison : -comparison
    })
  }, [rows, sort, verdicts])

  function ordenarPor(key: BankSortKey) {
    setSort(current => {
      if (current?.key === key) {
        return { key, direction: current.direction === 'desc' ? 'asc' : 'desc' }
      }
      // BUG-021: el primer clic siempre ordena ascendente y el segundo
      // descendente, como promete la guía (caso manual C5), sin excepciones
      // por tipo de columna.
      return { key, direction: 'asc' }
    })
  }

  async function calcularVerdicts() {
    if (!rows?.length || calcBusy) return
    setCalcBusy(true)
    setCalcMsg(null)
    setCalcProgress({ completed: 0, total: rows.length })
    let completed = 0
    try {
      await api.computeVerdicts(rows.map(r => r.id), (done, total, result) => {
        completed = done
        setCalcProgress({ completed: done, total })
        setVerdicts(current => ({ ...current, [result.strategyId]: result }))
      })
      setCalcMsg(`Veredictos calculados para ${completed} estrategias.`)
    } catch (e) {
      setCalcMsg(`Cálculo interrumpido (${completed} de ${rows.length} completadas): ${e instanceof Error ? e.message : String(e)}`)
    } finally {
      setCalcBusy(false)
    }
  }

  return (
    <Page
      title="Banco de estrategias"
      icon={<LibraryBig aria-hidden size={16} />}
      actions={
        <div className="flex items-center gap-3">
          <span className="text-sm text-muted">{rows?.length ?? '…'} estrategias</span>
          <Button variant="primary" size="sm" loading={calcBusy} disabled={!rows?.length || !api.isDesktop()} onClick={() => void calcularVerdicts()}>
            Calcular veredictos
          </Button>
        </div>
      }
    >
      {calcProgress && (
        <div className="mx-3 mt-3 rounded-md border border-border bg-surface p-3" aria-live="polite">
          <div className="mb-2 flex flex-wrap items-center justify-between gap-2 text-sm">
            <span>
              Veredictos completados: <b className="text-text">{calcProgress.completed} de {calcProgress.total}</b>
              {' · '}{calcProgress.total - calcProgress.completed} restantes
            </span>
            <span className="text-muted">{calcProgress.total ? Math.round(calcProgress.completed / calcProgress.total * 100) : 100}%</span>
          </div>
          <div
            className="h-2 overflow-hidden rounded-full bg-surface-raised"
            role="progressbar"
            aria-label="Progreso del cálculo de veredictos"
            aria-valuemin={0}
            aria-valuemax={calcProgress.total}
            aria-valuenow={calcProgress.completed}
          >
            <div
              className="h-full rounded-full bg-accent transition-[width]"
              style={{ width: `${calcProgress.total ? calcProgress.completed / calcProgress.total * 100 : 100}%` }}
            />
          </div>
          {calcMsg && (
            <p className={`mt-2 text-xs ${calcMsg.startsWith('Cálculo interrumpido') ? 'text-danger' : 'text-muted'}`}
              role={calcMsg.startsWith('Cálculo interrumpido') ? 'alert' : 'status'}>
              {calcMsg}
            </p>
          )}
        </div>
      )}
      {!api.isDesktop() && (
        <p className="mx-3 mt-3 text-xs text-warning" role="status">
          Los veredictos requieren la aplicación de escritorio; el navegador no calcula ni inventa resultados de robustez.
        </p>
      )}
      {aviso && (
        <p className="mx-3 mt-3 text-sm text-muted" role="status">{aviso}</p>
      )}
      {selected.size > 0 && (
        <div className="mx-3 mt-3 flex flex-wrap items-center gap-2 rounded-md border border-border bg-surface p-3">
          <span className="text-sm text-muted">
            {selected.size} {selected.size === 1 ? 'estrategia seleccionada' : 'estrategias seleccionadas'}
          </span>
          {!confirmMulti ? (
            <>
              <Button size="sm" variant="danger" onClick={() => setConfirmMulti(true)}>
                <Trash2 size={13} aria-hidden /> Eliminar seleccionadas ({selected.size})
              </Button>
              <Button size="sm" variant="ghost"
                onClick={() => { setSelected(new Set()); setMultiError(null) }}>
                Quitar selección
              </Button>
            </>
          ) : (
            <>
              <span className="text-sm text-danger">
                ¿Eliminar {selected.size} {selected.size === 1 ? 'estrategia' : 'estrategias'}?
                Se borran las estrategias, sus corridas, veredictos y resultados
                guardados. Tus datos importados y los .mq5 ya guardados fuera no se tocan.
              </span>
              <Button size="sm" variant="danger" loading={multiBusy}
                onClick={() => void eliminarSeleccionadas()}
                aria-label={`Confirmar eliminar ${selected.size} estrategias seleccionadas`}>
                Sí, eliminar {selected.size}
              </Button>
              <Button size="sm" variant="ghost" disabled={multiBusy}
                onClick={() => { setConfirmMulti(false); setMultiError(null) }}>
                Cancelar
              </Button>
            </>
          )}
          {multiError && <span className="text-xs text-danger" role="alert">{multiError}</span>}
        </div>
      )}
      {!rows ? <TableSkeleton /> : rows.length === 0 ? (
        <EmptyState title="El banco está vacío"
          hint="Genera tu primera tanda: el motor dejará aquí las estrategias que pasen los filtros."
          action={<Button variant="primary" onClick={() => navigate('/build/new')}>Nueva generación</Button>} />
      ) : (
        <div className="overflow-x-auto qf-scroll">
          <table className="w-full min-w-[980px] text-sm">
          <thead>
            <tr className="bg-surface text-left text-xs text-muted">
              <th className="px-3 py-2 font-medium">
                <input type="checkbox"
                  aria-label="Seleccionar todas las estrategias visibles"
                  checked={sortedRows.length > 0 && sortedRows.every(s => selected.has(s.id))}
                  onChange={e => {
                    setSelected(e.target.checked
                      ? new Set(sortedRows.map(s => s.id))
                      : new Set())
                    setConfirmMulti(false)
                    setMultiError(null)
                  }} />
              </th>
              {cols.map(c => (
                <th key={c.key} className="px-3 py-2 font-medium"
                  aria-sort={sort?.key === c.key ? (sort.direction === 'asc' ? 'ascending' : 'descending') : 'none'}>
                  <button type="button" className="inline-flex items-center gap-1 hover:text-text"
                    onClick={() => ordenarPor(c.key)}
                    aria-label={`Ordenar por ${c.label}${sort?.key === c.key ? sort.direction === 'asc' ? ', ascendente' : ', descendente' : ''}`}>
                    {c.label}
                    {sort?.key === c.key
                      ? sort.direction === 'asc' ? <ArrowUp size={13} aria-hidden /> : <ArrowDown size={13} aria-hidden />
                      : <ArrowUpDown size={13} aria-hidden className="opacity-50" />}
                  </button>
                  {c.help && <HelpTip termId={c.help} />}
                </th>
              ))}
              <th className="px-3 py-2 font-medium">Acciones</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border">
            {sortedRows.map(s => (
              <BankRow key={s.id} s={s} verdict={verdicts[s.id]}
                onOpen={abrirEstrategia} onDeleted={alEliminar}
                selected={selected.has(s.id)} onToggle={alternarSeleccion} />
            ))}
          </tbody>
        </table>
        </div>
      )}
    </Page>
  )
}

/* ───────────────────────── S05 · Detalle ───────────────────────── */

export function S05Strategy() {
  const { id } = useParams()
  const navigate = useNavigate()
  const [s, setS] = useState<StrategyRec | null>(null)
  const [script, setScript] = useState<string | null>(null)
  const [analisis, setAnalisis] = useState<{ veredicto: string; etiqueta: string; metricas: Record<string, number>; notas: string } | null>(null)
  const [historial, setHistorial] = useState<Array<{ id: number; script: string; verdict: string; label: string; createdAt: number }>>([])
  const [riesgo, setRiesgo] = useState<Awaited<ReturnType<typeof api.analyzeStrategyRisk>> | null>(null)
  const [riesgoMsg, setRiesgoMsg] = useState<string | null>(null)
  const [riesgoBusy, setRiesgoBusy] = useState(false)
  const [caMsg, setCaMsg] = useState<string | null>(null)
  const [caBusy, setCaBusy] = useState(false)
  const [tickDataset, setTickDataset] = useState<DataFileRec | null>(null)
  const [tickSymbolName, setTickSymbolName] = useState<string | null>(null)
  const [tickResult, setTickResult] = useState<TickBacktestResult | null>(null)
  const [tickMsg, setTickMsg] = useState<string | null>(null)
  const [tickBusy, setTickBusy] = useState(false)
  const [chart, setChart] = useState<ChartSeries | null>(null)
  const [chartMsg, setChartMsg] = useState<string | null>(null)
  useEffect(() => { api.getStrategy(+id!).then(setS) }, [id])
  useEffect(() => {
    let alive = true
    setChart(null); setChartMsg(null)
    api.getStrategyChart(+id!)
      .then(c => { if (alive) setChart(c) })
      .catch(e => {
        if (alive) setChartMsg(e instanceof Error ? e.message : String(e))
      })
    return () => { alive = false }
  }, [id])
  useEffect(() => {
    if (!s) return
    let alive = true
    Promise.all([api.listDataFiles(), api.listSymbols()])
      .then(([files, symbols]) => {
        if (!alive) return
        const symbolId = s.symbolId > 0
          ? s.symbolId
          : symbols.find(sym => sym.name === s.symbol)?.id
        setTickSymbolName(s.symbol ?? symbols.find(sym => sym.id === symbolId)?.name ?? null)
        setTickDataset(
          files.find(f => f.storageKind === 'mt5_ticks' && f.symbolId === symbolId) ?? null)
      })
      .catch(() => { if (alive) setTickDataset(null) })
    return () => { alive = false }
  }, [s])
  useEffect(() => {
    api.listCustomAnalyses(+id!).then(setHistorial).catch(() => setHistorial([]))
  }, [id])
  const m = s?.lastRun?.metrics

  async function analizarRiesgo() {
    if (!s) return
    setRiesgoBusy(true); setRiesgoMsg(null)
    try {
      const r = await api.analyzeStrategyRisk(s.id)
      setRiesgo(r)
    } catch (e) {
      setRiesgoMsg(e instanceof Error ? e.message : String(e))
    } finally {
      setRiesgoBusy(false)
    }
  }

  async function elegirScript() {
    const ruta = await api.pickFile(['py'])
    if (ruta) { setScript(ruta); setCaMsg(null) }
  }

  async function ejecutarScript() {
    if (!script || !s) return
    setCaBusy(true); setCaMsg(null)
    try {
      const r = await api.runCustomAnalysis(s.id, script)
      setAnalisis(r.resultado)
      setHistorial(await api.listCustomAnalyses(s.id))
    } catch (e) {
      setCaMsg(e instanceof Error ? e.message : String(e))
    } finally {
      setCaBusy(false)
    }
  }

  async function probarSobreTicks() {
    if (!s) return
    setTickBusy(true); setTickMsg(null)
    try {
      setTickResult(await api.runTickBacktest(s.id))
    } catch (e) {
      setTickMsg(e instanceof Error ? e.message : String(e))
    } finally {
      setTickBusy(false)
    }
  }

  async function exportarCsv() {
    if (!s) return
    setCaMsg(null)
    try {
      const ruta = await api.exportStrategyCsv(s.id)
      setCaMsg(`Barras exportadas a ${ruta}`)
    } catch (e) {
      setCaMsg(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <Page title={s ? s.name : '…'} icon={<LibraryBig size={16} />}
      actions={
        s ? (
          <Button variant="secondary" onClick={() => navigate(`/strategy/${s.id}/edit`)}>
            Editar regla
          </Button>
        ) : undefined
      }>
      {!s ? <TableSkeleton /> : (
        <div className="space-y-4 p-4">
          <div className="flex justify-end">
            <DeleteStrategyButton id={s.id} name={s.name}
              onDeleted={(_id, name) => navigate('/bank', {
                state: { aviso: `Estrategia «${name}» eliminada del Banco.` },
              })} />
          </div>
          <p className="flex flex-wrap items-center gap-2 text-sm text-muted">
            <Badge tone="pending"
              label={s.direction === 'short' ? 'Venta' : 'Compra'} />
            <span>
              {s.direction === 'short'
                ? 'Vende esperando que el precio baje: stop encima de la entrada y objetivo debajo.'
                : 'Compra esperando que el precio suba: stop debajo de la entrada y objetivo encima.'}
            </span>
          </p>
          <section className="rounded-md border border-border bg-surface p-3">
            <h2 className="mb-1 text-sm font-semibold text-muted">
              Condiciones de entrada: {s.rule?.nConditions ?? 1} de 3
            </h2>
            {s.rule?.error ? (
              <p className="text-xs text-danger" role="alert">{s.rule.error}</p>
            ) : (
              <>
                <ul className="list-disc space-y-1 pl-5 text-sm">
                  {(s.rule?.conditions ?? []).map(c => (
                    <li key={`${c.kind}-${c.label}`}>
                      <b>{c.label}</b>
                      {c.description && <span className="text-muted"> — {c.description}</span>}
                    </li>
                  ))}
                </ul>
                <p className="mt-2 text-xs text-muted">
                  Se entra cuando todas las condiciones están activas y alguna da su señal en
                  la vela cerrada. El máximo es 3 a propósito: con más condiciones la estrategia
                  se ajusta demasiado al pasado (overfitting) y opera muy pocas veces. El stop,
                  el objetivo y el trailing no cuentan en ese máximo
                  {s.rule?.exit
                    ? ` (ahora: stop ${s.rule.exit.slAtrMult} ATR, objetivo ${s.rule.exit.tpAtrMult > 0 ? `${s.rule.exit.tpAtrMult} ATR` : 'sin objetivo'}, trailing ${s.rule.exit.trailingAtrMult > 0 ? `${s.rule.exit.trailingAtrMult} ATR` : 'apagado'})`
                    : ''}.
                </p>
              </>
            )}
          </section>
          <p className="text-xs text-muted">
            <b className="text-text">Métricas de generación</b>
            {' '}({s.symbol ?? symName(s.symbolId)} {s.timeframe.toUpperCase()}
            {s.createdAt ? `, construida el ${fmtDate(s.createdAt)}` : ''})
            {s.lastRun?.dataset?.id
              ? `: probada sobre ${s.lastRun.dataset.nBars?.toLocaleString('es-ES') ?? '—'} velas ${
                  s.lastRun.dataset.timeframe?.toUpperCase() ?? ''}${
                  s.lastRun.dataset.dateFrom && s.lastRun.dataset.dateTo
                    ? ` del ${fmtDate(s.lastRun.dataset.dateFrom)} al ${fmtDate(s.lastRun.dataset.dateTo)} (hora del servidor de MT5)`
                    : ''}${
                  s.lastRun.dataset.sourceName
                    ? ` (fichero ${s.lastRun.dataset.sourceName})` : ''}.`
              : ': el dataset de origen no quedó registrado en esta estrategia antigua.'}
            {' '}No son la misma prueba que «Probar sobre ticks» de abajo, que
            usa tus ticks importados y puede cubrir otro periodo.
          </p>
          <StatRow>
            <StatCard label="Beneficio neto" value={m?.netProfit ?? 0} unit="USD" tone={(m?.netProfit ?? 0) >= 0 ? 'pass' : 'fail'} help="beneficio-neto" />
            {m?.totalCosts != null && (
              <StatCard label="Costes totales" value={m.totalCosts} unit="USD"
                hint="Spread, slippage, comisión y swap de la corrida" help="costes" />
            )}
            <StatCard label="Profit factor" value={m?.profitFactor ?? 0} tone={(m?.profitFactor ?? 0) >= 1.3 ? 'pass' : 'fail'} help="profit-factor" />
            <StatCard label="Tasa de acierto" value={(m?.winRate ?? 0) * 100} unit="%" help="tasa-acierto" />
            <StatCard label="Max DD" value={m?.maxDD ?? 0} unit="%" tone="fail" help="max-dd" />
            <StatCard label="Sharpe anualizado" value={m?.sharpeAnual ?? 0}
              hint="Sobre retornos diarios, comparable con MT5" help="sharpe" />
            <StatCard label="Trades" value={m?.nTrades ?? 0} />
          </StatRow>

          {(s.status === 'dirty' || (s.problems?.length ?? 0) > 0) && (
            <div className="rounded-md border border-danger/40 bg-danger/10 p-3 text-sm text-danger" role="alert">
              <b>{s.status === 'dirty' ? 'Estrategia marcada para revisión.' : 'Detección automática:'}</b>{' '}
              {s.problems?.length
                ? s.problems.join(', ')
                : 'Revisa las métricas y vuelve a ejecutar el backtest antes de usarla.'}
            </div>
          )}

          <section className="rounded-md border border-border bg-surface p-3"
            aria-label="Operaciones sobre el gráfico">
            <h2 className="mb-1 text-base font-semibold">Operaciones sobre el gráfico</h2>
            <p className="mb-2 text-xs text-muted">
              Velas del periodo probado con las entradas y salidas del backtest
              principal. Pulsa una flecha de compra o venta para ver los valores
              de los indicadores y por qué se ejecutó esa orden.
            </p>
            {chart
              ? <StrategyTradesChart series={chart} />
              : chartMsg
                ? <p className="text-sm text-muted" role="status">
                    No se ha podido dibujar el gráfico: {chartMsg}
                  </p>
                : <p className="text-sm text-muted" aria-live="polite">Cargando gráfico…</p>}
          </section>

          <div className="rounded-md border border-border bg-surface p-3">
            <h2 className="mb-2 text-base font-semibold">Curva de equity (backtest principal)</h2>
            <EquityChart series={s.lastRun?.equity ?? null} label="Equity del backtest" height={240}
              oosFrom={s.lastRun?.oosFrac ?? 0.5} oosLabel="Fuera de entrenamiento" />
          </div>

          <VerdictCard strategyIds={[s.id]} title="Veredictos de robustez de esta estrategia" />

          <section className="rounded-md border border-border bg-surface p-3">
            <div className="mb-2 flex items-center gap-2">
              <h2 className="text-sm font-semibold text-muted">Probar sobre ticks</h2>
              <Button variant="secondary" size="sm" loading={tickBusy} className="ml-auto"
                onClick={() => void probarSobreTicks()}>
                Probar sobre ticks
              </Button>
            </div>
            <p className="mb-2 text-xs text-muted">
              La misma estrategia, pero viendo el precio tick a tick con el bid/ask real de
              tus ticks importados, como lo ve MT5. Las señales salen de velas cerradas y la
              ejecución ocurre en el primer tick posterior.
              {tickDataset
                ? ` Hay ${(tickDataset.nTicks ?? 0).toLocaleString('es-ES')} ticks importados de ${tickSymbolName ?? 'este símbolo'}.`
                : ' Todavía no hay ticks importados para este símbolo: impórtalos en Datos con «Importar ticks».'}
              {!api.isDesktop() &&
                ' En el navegador no se puede: requiere la aplicación de escritorio y tus datos locales, y no se simula ningún resultado.'}
            </p>
            {tickMsg && <p className="text-xs text-muted" role="status">{tickMsg}</p>}
            {tickResult && (
              <div className="space-y-2">
                <p className="text-xs text-muted">
                  <b className="text-text">Comparación velas frente a ticks</b>
                  {`: misma estrategia en ${tickResult.symbol} ${tickResult.timeframe.toUpperCase()}, `}
                  {tickResult.dateFromMs && tickResult.dateToMs
                    ? `periodo de los ticks importados, del ${
                        new Date(tickResult.dateFromMs).toISOString().slice(0, 10)} al ${
                        new Date(tickResult.dateToMs).toISOString().slice(0, 10)} (hora del servidor)`
                    : 'periodo de los ticks importados'}
                  {tickResult.sourceName ? `, fichero ${tickResult.sourceName}` : ''}
                  {`. Las velas de esta comparación se construyen desde esos mismos ticks; `}
                  no son las métricas de generación de arriba, que pueden venir de
                  otro dataset y otro periodo.
                </p>
                <div className="flex flex-wrap gap-3 text-xs text-muted">
                  <span>Beneficio neto sobre ticks{' '}
                    <b className="text-text">{fmtMoney(tickResult.metrics.netProfit)}</b></span>
                  <span>Operaciones <b className="text-text">{tickResult.metrics.nTrades}</b></span>
                  <span>Max DD <b className="text-text">{fmtNum(tickResult.metrics.maxDD, 1)} %</b></span>
                  {tickResult.costes && (
                    <span>Costes totales <b className="text-text">{fmtMoney(tickResult.costes.total ?? 0)}</b>
                      {' '}(spread {fmtMoney(tickResult.costes.spread)} · slippage{' '}
                      {fmtMoney(tickResult.costes.slippage)} · comisión{' '}
                      {fmtMoney(tickResult.costes.commission)} · swap{' '}
                      {fmtMoney(tickResult.costes.swap)}; bruto{' '}
                      {fmtMoney(tickResult.costes.grossProfit)})</span>
                  )}
                  <span>Ticks recorridos{' '}
                    <b className="text-text">{tickResult.nTicks.toLocaleString('es-ES')}</b></span>
                  {tickResult.posicionAbierta && (
                    <span>Queda una posición abierta al final de los ticks, sin contar como operación.</span>
                  )}
                </div>
                {tickResult.calentamiento?.aviso && (
                  <p className="text-xs text-muted">{tickResult.calentamiento.aviso}</p>
                )}
                <p className="text-xs text-muted">{tickResult.comparacion.texto}</p>
              </div>
            )}
          </section>

          <details className="rounded-md border border-border bg-surface">
            <summary className="cursor-pointer px-3 py-2.5 text-sm text-muted hover:text-text">
              Avanzado
              <span className="ml-2 text-xs">riesgo MAE/MFE, historial y análisis Python</span>
            </summary>
            <div className="space-y-4 p-3 pt-1">
          <StatRow>
            <StatCard label="Sharpe por operacion" value={m?.sharpe ?? 0}
              hint="El otro Sharpe: por operacion, no anualizado" help="sharpe" />
            <StatCard label="MAE medio" value={m?.maePct ?? 0} unit="%"
              hint="Lo peor que se puso cada posicion" help="mae-mfe" />
          </StatRow>
          <section className="rounded-md border border-border bg-surface p-3">
            <div className="mb-2 flex items-center gap-2">
              <h2 className="text-sm font-semibold text-muted">Riesgo real (MAE / MFE y capital diario)</h2>
              <Button variant="secondary" size="sm" loading={riesgoBusy} className="ml-auto"
                onClick={() => void analizarRiesgo()}>
                Calcular perfil de riesgo
              </Button>
            </div>
            <p className="mb-2 text-xs text-muted">
              MAE es lo peor que se puso la posicion; MFE, lo mejor que llego a tomar. Si el MFE es
              alto y el resultado final mediocre, la salida se esta comiendo el recorrido.
            </p>
            {riesgoMsg && <p className="text-xs text-muted" role="status">{riesgoMsg}</p>}
            {riesgo && (
              <>
                <div className="mb-2 flex flex-wrap gap-3 text-xs text-muted">
                  <span>MAE medio <b className="text-text">{fmtNum(riesgo.maePct, 2)} %</b></span>
                  <span>MFE medio <b className="text-text">{fmtNum(riesgo.mfePct, 2)} %</b></span>
                  <span>peor MAE <b className="text-text">{fmtNum(riesgo.peorMaePct, 2)} %</b></span>
                  <span>mejor MFE <b className="text-text">{fmtNum(riesgo.mejorMfePct, 2)} %</b></span>
                  <span>expectativa <b className="text-text">{fmtMoney(riesgo.expectativa)}</b>
                    {' '}({fmtNum(riesgo.expectativaPct, 2)} %)</span>
                </div>
                <div className="rounded-md border border-border bg-surface p-2">
                  <p className="mb-1 text-xs font-semibold text-muted">Capital diario</p>
                  <EquityChart
                    series={riesgo.capitalDiario.map(p => p.v)}
                    label="Curva de capital diario"
                    height={180} />
                </div>
              </>
            )}
          </section>

          <HistoryPanel strategyId={s.id} title="Historial de analisis de esta estrategia" />

          <section className="rounded-md border border-border bg-surface p-3">
            <h2 className="mb-2 text-sm font-semibold text-muted">Analisis personalizado (Python)</h2>
            <p className="mb-2 text-xs text-muted">
              Elige un script y el motor le pasa la estrategia y sus barras. El script recibe
              <span className="font-mono"> --input &lt;json&gt; </span> y escribe
              <span className="font-mono"> --output &lt;json&gt; </span>. Contrato en
              <span className="font-mono"> replica/custom-analysis.md</span>.
            </p>
            <div className="flex flex-wrap items-center gap-2">
              <Button variant="secondary" size="sm" onClick={() => void elegirScript()}>
                {script ? 'Cambiar script' : 'Elegir script'}
              </Button>
              {script && <span className="font-mono text-xs text-muted">{script.split(/[\\/]/).pop()}</span>}
              <Button variant="primary" size="sm" loading={caBusy} disabled={!script}
                onClick={() => void ejecutarScript()}>
                Ejecutar
              </Button>
              <Button variant="ghost" size="sm" onClick={() => void exportarCsv()}>
                Exportar barras a CSV
              </Button>
            </div>

            {caMsg && <p className="mt-2 text-xs text-muted" role="status">{caMsg}</p>}

            {analisis && (
              <div className="mt-3 rounded-md border border-border bg-surface-raised p-2">
                <p className="text-sm">
                  <Badge tone={analisis.veredicto === 'pass' ? 'pass' : analisis.veredicto === 'fail' ? 'fail' : 'running'}
                    label={analisis.etiqueta || analisis.veredicto.toUpperCase()} />
                </p>
                {Object.keys(analisis.metricas).length > 0 && (
                  <p className="mt-1 font-mono text-xs text-muted">
                    {Object.entries(analisis.metricas).map(([k, v]) => (
                      <span key={k} className="mr-2">{k} {fmtNum(v, 3)}</span>
                    ))}
                  </p>
                )}
                {analisis.notas && <p className="mt-1 text-xs text-muted">{analisis.notas}</p>}
              </div>
            )}

            {historial.length > 0 && (
              <ul className="mt-3 space-y-1">
                {historial.map(h => (
                  <li key={h.id} className="text-xs text-muted">
                    {new Date(h.createdAt * 1000).toLocaleString('es-ES')} · {h.script.split(/[\\/]/).pop()} · {h.label || h.verdict}
                  </li>
                ))}
              </ul>
            )}
          </section>
            </div>
          </details>
        </div>
      )}
    </Page>
  )
}

/* ───────────────────────── S20 · Datos ─────────────────────────── */

export function S20Data() {
  const [symbols, setSymbols] = useState<Awaited<ReturnType<typeof api.listSymbols>>>([])
  const [files, setFiles] = useState<Awaited<ReturnType<typeof api.listDataFiles>>>([])
  const navigate = useNavigate()

  useEffect(() => { api.listSymbols().then(setSymbols); api.listDataFiles().then(setFiles) }, [])

  return (
    <Page title="Datos históricos" icon={<Database size={16} />}
      actions={
        <Button size="sm" variant="secondary" onClick={() => navigate('/data-manager')}>
          Importar histórico
        </Button>
      }>
      <div className="overflow-x-auto qf-scroll">
        <table className="w-full min-w-[720px] text-sm">
          <thead>
            <tr className="bg-surface text-left text-xs text-muted">
              <th className="px-3 py-2 font-medium">Símbolo</th>
              <th className="px-3 py-2 font-medium">Clase</th>
              <th className="px-3 py-2 font-medium">Datasets</th>
              <th className="px-3 py-2 font-medium"><span className="sr-only">Acciones</span></th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border">
            {symbols.map(s => {
              const ds = files.filter(f => f.symbolId === s.id)
              return (
                <tr key={s.id} className="hover:bg-surface-raised">
                  <td className="px-3 py-2 font-mono">{s.name}</td>
                  <td className="px-3 py-2 text-muted">{s.assetClass}</td>
                  <td className="px-3 py-2 text-muted">
                    {ds.length === 0
                      ? <span className="text-warning">sin datos</span>
                      : ds.map(d => (
                        <span key={d.id} className="mr-1 rounded-pill bg-surface-raised px-1.5 py-0.5 font-mono text-xs">
                          {d.timeframe} · {fmtBytes(d.compressedBytes)}
                        </span>
                      ))}
                  </td>
                  <td className="px-3 py-2 text-right">
                    <span className="text-xs text-muted">
                      {ds.length ? 'Históricos disponibles' : 'Importa un CSV desde el gestor de datos'}
                    </span>
                  </td>
                </tr>
              )
            })}
          </tbody>
        </table>
      </div>
    </Page>
  )
}

/* ───────────────────────── S22 · Export ────────────────────────── */

// Solo se anuncia la plataforma con export real: MetaTrader 5 (MT4 quedó
// retirado por D4). Anadir mas plataformas sin generador seria prometer
// algo que no existe.
const platforms: Array<{ key: Platform; label: string; note: string }> = [
  { key: 'mql5', label: 'MetaTrader 5', note: 'El mismo EA sirve en cuentas hedge y netting: el modo lo fija la cuenta del broker.' },
]

export function S22Export() {
  const [rows, setRows] = useState<StrategyRec[]>([])
  const [sel, setSel] = useState<StrategyRec | null>(null)
  const [platform, setPlatform] = useState<Platform>('mql5')
  const [code, setCode] = useState<string | null>(null)
  const [verif, setVerif] = useState<ExportVerificacion | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [guardado, setGuardado] = useState<string | null>(null)
  const [guardando, setGuardando] = useState(false)

  useEffect(() => { api.listBank({}).then(setRows) }, [])

  const ficheroMq5 = sel
    ? nombreFicheroMq5({
      nombre: sel.name,
      simbolo: verif?.simbolo || sel.symbol || symName(sel.symbolId),
      timeframe: verif?.timeframe || sel.timeframe,
      direccion: sel.direction,
    })
    : null

  async function generate() {
    if (!sel) return
    setBusy(true); setCode(null); setVerif(null); setError(null); setGuardado(null)
    try {
      const out = await api.exportStrategy(sel.id, platform)
      setCode(out.code)
      setVerif(out.verificacion)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  async function guardarMq5() {
    if (!code || !ficheroMq5) return
    setGuardando(true); setError(null)
    try {
      const r = await api.saveMq5File(code, ficheroMq5)
      if (r) {
        setGuardado(r.filePath
          ? `Guardado como ${r.fileName} en ${r.filePath}. Ábrelo en MetaEditor y compílalo: debe dar 0 errores.`
          : `Descargado ${r.fileName}. Ábrelo en MetaEditor y compílalo: debe dar 0 errores.`)
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setGuardando(false)
    }
  }

  async function copiarCodigo() {
    if (!code) return
    try {
      await navigator.clipboard.writeText(code)
      setGuardado('Código copiado. Pégalo en un archivo .mq5 si prefieres guardarlo a mano.')
    } catch {
      setError('No se pudo copiar automáticamente; selecciona el código y cópialo a mano.')
    }
  }

  return (
    <Page title="Exportar a MT5" icon={<FileCode2 size={16} />}>
      <div className="grid gap-4 p-4 xl:grid-cols-[1fr_1.2fr]">
        <div>
          <h2 className="mb-2 text-base font-semibold">1. Elige la estrategia</h2>
          <div className="max-h-64 overflow-auto qf-scroll rounded-md border border-border">
            {rows.length === 0 ? (
              <EmptyState title="Sin estrategias" hint="Genera una estrategia primero." />
            ) : (
              <ul className="divide-y divide-border">
                {rows.map(r => (
                  <li key={r.id}>
                    <button
                      className={`flex w-full items-center gap-2 px-3 py-2 text-left text-sm hover:bg-surface-raised ${sel?.id === r.id ? 'bg-surface-raised' : ''}`}
                      onClick={() => { setSel(r); setCode(null); setVerif(null); setError(null); setGuardado(null) }}
                      aria-pressed={sel?.id === r.id}>
                      <span className="flex-1 truncate">{r.name}</span>
                      <span className="font-mono text-xs text-muted">{fmtMoney(r.lastRun?.metrics?.netProfit)}</span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>

          <h2 className="mb-2 mt-4 text-base font-semibold">2. Plataforma</h2>
          <div className="grid grid-cols-2 gap-2" role="radiogroup" aria-label="Plataforma de destino">
            {platforms.map(p => (
              <button key={p.key} role="radio" aria-checked={platform === p.key}
                onClick={() => { setPlatform(p.key); setCode(null) }}
                className={`rounded-md border px-3 py-2 text-left text-sm ${
                  platform === p.key ? 'border-accent text-accent' : 'border-border text-muted hover:border-border-input'}`}>
                {p.label}
              </button>
            ))}
          </div>
          <p className="mt-2 text-xs text-muted">{platforms.find(p => p.key === platform)?.note}</p>
          <p className="mt-1 text-xs text-muted">
            Solo hay export real para MetaTrader 5. No se anuncian otras plataformas hasta que
            haya un generador de verdad: es preferible a devolver un hueco.
          </p>

          <Button variant="primary" className="mt-4" loading={busy} disabled={!sel} onClick={generate}>
            <Play size={14} aria-hidden /> Generar código
          </Button>
          {error && <p className="mt-2 text-sm text-danger" role="alert">{error}</p>}
        </div>

        <div className="flex min-h-0 flex-col">
          <h2 className="mb-2 text-base font-semibold">3. Código generado</h2>
          {code ? (
            <>
              <pre className="flex-1 overflow-auto qf-scroll rounded-md border border-border bg-surface p-3 font-mono text-xs text-muted">{code}</pre>
              {verif && (
                <div className="mt-3 rounded-md border border-border bg-surface p-3">
                  <h3 className="mb-2 text-sm font-semibold text-muted">Verificacion antes de fiarte del EA</h3>
                  <p className="mb-2 text-xs text-muted">
                    Regla exportada: <b className="text-text">{verif.regla}</b>
                    {Object.entries(verif.parametros ?? {}).map(([k, v]) => (
                      <span key={k} className="ml-2 font-mono text-muted">{k}={v}</span>
                    ))}
                  </p>

                  {verif.magic !== undefined && (
                    <p className="mb-2 text-xs text-muted">
                      Identidad del EA: número mágico <b className="text-text">{verif.magic}</b>
                      {verif.simbolo && <> · solo opera en <b className="text-text">{verif.simbolo} {verif.timeframe?.toUpperCase()}</b></>}
                      {verif.lotaje && <> · lotaje {verif.lotaje.lotesFijos} lotes fijo (riesgo % opcional en MT5)</>}
                      {verif.hash && <> · huella <span className="font-mono">{verif.hash}</span></>}
                    </p>
                  )}
                  <h4 className="mb-1 text-xs font-semibold text-muted">Lo que el backtest ha asumido</h4>
                  <ul className="mb-3 list-inside list-disc text-xs text-muted">
                    {(verif.supuestos ?? []).map((s, i) => <li key={i}>{s}</li>)}
                  </ul>

                  <h4 className="mb-1 text-xs font-semibold text-muted">Checklist en MetaTrader</h4>
                  <ol className="mb-2 list-inside list-decimal text-xs text-muted">
                    {(verif.checklist ?? []).map((c, i) => <li key={i}>{c}</li>)}
                  </ol>
                  <p className="text-xs text-muted">
                    Documento completo: <span className="font-mono">{verif.documento}</span>
                  </p>
                </div>
              )}
              <div className="mt-3 flex flex-wrap items-center gap-2">
                <Button variant="primary" loading={guardando} onClick={guardarMq5}>
                  <Download size={14} aria-hidden /> Guardar .mq5
                </Button>
                <Button variant="ghost" size="sm" onClick={copiarCodigo}>
                  Copiar código
                </Button>
                {ficheroMq5 && (
                  <span className="font-mono text-xs text-muted">{ficheroMq5}</span>
                )}
              </div>
              <p className="mt-2 text-xs text-muted">
                «Guardar .mq5» guarda el EA directamente como archivo .mq5, sin copiar y pegar.
                Guárdalo en la carpeta de expertos de tu MT5 y ábrelo en MetaEditor.
              </p>
              {guardado && <p className="mt-2 text-sm text-success" role="status">{guardado}</p>}
            </>
          ) : (
            <div className="flex flex-1 items-center justify-center rounded-md border border-border bg-surface text-sm text-muted">
              {busy ? 'Generando…' : 'Aún no hay código. Genera uno.'}
            </div>
          )}
        </div>
      </div>
    </Page>
  )
}

/* ───────────────────────── /design ─────────────────────────────── */

export function DesignPage() {
  const roles = ['bg', 'surface', 'surface-raised', 'border', 'border-input', 'text', 'text-muted', 'accent', 'on-accent', 'danger', 'success', 'warning']
  return (
    <Page title="Sistema de diseño" icon={<Download aria-hidden size={16} />}>
      <div className="space-y-6 p-4">
        <section>
          <h2 className="mb-2 text-base font-semibold">Roles de color</h2>
          <div className="grid grid-cols-4 gap-2">
            {roles.map(r => (
              <div key={r}>
                <div className="h-14 rounded-md border border-border" style={{ background: `var(--color-${r})` }} />
                <p className="mt-1 text-xs text-muted">{r}</p>
              </div>
            ))}
          </div>
        </section>
        <section>
          <h2 className="mb-2 text-base font-semibold">Tipografía</h2>
          <p className="text-xs">xs 12 · <span className="text-sm">sm 13</span> · base 14 · <b className="text-lg">lg 16 semibold</b> · <b className="text-xl">xl 20</b> · <b className="text-display">display 28</b></p>
          <p className="mt-1 font-mono text-sm">mono: JetBrains Mono — 42.230,55</p>
        </section>
        <section>
          <h2 className="mb-2 text-base font-semibold">Botones</h2>
          <div className="flex flex-wrap gap-2">
            <Button variant="primary">Primary</Button>
            <Button variant="secondary">Secondary</Button>
            <Button variant="ghost">Ghost</Button>
            <Button variant="danger">Danger</Button>
            <Button loading>Loading</Button>
            <Button disabled>Disabled</Button>
          </div>
        </section>
        <section>
          <h2 className="mb-2 text-base font-semibold">Badges y stats</h2>
          <div className="flex items-center gap-2">
            <Badge tone="pass" /><Badge tone="fail" /><Badge tone="running" /><Badge tone="pending" />
          </div>
          <StatRow className="mt-3">
            <StatCard label="Beneficio neto" value={42230} unit="USD" tone="pass" delta={12} />
            <StatCard label="Max DD" value={18.2} unit="%" tone="fail" delta={-4} />
            <StatCard label="Tasa de acierto" value={63.5} unit="%" />
          </StatRow>
        </section>
      </div>
    </Page>
  )
}

/* ───────────────────── stubs por fase (S06..) ──────────────────── */
// S06, S07, S12, S13 viven en ./phase2.tsx (Fase 2)

export { S08Retester, S09Improver, S10Optimizer, S11Opt3D, S14Robustness, S16Projects, S18Portfolio } from './phase3'
export { S15OptProfile, S19PortfolioResults, S21DataManager, S23Settings, S24Analyzer } from './phase4'

/* ───────────────────── S25 · Ideas futuras ──────────────────────
   Funcionalidades que el programa de referencia tiene y SophieQuant aún
   no, o solo en parte. Sin cifra: es una lista de ideas para el futuro,
   no una nota ni un objetivo (decisión de Jesús, 2026-12-27:
   funcionalidad sí, número no). La fuente se edita a mano en
   src/data/ideas-futuras.json. */
import ideasFuturas from '../data/ideas-futuras.json'

const encajeTone = (encaje: string): 'pass' | 'running' | 'pending' =>
  encaje === 'encaja' ? 'pass' : encaje.includes('avanzado') ? 'running' : 'pending'

export const S25IdeasFuturas = () => (
  <Page title="Ideas futuras" icon={<Lightbulb size={16} />}>
    <div className="space-y-4 p-4">
      <section className="rounded-md border border-border bg-surface p-3">
        <p className="text-sm text-text">
          Cosas que el programa de referencia sabe hacer y SophieQuant todavía no,
          o solo en parte. Es una lista de ideas por si algún día apetece ampliar:
          no es una nota, no es un objetivo y nada de esto está prometido.
          La app se hace a tu gusto y la sencillez manda.
        </p>
        <p className="mt-2 text-xs text-muted">
          Cada idea dice para qué sirve y si encaja con una app sencilla.
          Lo que ya funciona no aparece aquí; eso está explicado en la{' '}
          <Link to="/docs" className="underline">Documentación</Link>.
        </p>
      </section>

      {ideasFuturas.grupos.map(g => (
        <section key={g.grupo} className="rounded-md border border-border bg-surface p-3">
          <h2 className="mb-2 text-sm font-semibold text-muted">{g.grupo}</h2>
          <ul className="space-y-3">
            {g.ideas.map(idea => (
              <li key={idea.nombre} className="text-sm">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="font-medium text-text">{idea.nombre}</span>
                  <Badge tone={idea.estado === 'parcial' ? 'running' : 'pending'}
                    label={idea.estado === 'parcial' ? 'parcial' : 'sin hacer'} />
                  <Badge tone={encajeTone(idea.encaje)} label={idea.encaje} />
                </div>
                <p className="mt-0.5 text-text">{idea.para_que}</p>
                <p className="mt-0.5 text-xs text-muted">{idea.motivo}</p>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  </Page>
)


export { S06Chart, S07Editor, S12WfMatrix, S13MonteCarlo } from './phase2'