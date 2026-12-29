import { useEffect, useMemo, useState } from 'react'
import { useNavigate, useParams } from 'react-router-dom'
import { Play, Repeat, Columns3, AlertTriangle, RefreshCw, CheckCircle } from 'lucide-react'
import { api } from '../lib/api'
import type { McSuiteResult, WfMatrixResult, ChartSeries, SavedStrategy } from '../lib/api'
import type { StrategyRec } from '../lib/types'
import { Page } from '../components/Page'
import { Button } from '../components/Button'
import { Badge } from '../components/Badge'
import { EmptyState } from '../components/EmptyState'
import { TableSkeleton } from '../components/TableSkeleton'
import { StrategyTradesChart } from '../components/StrategyTradesChart'
import { fmtMoney, fmtNum } from '../lib/utils'
import {
  catalogo, etiquetaCondicion, metaDe, reglaSeed, validarRegla,
  MAX_CONDICIONES, type RuleRec,
} from '../lib/rule'

/* ───────────────────────── S13 · Monte Carlo ────────────────────── */

const mcTests = [
  { key: 'shuffle', label: 'Reordenar trades' },
  { key: 'skip', label: 'Saltar trades al azar' },
  { key: 'randomize_params', label: 'Aleatorizar parámetros' },
  { key: 'drawdown', label: 'Simulación de drawdown' },
  { key: 'duplicate', label: 'Duplicar operaciones' },
  { key: 'skip_certain', label: 'Omitir períodos' },
]

export function S13MonteCarlo() {
  const [rows, setRows] = useState<StrategyRec[]>([])
  const [sel, setSel] = useState<StrategyRec | null>(null)
  const [tests, setTests] = useState<string[]>(['shuffle', 'skip', 'randomize_params'])
  const [busy, setBusy] = useState(false)
  const [suite, setSuite] = useState<McSuiteResult | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => { api.listBank({}).then(rs => { setRows(rs); setSel(rs[0] ?? null) }) }, [])

  const toggle = (k: string) => setTests(prev => prev.includes(k) ? prev.filter(t => t !== k) : [...prev, k])
  const desktopAvailable = api.isDesktop()

  async function run() {
    if (!sel || busy) return
    setBusy(true)
    setSuite(null)
    setError(null)
    try {
      const res = await api.runMonteCarloSuite(sel.id, tests)
      setSuite(res)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Page title="Monte Carlo" icon={<Repeat size={16} />}
      actions={
        <Button variant="primary" loading={busy} disabled={!desktopAvailable || !sel || tests.length === 0} onClick={run}>
          <Play size={14} aria-hidden /> Correr simulaciones
        </Button>
      }>
      <div className="grid gap-4 p-4 xl:grid-cols-[320px_1fr]">
        <div className="space-y-4">
          <div className="rounded-md border border-border bg-surface p-3">
            <h2 className="mb-2 text-sm font-semibold text-muted">Estrategia</h2>
            <select aria-label="Estrategia" className="h-8 w-full rounded-md border border-border-input bg-surface px-2 text-sm"
              value={sel?.id ?? ''} onChange={e => setSel(rows.find(r => r.id === +e.target.value) ?? null)}>
              {rows.map(r => <option key={r.id} value={r.id}>{r.name}</option>)}
            </select>
          </div>
          <div className="rounded-md border border-border bg-surface p-3">
            <h2 className="mb-2 text-sm font-semibold text-muted">Simulaciones ({tests.length}/{mcTests.length})</h2>
            <ul className="space-y-1.5">
              {mcTests.map(t => (
                <li key={t.key}>
                  <label className="flex items-center gap-2 text-sm">
                    <input type="checkbox" checked={tests.includes(t.key)}
                      onChange={() => toggle(t.key)} />{t.label}
                  </label>
                </li>
              ))}
            </ul>
            {tests.length === 0 && (
              <p className="mt-2 flex items-center gap-1 text-xs text-warning">
                <AlertTriangle size={11} aria-hidden /> Selecciona al menos una simulación
              </p>
            )}
          </div>
        </div>

        <div>
          <h2 className="mb-2 text-base font-semibold">Resultados</h2>
          {!desktopAvailable && (
            <p className="mb-3 text-sm text-warning" role="status">
              Monte Carlo requiere la aplicación de escritorio y el motor Rust. En el navegador no se generan resultados simulados.
            </p>
          )}
          {busy && (
            <p className="mb-3 text-sm text-muted" role="status" aria-live="polite">
              Calculando 100 iteraciones por simulación seleccionada. La aplicación sigue disponible mientras termina.
            </p>
          )}
          {error && (
            <p className="mb-3 text-sm text-danger" role="alert">
              No se pudieron ejecutar las simulaciones: {error}
            </p>
          )}
          {!suite ? (
            busy
              ? <TableSkeleton rows={5} height={44} />
              : <EmptyState title="Sin corrida" hint="Elige simulaciones y corre. PASS requiere al menos 75% de iteraciones rentables en pruebas de beneficio; en drawdown, el p95 debe quedar dentro del umbral indicado." />
          ) : (
            <table className="w-full min-w-[640px] text-sm">
              <thead>
                <tr className="bg-surface text-left text-xs text-muted">
                  <th className="px-3 py-2 font-medium">Simulación</th>
                  <th className="px-3 py-2 font-medium">Veredicto</th>
                  <th className="px-3 py-2 font-medium">% pasó</th>
                  <th className="px-3 py-2 font-medium">Métrica p5</th>
                  <th className="px-3 py-2 font-medium">Mediana</th>
                  <th className="px-3 py-2 font-medium">Métrica p95</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {suite.results.map(r => (
                  <tr key={r.test} className="hover:bg-surface-raised">
                    <td className="px-3 py-2">{mcTests.find(t => t.key === r.test)?.label ?? r.test}</td>
                    <td className="px-3 py-2"><Badge tone={r.passed ? 'pass' : 'fail'} /></td>
                    <td className="px-3 py-2 text-right font-mono">{(r.passRate * 100).toFixed(0)}%</td>
                    <td className="px-3 py-2 text-right font-mono">
                      {r.metric === 'maxDrawdown' ? `${fmtNum(r.percentiles.p5)}%` : fmtMoney(r.percentiles.p5)}
                    </td>
                    <td className="px-3 py-2 text-right font-mono">
                      {r.metric === 'maxDrawdown' ? `${fmtNum(r.percentiles.p50)}%` : fmtMoney(r.percentiles.p50)}
                    </td>
                    <td className="px-3 py-2 text-right font-mono">
                      {r.metric === 'maxDrawdown' ? `${fmtNum(r.percentiles.p95)}%` : fmtMoney(r.percentiles.p95)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          {suite && (
            <p className="mt-3 text-xs text-muted">
              Cada prueba usa {suite.results[0]?.trials ?? 0} iteraciones. PASS requiere al menos 75% de iteraciones con beneficio neto positivo; en drawdown, el p95 debe ser ≤ 1,3 × DD base + 5 puntos porcentuales. “% pasó” indica la fracción de iteraciones dentro de esos criterios. Un 100% describe esta muestra, no garantiza resultados futuros.
            </p>
          )}
        </div>
      </div>
    </Page>
  )
}

/* ───────────────────────── S12 · WFMatrix heatmap ──────────────── */

export function S12WfMatrix() {
  const [rows, setRows] = useState<StrategyRec[]>([])
  const [sel, setSel] = useState<StrategyRec | null>(null)
  const [busy, setBusy] = useState(false)
  const [matrix, setMatrix] = useState<WfMatrixResult | null>(null)

  useEffect(() => { api.listBank({}).then(rs => { setRows(rs); setSel(rs[0] ?? null) }) }, [])

  async function run() {
    if (!sel) return
    setBusy(true); setMatrix(null)
    const res = await api.runWfMatrix(sel.id, { a: 'PMA periodo', b: 'Umbral OOS', steps: 5 })
    setMatrix(res); setBusy(false)
  }

  return (
    <Page title="Matriz walk-forward" icon={<Columns3 size={16} />}
      actions={
        <Button variant="primary" loading={busy} disabled={!sel} onClick={run}>
          <Play size={14} aria-hidden /> Correr matriz
        </Button>
      }>
      <div className="p-4">
        <div className="mb-4 flex items-center gap-3">
          <select aria-label="Estrategia"
            className="h-8 max-w-xs rounded-md border border-border-input bg-surface px-2 text-sm"
            value={sel?.id ?? ''} onChange={e => setSel(rows.find(r => r.id === +e.target.value) ?? null)}>
            {rows.map(r => <option key={r.id} value={r.id}>{r.name}</option>)}
          </select>
          <span className="text-sm text-muted">
            La matriz reoptimiza cada combinación de parámetros: busca <b className="text-text">zonas estables</b>, no picos aislados.
          </span>
        </div>

        {!matrix
          ? (busy
              ? <TableSkeleton rows={6} height={40} />
              : <EmptyState title="Sin matriz" hint="Corre la matriz para ver el heatmap de WFE por combinación de parámetros." />)
          : (
            <Heatmap matrix={matrix} />
          )}
      </div>
    </Page>
  )
}

function Heatmap({ matrix }: { matrix: WfMatrixResult }) {
  const cellColor = (wfe: number) => {
    if (wfe >= 50) return `color-mix(in srgb, var(--color-success) ${Math.round(15 + wfe * 0.7)}%, var(--color-surface))`
    if (wfe >= 35) return `color-mix(in srgb, var(--color-warning) ${Math.round(20 + wfe * 0.5)}%, var(--color-surface))`
    return `color-mix(in srgb, var(--color-danger) ${Math.round(12 + wfe * 0.6)}%, var(--color-surface))`
  }
  return (
    <div className="overflow-auto qf-scroll">
      <table className="border-separate border-spacing-0.5 text-xs">
        <thead>
          <tr>
            <th className="px-2 py-1 font-medium text-muted" aria-label="filas / columnas">
              {matrix.paramA} ↓ · {matrix.paramB} →
            </th>
            {matrix.bValues.map(b => (
              <th key={b} className="px-2 py-1 font-mono font-medium text-muted">{b}</th>
            ))}
          </tr>
        </thead>
        <tbody>
          {matrix.aValues.map((a, i) => (
            <tr key={a}>
              <th className="px-2 py-1 text-right font-mono font-medium text-muted">{a}</th>
              {matrix.bValues.map((b, j) => {
                const cell = matrix.cells[i * matrix.bValues.length + j]
                return (
                  <td key={`${a}-${b}`}
                    title={`${matrix.paramA}=${a} · ${matrix.paramB}=${b} · WFE ${cell.wfe}`}
                    className="h-14 w-16 min-w-16 rounded-sm text-center font-mono text-xs text-text"
                    style={{ background: cellColor(cell.wfe) }}>
                    {cell.wfe.toFixed(0)}
                  </td>
                )
              })}
            </tr>
          ))}
        </tbody>
      </table>
      {/* ---- Nuevos mensajes de validación Block 1 item 1.4 ---- */}
      <div className="mt-3 flex flex-col gap-2 text-sm">
        {matrix.insufficientOos && (
          <div className="flex items-center gap-2 text-danger">
            <AlertTriangle size={14} aria-hidden />
            <span>poca data OOS: &lt;30 trades o &lt;1 a&ntilde;o: resultados no confiables</span>
          </div>
        )}
        {matrix.stopped && (
          <div className="flex items-center gap-2 text-warning">
            <AlertTriangle size={14} aria-hidden />
            <span>estrategia detenida por regla de parada: DD OOS &gt;80% del peak IS</span>
          </div>
        )}
        {!matrix.insufficientOos && !matrix.stopped && (
          <div className="flex items-center gap-2 text-success">
            <CheckCircle size={14} aria-hidden />
            <span>validación Block 1 pasada: muestra OOS suficiente y sin detener</span>
          </div>
        )}
      </div>
      <p className="mt-2 flex items-center gap-2 text-xs text-muted">
        <span aria-hidden className="h-3 w-8 rounded-sm" style={{ background: cellColor(70) }} /> estable
        <span aria-hidden className="h-3 w-8 rounded-sm" style={{ background: cellColor(40) }} /> débil
        <span aria-hidden className="h-3 w-8 rounded-sm" style={{ background: cellColor(10) }} /> falla
        — las celdas verdes contiguas indican una zona de parámetros estable.
      </p>
      <div role="table" aria-label="Descripción de la matriz" className="sr-only">
        Matriz de WFE: filas {matrix.paramA}, columnas {matrix.paramB}.
      </div>
    </div>
  )
}

/* ───────────────────────── S06 · Chart de operaciones ───────────── */

export function S06Chart() {
  const params = useParams()
  const strategyId = +(params.id ?? 1)
  const [series, setSeries] = useState<ChartSeries | null>(null)
  const [name, setName] = useState('')
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    api.getStrategy(strategyId).then(s => setName(s?.name ?? `#${strategyId}`))
    api.getStrategyChart(strategyId).then(setSeries)
      .catch(e => setError(e instanceof Error ? e.message : String(e)))
  }, [strategyId])

  return (
    <Page title={name ? `${name} — operaciones` : '...'} icon={<Columns3 size={16} />}>
      {!series && !error ? <TableSkeleton rows={5} height={300} /> : (
        <div className="p-4">
          <div className="rounded-md border border-border bg-surface p-3">
            {series
              ? <StrategyTradesChart series={series} />
              : <p className="text-sm text-muted" role="status">
                  No se ha podido dibujar el gráfico: {error}
                </p>}
          </div>
          <p className="mt-2 text-xs text-muted">
            El mismo gráfico está en la ficha de la estrategia, junto a sus
            métricas. Pulsa una flecha para ver por qué se ejecutó esa orden.
          </p>
        </div>
      )}
    </Page>
  )
}

/* ───────────────────────── S07 · Editor de estrategia ───────────── */

// Editor de la regla común (H5): dirección + 1..3 condiciones de entrada
// del catálogo + salida. Solo se ofrece lo que el motor ejecuta de verdad,
// y la cuarta condición se bloquea aquí y en el núcleo.

export function S07Editor() {
  const params = useParams()
  const strategyId = +(params.id ?? 1)
  const navigate = useNavigate()
  const [strategy, setStrategy] = useState<StrategyRec | null>(null)
  const [rule, setRule] = useState<RuleRec | null>(null)
  const [nueva, setNueva] = useState<string>('')
  const [busy, setBusy] = useState(false)
  const [guardado, setGuardado] = useState<SavedStrategy | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    api.getStrategy(strategyId).then(s => {
      if (!s) return
      setStrategy(s)
      const dir = s.direction ?? 'long'
      setRule(s.rule?.rule ?? reglaSeed(s.id, dir))
    })
  }, [strategyId])

  const catalogoDir = useMemo(
    () => (rule ? catalogo(rule.direction) : []),
    [rule?.direction],
  )
  const disponibles = catalogoDir.filter(
    e => !rule?.conditions.some(c =>
      (c.kind === 'pattern' ? `pattern:${c.pattern}` : c.kind) === e.key),
  )
  const enElMaximo = (rule?.conditions.length ?? 0) >= MAX_CONDICIONES
  const errorRegla = rule ? validarRegla(rule) : null

  function actualizar(next: RuleRec) {
    setRule(next)
    setGuardado(null)
    setError(null)
  }

  function anadir() {
    if (!rule || enElMaximo) return
    const entrada = disponibles.find(e => e.key === nueva) ?? disponibles[0]
    if (!entrada) return
    actualizar({ ...rule, conditions: [...rule.conditions, { ...entrada.condition }] })
    setNueva('')
  }

  function quitar(idx: number) {
    if (!rule || rule.conditions.length <= 1) return
    actualizar({ ...rule, conditions: rule.conditions.filter((_, i) => i !== idx) })
  }

  function cambiarParam(idx: number, field: string, value: number) {
    if (!rule || !Number.isFinite(value)) return
    actualizar({
      ...rule,
      conditions: rule.conditions.map((c, i) => (i === idx ? { ...c, [field]: value } : c)),
    })
  }

  function cambiarSalida(field: keyof RuleRec['exit'], value: number) {
    if (!rule || !Number.isFinite(value)) return
    actualizar({ ...rule, exit: { ...rule.exit, [field]: value } })
  }

  async function guardar() {
    if (!rule) return
    setBusy(true); setError(null); setGuardado(null)
    try {
      setGuardado(await api.saveStrategyRule(strategyId, rule))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  const antes = strategy?.lastRun?.metrics

  return (
    <Page
      title={strategy ? `Editar ${strategy.name}` : 'Editor de estrategia'}
      icon={<RefreshCw size={16} />}
      actions={
        <Button variant="primary" loading={busy}
          disabled={!strategy || !rule || busy || !!errorRegla}
          onClick={() => void guardar()}>
          Guardar y recalcular
        </Button>
      }
    >
      <div className="mx-auto max-w-3xl space-y-4 p-4">
        {!strategy || !rule ? <TableSkeleton rows={4} height={180} /> : (
          <>
            <section className="rounded-md border border-border bg-surface p-3">
              <h2 className="mb-1 text-sm font-semibold text-muted">
                Condiciones de entrada: {rule.conditions.length} de 3
              </h2>
              <p className="mb-3 text-xs text-muted">
                Estrategia de <b>{rule.direction === 'short' ? 'venta' : 'compra'}</b>. Se entra
                cuando todas las condiciones están activas y alguna da su señal en la vela
                cerrada. El máximo es 3: con más, la estrategia se ajusta demasiado al pasado
                y opera muy pocas veces. El catálogo es amplio (8 indicadores y 11 patrones de
                velas), pero cada estrategia combina como mucho 3 ideas.
              </p>
              <ul className="space-y-2">
                {rule.conditions.map((cond, idx) => {
                  const meta = metaDe(cond)
                  return (
                    <li key={`${cond.kind}-${idx}`}
                      className="rounded-md border border-border p-2">
                      <div className="flex items-start gap-2">
                        <span className="text-sm">
                          <span className="font-medium text-text">{etiquetaCondicion(cond)}</span>
                          {meta?.description && (
                            <span className="block text-xs text-muted">{meta.description}</span>
                          )}
                        </span>
                        <Button variant="ghost" size="sm" className="ml-auto"
                          disabled={rule.conditions.length <= 1}
                          aria-label={`Quitar ${etiquetaCondicion(cond)}`}
                          onClick={() => quitar(idx)}>
                          Quitar
                        </Button>
                      </div>
                      {(meta?.params.length ?? 0) > 0 && (
                        <div className="mt-2 grid gap-2 md:grid-cols-3">
                          {meta!.params.map(p => (
                            <label key={p.field} className="block text-xs text-muted">
                              <span className="mb-1 block">{p.label}</span>
                              <input
                                type="number"
                                min={p.min} max={p.max} step={p.step}
                                aria-label={`${etiquetaCondicion(cond)}: ${p.label}`}
                                value={Number(cond[p.field] ?? 0)}
                                onChange={e => cambiarParam(idx, p.field, Number(e.target.value))}
                                className="h-8 w-full rounded-md border border-border-input bg-surface px-2 font-mono text-sm text-text"
                              />
                            </label>
                          ))}
                        </div>
                      )}
                    </li>
                  )
                })}
              </ul>
              <div className="mt-3 flex flex-wrap items-center gap-2">
                <label className="text-xs text-muted" htmlFor="nueva-condicion">
                  Añadir condición
                </label>
                <select id="nueva-condicion"
                  className="h-8 rounded-md border border-border-input bg-surface px-2 text-sm"
                  value={nueva}
                  disabled={enElMaximo || disponibles.length === 0}
                  onChange={e => setNueva(e.target.value)}>
                  <option value="">Elige una condición…</option>
                  {disponibles.map(e => (
                    <option key={e.key} value={e.key}>{e.label}</option>
                  ))}
                </select>
                <Button variant="secondary" size="sm"
                  disabled={enElMaximo || disponibles.length === 0}
                  onClick={anadir}>
                  Añadir condición
                </Button>
              </div>
              {enElMaximo && (
                <p className="mt-2 text-xs text-warning" role="status">
                  Ya tienes 3 condiciones, el máximo. Para añadir otra, quita antes una de
                  las actuales: más condiciones no significa mejor estrategia, significa
                  más ajuste al pasado y menos operaciones.
                </p>
              )}
              {errorRegla && (
                <p className="mt-2 text-xs text-danger" role="alert">{errorRegla}</p>
              )}
            </section>

            <section className="rounded-md border border-border bg-surface p-3">
              <h2 className="mb-1 text-sm font-semibold text-muted">Salida (no cuenta en el máximo)</h2>
              <p className="mb-3 text-xs text-muted">
                Stop, objetivo y trailing se miden en veces el ATR (la volatilidad típica).
                Objetivo 0 = sin objetivo; trailing 0 = apagado.
              </p>
              <div className="grid gap-2 md:grid-cols-3">
                {([
                  ['slAtrMult', 'Stop (× ATR)'],
                  ['tpAtrMult', 'Objetivo (× ATR)'],
                  ['trailingAtrMult', 'Trailing (× ATR)'],
                ] as Array<[keyof RuleRec['exit'], string]>).map(([field, label]) => (
                  <label key={field} className="block text-xs text-muted">
                    <span className="mb-1 block">{label}</span>
                    <input
                      type="number" min={0} max={20} step={0.1}
                      aria-label={label}
                      value={rule.exit[field]}
                      onChange={e => cambiarSalida(field, Number(e.target.value))}
                      className="h-8 w-full rounded-md border border-border-input bg-surface px-2 font-mono text-sm text-text"
                    />
                  </label>
                ))}
              </div>
            </section>

            {error && (<div role="alert" className="rounded-md border border-danger/40 bg-danger/10 p-3 text-sm text-danger">{error}</div>)}
            {guardado && (
              <div role="status" className="rounded-md border border-success/40 bg-success/10 p-3 text-sm text-success">
                <p>
                  {guardado.preview
                    ? <><b>Vista previa</b>: en el navegador no se guarda la regla ni se ejecuta el motor Rust.</>
                    : <><b>Regla guardada y corrida recalculada</b> sobre tu dataset.</>}
                </p>
                <p className="mt-1 font-mono text-xs">
                  Beneficio neto {fmtMoney(guardado.metrics?.netProfit)} · PF {fmtNum(guardado.metrics?.profitFactor)} ·
                  Max DD {fmtNum(guardado.metrics?.maxDD, 1)} % · {guardado.nTrades} operaciones
                </p>
                {!guardado.preview && antes && (
                  <p className="mt-1 text-xs">
                    Antes: {fmtMoney(antes.netProfit)} · PF {fmtNum(antes.profitFactor)} ·
                    Max DD {fmtNum(antes.maxDD, 1)} % · {antes.nTrades} operaciones
                  </p>
                )}
              </div>
            )}

            <div className="flex gap-2">
              <Button variant="secondary" onClick={() => navigate(`/strategy/${strategyId}`)}>Volver a resultados</Button>
              {guardado && (<Button variant="ghost" onClick={() => navigate(`/strategy/${strategyId}`)}>Ver la estrategia actualizada</Button>)}
            </div>
          </>
        )}
      </div>
    </Page>
  )
}

function Section2({ title, children }: { title: string; children: React.ReactNode }) {
  return (<fieldset className="rounded-md border border-border bg-surface p-3"><legend className="px-1 text-sm font-semibold text-muted">{title}</legend><div className="space-y-2">{children}</div></fieldset>)
}

function Select({ v, opts, on }: { v: string; opts: string[]; on: (v: string) => void }) {
  return (<select aria-label="valor" className="h-8 rounded-md border border-border-input bg-surface px-2 text-sm" value={v} onChange={e => on(e.target.value)}>{opts.map(o => <option key={o} value={o}>{o}</option>)}</select>)
}