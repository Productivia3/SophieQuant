// phase4.tsx — pantallas de Fase 4: Perfil de optimización (S15), Resultados de
// Cartera (S19), Gestor de datos (S21), Ajustes (S23) y Laboratorio (S24).
import { useEffect, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import {
  Play, TrendingUp, Wallet, FileUp, FileDown, Activity, Boxes, Trash2,
} from 'lucide-react'
import { api } from '../lib/api'
import type {
  OptProfilePoint, OptProfileResult, PortfolioMcResult, PortfolioResults,
} from '../lib/api'
import type { DataFileRec, StrategyRec } from '../lib/types'
import { Page } from '../components/Page'
import { Button } from '../components/Button'
import { Badge } from '../components/Badge'
import { EmptyState } from '../components/EmptyState'
import { VerdictCard } from '../components/VerdictCard'
import type { ImportQuality, ImportTicksProgress, TickImportQuality } from '../lib/api'
import { HistoryPanel } from '../components/HistoryPanel'
import type { WeightingModel } from '../lib/api'
import { TableSkeleton } from '../components/TableSkeleton'
import { EquityChart } from '../components/EquityChart'
import { StatCard, StatRow } from '../components/StatCard'
import { fmtMoney, fmtNum } from '../lib/utils'
import { detectSymbolFromFileName } from '../lib/importDetect'

const selectCls = 'h-8 rounded-md border border-border-input bg-surface px-2 text-sm'

/* ───────────────────── S15 · Perfil de optimización ────────────────── */

/** Curva net vs valor del parámetro con banda de meseta estable (SVG propio). */
function ProfileChart({ res }: { res: OptProfileResult }) {
  const W = 900, H = 260, padL = 56, padB = 34, padT = 14
  const nets = res.points.map(p => p.netProfit)
  const min = Math.min(...nets), max = Math.max(...nets)
  const span = max - min || 1
  const x = (p: OptProfilePoint) => padL + (res.points.indexOf(p) / (res.points.length - 1)) * (W - padL - 16)
  const y = (v: number) => padT + (1 - (v - min) / span) * (H - padT - padB)

  const stablePts = res.points.filter(p => p.param >= res.stableFrom && p.param <= res.stableTo)
  const bandX0 = stablePts.length ? x(stablePts[0]) : padL
  const bandX1 = stablePts.length ? x(stablePts[stablePts.length - 1]) : padL

  const line = res.points.map(p => `${x(p).toFixed(1)},${y(p.netProfit).toFixed(1)}`).join('L')
  const area = `M${padL},${H - padB}L${line}L${W - 16},${H - padB}Z`

  return (
    <div className="overflow-x-auto qf-scroll rounded-md border border-border bg-surface p-3">
      <svg viewBox={`0 0 ${W} ${H}`} className="min-w-[560px]" role="img"
        aria-label={`Perfil de optimización: forma ${res.shape}, rango estable de ${res.stableFrom} a ${res.stableTo}, mejor valor ${res.bestParam}`}>
        {/* banda de meseta */}
        <rect x={bandX0} y={padT} width={Math.max(0, bandX1 - bandX0)}
          height={H - padT - padB} fill="var(--color-success)" opacity={0.08}
          aria-hidden />
        <line x1={bandX0} y1={padT} x2={bandX0} y2={H - padB}
          stroke="var(--color-success)" strokeDasharray="4 3" opacity={0.5} aria-hidden />
        <line x1={bandX1} y1={padT} x2={bandX1} y2={H - padB}
          stroke="var(--color-success)" strokeDasharray="4 3" opacity={0.5} aria-hidden />
        <text x={bandX0 + 6} y={padT + 16} fill="var(--color-success)" fontSize={12}
          aria-hidden>zona estable</text>
        {/* eje y */}
        <text x={6} y={padT + 12} fill="var(--color-text-muted)" fontSize={11} aria-hidden>
          {fmtMoney(max)}</text>
        <text x={6} y={H - padB} fill="var(--color-text-muted)" fontSize={11} aria-hidden>
          {fmtMoney(min)}</text>
        {/* playground */}
        <path d={area} fill="var(--color-accent)" opacity={0.1} aria-hidden />
        <path d={`M${line}`} fill="none" stroke="var(--color-accent)" strokeWidth={1.6}
          vectorEffect="non-scaling-stroke" aria-hidden />
        {res.points.map(p => (
          <circle key={p.param} cx={x(p)} cy={y(p.netProfit)} r={2.5}
            fill={p.param === res.bestParam ? 'var(--color-text)' : 'var(--color-accent)'}
            aria-hidden />
        ))}
        <text x={padL} y={H - 10} fill="var(--color-text-muted)" fontSize={11} aria-hidden>
          {res.points[0].param}</text>
        <text x={W - 40} y={H - 10} fill="var(--color-text-muted)" fontSize={11} aria-hidden>
          {res.points[res.points.length - 1].param}</text>
        <text x={W / 2 - 40} y={H - 10} fill="var(--color-text-muted)" fontSize={12} aria-hidden>
          {res.param} →</text>
      </svg>
    </div>
  )
}

const shapeTone = { meseta: 'pass', unimodal: 'running', puntual: 'fail' } as const
const shapeLabel = { meseta: 'MESETA', unimodal: 'UNIMODAL', puntual: 'PUNTUAL' } as const
const shapeHint = {
  meseta: 'Zona amplia de parámetros con buen resultado: robusta a la elección exacta.',
  unimodal: 'Un solo valle claro: correcta, pero el óptimo es más sensible.',
  puntual: 'Pico afilado: el resultado depende de acertar un valor de azar — frágil.',
}

export function S15OptProfile() {
  const [rows, setRows] = useState<StrategyRec[]>([])
  const [sel, setSel] = useState<StrategyRec | null>(null)
  const [busy, setBusy] = useState(false)
  const [res, setRes] = useState<OptProfileResult | null>(null)

  useEffect(() => { api.listBank({}).then(rs => { setRows(rs); setSel(rs[0] ?? null) }) }, [])

  async function run() {
    if (!sel) return
    setBusy(true); setRes(null)
    setRes(await api.runOptProfile(sel.id))
    setBusy(false)
  }

  return (
    <Page title="Perfil de optimización" icon={<TrendingUp size={16} />}
      actions={
        <Button variant="primary" loading={busy} disabled={!sel} onClick={run}>
          <Play size={14} aria-hidden /> Analizar perfil
        </Button>
      }>
      <div className="grid gap-4 p-4 xl:grid-cols-[320px_1fr]">
        <div className="rounded-md border border-border bg-surface p-3">
          <h2 className="mb-2 text-sm font-semibold text-muted">Estrategia</h2>
          <select aria-label="Estrategia para el perfil" className={`w-full ${selectCls}`}
            value={sel?.id ?? ''} onChange={e => setSel(rows.find(r => r.id === +e.target.value) ?? null)}>
            {rows.map(r => <option key={r.id} value={r.id}>{r.name}</option>)}
          </select>
          <p className="mt-3 text-xs text-muted">
            Perfil tipo Pardo: recorre un parámetro de punta a punta y mira el resultado.
            Lo que buscas no es el pico más alto — es una <b className="text-text">meseta</b>.
          </p>
          <Link to="/robustness" className="mt-3 inline-block text-sm text-accent hover:underline">
            ← volver a Robustez (SPP)
          </Link>
        </div>

        <div className="min-w-0 space-y-3">
          {!res ? (
            <EmptyState title="Sin perfil todavía"
              hint="Corre el análisis para ver la curva de resultado por valor del parámetro y su zona estable." />
          ) : (
            <>
              <div className="flex flex-wrap items-center gap-3">
                <Badge tone={shapeTone[res.shape]} label={shapeLabel[res.shape]} />
                <span className="text-sm text-muted">{shapeHint[res.shape]}</span>
              </div>
              <StatRow>
                <StatCard label="Mejor valor del parámetro" value={res.bestParam} />
                <StatCard label="Zona estable" value={`${res.stableFrom}–${res.stableTo}`} mono={false} />
                <StatCard label="Anchura de la meseta" value={res.stableTo - res.stableFrom} unit="pasos" />
              </StatRow>
              <ProfileChart res={res} />
            </>
          )}
        </div>
      </div>
    </Page>
  )
}

/* ───────────────────── S19 · Resultados de cartera ───────────────── */

export function S19PortfolioResults() {
  const [rows, setRows] = useState<StrategyRec[] | null>(null)
  const [selIds, setSelIds] = useState<number[]>([])
  const [busy, setBusy] = useState(false)
  const [res, setRes] = useState<PortfolioResults | null>(null)
  const [names, setNames] = useState<Record<number, string>>({})

  useEffect(() => {
    api.listBank({}).then(rs => {
      setRows(rs)
      const map: Record<number, string> = {}
      rs.forEach(r => { map[r.id] = r.name })
      setNames(map)
      setSelIds(rs.slice(0, 4).map(r => r.id))
    })
  }, [])

  async function run() {
    if (selIds.length < 2) return
    setBusy(true); setRes(null)
    // usa el modelo de la ultima corrida de cartera guardada, si la hay
    const hist = await api.listPortfolioRuns(10)
    const model = (hist.rows[0]?.model as WeightingModel | undefined) ?? 'equal_vol'
    setRes(await api.getPortfolioResults(selIds, model))
    setBusy(false)
  }

  const toggle = (id: number) =>
    setSelIds(p => p.includes(id) ? p.filter(x => x !== id) : [...p, id])

  return (
    <Page title="Cartera · resultados" icon={<Wallet size={16} />}
      actions={
        <> <Button variant="primary" loading={busy} disabled={selIds.length < 2} onClick={run}>
          <Play size={14} aria-hidden /> Re-analizar ({selIds.length})
        </Button>
          <Link to="/portfolio" style={{ display: 'contents' }} aria-label="Volver al composer">
            <Button variant="ghost">← Composer</Button>
          </Link>
        </>
      }>
      <div className="grid gap-4 p-4 xl:grid-cols-[320px_1fr]">
        <div className="rounded-md border border-border bg-surface p-3">
          <h2 className="mb-2 text-sm font-semibold text-muted">Miembros (2+)</h2>
          {!rows ? <TableSkeleton /> : (
            <ul className="max-h-96 divide-y divide-border overflow-auto qf-scroll text-sm"
              aria-label="Miembros de la cartera">
              {rows.map(r => (
                <li key={r.id}>
                  <label className="flex cursor-pointer items-center gap-2 px-2 py-1.5 hover:bg-surface-raised">
                    <input type="checkbox" aria-label={`Incluir ${r.name} en el análisis`}
                      checked={selIds.includes(r.id)} onChange={() => toggle(r.id)} />
                    <span className="flex-1 truncate">{r.name}</span>
                    <span className="font-mono text-xs text-muted">{fmtMoney(r.lastRun?.metrics?.netProfit)}</span>
                  </label>
                </li>
              ))}
            </ul>
          )}
        </div>

        <div className="min-w-0 space-y-4">
          {!res ? (
            <EmptyState title="Sin resultados de cartera"
              hint="Marca los miembros y re-analiza: versas la equity combinada, el aporte de cada uno y la correlación." />
          ) : (
            <>
              <StatRow>
                <StatCard label="Net combinado" value={res.totals.netProfit} unit="USD"
                  tone={res.totals.netProfit >= 0 ? 'pass' : 'fail'} />
                <StatCard label="Max DD de la cartera" value={res.totals.maxDD} unit="%" tone="fail" />
                <StatCard label="Sharpe combinado" value={res.totals.sharpe} />
                <StatCard label="Diversificación" value={`${Math.round(res.totals.diversification * 100)}`}
                  unit="% DD evitada" tone={res.totals.diversification >= 0.3 ? 'pass' : 'fail'} />
              </StatRow>

              <div>
                <h2 className="mb-2 text-base font-semibold">Equity combinada</h2>
                <div className="rounded-md border border-border bg-surface p-3">
                  <EquityChart series={res.combinedEquity} label="Equity combinada de la cartera" height={200} />
                </div>
              </div>

              <div>
                <h2 className="mb-2 text-base font-semibold">Aporte por miembro</h2>
                <div className="overflow-x-auto qf-scroll">
                  <table className="w-full min-w-[640px] text-sm">
                    <thead>
                      <tr className="bg-surface text-left text-xs text-muted">
                        <th className="px-3 py-2 font-medium">Estrategia</th>
                        <th className="px-3 py-2 font-medium">Peso</th>
                        <th className="px-3 py-2 font-medium">Net</th>
                        <th className="px-3 py-2 font-medium">Max DD</th>
                        <th className="px-3 py-2 font-medium">Correlación media</th>
                        <th className="px-3 py-2 font-medium">Veredicto</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-border">
                      {res.members.map(m => (
                        <tr key={m.strategyId} className="hover:bg-surface-raised">
                          <td className="px-3 py-2">
                            <Link className="text-accent hover:underline" to={`/strategy/${m.strategyId}`}>
                              {names[m.strategyId] ?? `#${m.strategyId}`}
                            </Link>
                          </td>
                          <td className="px-3 py-2 font-mono">{m.weight}%</td>
                          <td className={`px-3 py-2 font-mono ${m.netProfit >= 0 ? 'text-success' : 'text-danger'}`}>
                            {fmtMoney(m.netProfit)}
                          </td>
                          <td className="px-3 py-2 font-mono">{fmtNum(m.maxDD, 1)}%</td>
                          <td className={`px-3 py-2 font-mono ${m.correlation >= 0.75 ? 'text-danger' : ''}`}>
                            {fmtNum(m.correlation)}
                          </td>
                          <td className="px-3 py-2">
                            <Badge tone={m.verdict === 'pass' ? 'pass' : 'fail'}
                              label={m.verdict === 'pass' ? 'OK' : 'CORRELADA'} />
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            </>
          )}
        </div>
      </div>
    </Page>
  )
}

/* ───────────────────── S21 · Gestor de datos ────────────────────── */

export function S21DataManager() {
  const [files, setFiles] = useState<DataFileRec[] | null>(null)
  const [symbols, setSymbols] = useState<Record<number, string>>({})
  const [busy, setBusy] = useState(false)
  const [notice, setNotice] = useState<string | null>(null)
  const [fmtSel, setFmtSel] = useState<'csv' | 'qfd'>('csv')
  // Importación esperando elección de símbolo: solo cuando el nombre del
  // fichero no lo deja claro (Jesús, 2026-12-29). En el caso normal el
  // símbolo se detecta del nombre y no se pide nada.
  const [pendiente, setPendiente] = useState<{
    kind: 'barras' | 'ticks'
    ruta: string | null
    fileName: string
    sizeBytes: number
    candidate: string | null
    ambiguous: boolean
  } | null>(null)
  const [pendienteSymbol, setPendienteSymbol] = useState<number>(1)
  const [calidad, setCalidad] = useState<ImportQuality | null>(null)
  const [calidadTicks, setCalidadTicks] = useState<TickImportQuality | null>(null)
  const [destinos, setDestinos] = useState<Record<number, string[]>>({})
  const [tfResample, setTfResample] = useState<Record<number, string>>({})
  const fileRef = useRef<HTMLInputElement>(null)
  const [progresoTicks, setProgresoTicks] = useState<ImportTicksProgress | null>(null)
  const [inicioImport, setInicioImport] = useState<number | null>(null)
  const [segundosImport, setSegundosImport] = useState(0)
  const [confirmarBorrado, setConfirmarBorrado] = useState<number | null>(null)

  // reloj de la importación: aunque el progreso no llegue, se ve que vive
  useEffect(() => {
    if (inicioImport == null) return
    const iv = setInterval(
      () => setSegundosImport(Math.floor((Date.now() - inicioImport) / 1000)), 500)
    return () => clearInterval(iv)
  }, [inicioImport])

  useEffect(() => {
    api.listDataFiles().then(async fs => {
      setFiles(fs)
      // que temporalidades admite cada dataset
      const pares = await Promise.all(
        fs.map(async f => [f.id, await api.listResampleTargets(f.timeframe)] as const))
      const mapa: Record<number, string[]> = {}
      for (const [id, ts] of pares) mapa[id] = ts
      setDestinos(mapa)
    })
    api.listSymbols().then(ss => {
      const map: Record<number, string> = {}
      ss.forEach(s => { map[s.id] = s.name })
      setSymbols(map)
    })
  }, [])

  const nombreFichero = (ruta: string) => ruta.split(/[\\/]/).pop() ?? ruta

  /** Símbolo detectado del nombre, o null si hay que preguntar. */
  function detectarSimbolo(fileName: string) {
    const det = detectSymbolFromFileName(fileName, Object.values(symbols))
    if (!det.symbol) return { det, id: null as number | null }
    const id = Number(Object.entries(symbols).find(([, n]) => n === det.symbol)?.[0])
    return { det, id: Number.isFinite(id) ? id : null }
  }

  async function hacerImportarBarras(ruta: string, symbolId: number) {
    const { dataset, calidad } = await api.importDatasetFileFromPath(ruta, symbolId)
    setFiles(prev => [...(prev ?? []), dataset])
    setCalidad(calidad)
    setCalidadTicks(null)
    setNotice(
      `Importado ${nombreFichero(ruta)} como ${symbols[symbolId] ?? ''}: ` +
      `${fmtNum(dataset.nBars, 0)} barras ${dataset.timeframe} ` +
      '(símbolo y temporalidad detectados del fichero).')
  }

  async function hacerImportarTicks(ruta: string, symbolId: number) {
    setInicioImport(Date.now()); setSegundosImport(0); setProgresoTicks(null)
    try {
      const { dataset, calidad } = await api.importTicksMt5FromPath(
        ruta, symbolId, p => setProgresoTicks(p))
      setFiles(prev => {
        const resto = (prev ?? []).filter(f => f.id !== dataset.id)
        return [...resto, dataset]
      })
      setCalidadTicks(calidad)
      setCalidad(null)
      setNotice(
        `Importados ${fmtNum(calidad.ticks, 0)} ticks de ${symbols[symbolId] ?? ''} ` +
        `desde ${nombreFichero(ruta)}: guardados localmente en tu ordenador.`)
    } finally {
      setInicioImport(null)
      setProgresoTicks(null)
    }
  }

  /** Importar barras: el símbolo se detecta del nombre; solo se pregunta si no está claro. */
  async function importar() {
    setBusy(true); setNotice(null); setPendiente(null)
    try {
      const ruta = await api.pickCsvFile()
      if (!ruta) {
        // sin ruta: en el navegador usamos el input de ficheros; en escritorio
        // significa que el usuario canceló el diálogo nativo.
        if (!api.isDesktop()) fileRef.current?.click()
        return
      }
      const { det, id } = detectarSimbolo(ruta)
      if (id == null) {
        setPendiente({
          kind: 'barras', ruta, fileName: nombreFichero(ruta), sizeBytes: 0,
          candidate: det.candidate, ambiguous: det.ambiguous,
        })
        return
      }
      await hacerImportarBarras(ruta, id)
    } catch (e) {
      setNotice(`No se pudo importar: ${e instanceof Error ? e.message : String(e)}`)
    } finally {
      setBusy(false)
    }
  }

  /**
   * Importar ticks de MT5: el símbolo se detecta del nombre. Solo en
   * escritorio: los ticks se guardan en el disco local (.sqt) y en el
   * navegador no se simula una importación que no ha ocurrido.
   */
  async function importarTicks() {
    setBusy(true); setNotice(null); setPendiente(null)
    try {
      if (!api.isDesktop()) {
        setNotice('No se pudo importar: importar ticks requiere la aplicación de escritorio, porque los datos se guardan en tu ordenador.')
        return
      }
      const ruta = await api.pickTickFile()
      if (!ruta) return
      const { det, id } = detectarSimbolo(ruta)
      if (id == null) {
        setPendiente({
          kind: 'ticks', ruta, fileName: nombreFichero(ruta), sizeBytes: 0,
          candidate: det.candidate, ambiguous: det.ambiguous,
        })
        return
      }
      await hacerImportarTicks(ruta, id)
    } catch (e) {
      setNotice(`No se pudo importar: ${e instanceof Error ? e.message : String(e)}`)
    } finally {
      setBusy(false)
    }
  }

  /** Confirma la importación pendiente con el símbolo elegido a mano. */
  async function confirmarPendiente() {
    if (!pendiente) return
    const p = pendiente
    setBusy(true); setNotice(null)
    try {
      if (p.ruta && p.kind === 'barras') await hacerImportarBarras(p.ruta, pendienteSymbol)
      else if (p.ruta) await hacerImportarTicks(p.ruta, pendienteSymbol)
      else {
        // navegador: datos de ejemplo con el símbolo elegido
        const df = await api.importDatasetFile(p.fileName, p.sizeBytes, pendienteSymbol)
        setFiles(prev => [...(prev ?? []), df])
        setNotice(`Importado ${p.fileName} como ${symbols[pendienteSymbol] ?? ''}: ${fmtNum(df.nBars, 0)} barras listas.`)
      }
      setPendiente(null)
    } catch (e) {
      setNotice(`No se pudo importar: ${e instanceof Error ? e.message : String(e)}`)
    } finally {
      setBusy(false)
    }
  }

  /** Elimina un dataset importado tras confirmación en la propia fila. */
  async function onEliminar(df: DataFileRec) {
    setBusy(true); setNotice(null)
    try {
      await api.deleteDataFile(df.id)
      setFiles(prev => (prev ?? []).filter(f => f.id !== df.id))
      setConfirmarBorrado(null)
      setNotice(
        `Eliminados los datos ${symName(df.symbolId)} ${df.timeframe} de SophieQuant. ` +
        'Tu fichero original no se ha tocado.')
    } catch (e) {
      setNotice(`No se pudo eliminar: ${e instanceof Error ? e.message : String(e)}`)
    } finally {
      setBusy(false)
    }
  }

  async function onImportFile(e: React.ChangeEvent<HTMLInputElement>) {
    const f = e.target.files?.[0]
    e.target.value = ''   // permite reimportar el mismo fichero
    if (!f) return
    setNotice(null); setPendiente(null)
    const { det, id } = detectarSimbolo(f.name)
    if (id == null) {
      setPendiente({
        kind: 'barras', ruta: null, fileName: f.name, sizeBytes: f.size,
        candidate: det.candidate, ambiguous: det.ambiguous,
      })
      return
    }
    setBusy(true)
    try {
      const df = await api.importDatasetFile(f.name, f.size, id)
      setFiles(prev => [...(prev ?? []), df])
      setNotice(
        `Importado ${f.name} como ${symbols[id] ?? ''}: ` +
        `${fmtNum(df.nBars, 0)} barras listas (símbolo detectado del fichero).`)
    } finally {
      setBusy(false)
    }
  }

  async function onResample(id: number) {
    const tf = tfResample[id]
    if (!tf) return
    setBusy(true); setNotice(null)
    try {
      const df = await api.resampleDataset(id, tf)
      setFiles(prev => [...(prev ?? []), df])
      setNotice(`Resampleado a ${tf}: ${fmtNum(df.nBars, 0)} barras. Ya puedes usarlo para generar.`)
    } catch (e) {
      setNotice(`No se pudo resamplear: ${e instanceof Error ? e.message : String(e)}`)
    } finally {
      setBusy(false)
    }
  }

  async function onExport(df: DataFileRec) {
    setBusy(true); setNotice(null)
    try {
      const fileName = `${symName(df.symbolId)}_${df.timeframe}.${fmtSel}`
      const r = await api.exportDataset(df.id, fmtSel, fileName)
      setNotice(r
        ? `Exportado a ${r.filePath} (${fmtNum(r.bytes, 0)} bytes).`
        : 'Exportación cancelada; no se guardó ningún archivo.')
    } catch (e) {
      setNotice(`No se pudo exportar: ${e instanceof Error ? e.message : String(e)}`)
    } finally {
      setBusy(false)
    }
  }

  const noticeIsError = notice?.startsWith('No se pudo') ?? false
  const symName = (id: number) => symbols[id] ?? `#${id}`
  const kindLabel: Record<DataFileRec['storageKind'], string> = {
    local_qfd: 'QFD local', imported_csv: 'CSV importado', dukascopy: 'Dukascopy', yahoo: 'Yahoo',
    mt5_ticks: 'Ticks MT5',
  }
  const esTicks = (df: DataFileRec) => df.storageKind === 'mt5_ticks' || df.timeframe === 'tick'
  /** Hora del servidor tal cual vino en el fichero, sin convertir de zona. */
  const fmtFechaServidor = (ms: number) =>
    new Date(ms).toISOString().slice(0, 19).replace('T', ' ')
  const fmtHueco = (ms: number) => {
    if (ms < 60_000) return `${fmtNum(ms / 1000, 1)} s`
    if (ms < 3_600_000) return `${fmtNum(ms / 60_000, 1)} min`
    if (ms < 86_400_000) return `${fmtNum(ms / 3_600_000, 1)} h`
    return `${fmtNum(ms / 86_400_000, 1)} días`
  }

  return (
    <Page title="Importar datos" icon={<FileUp size={16} />}
      actions={
        <>
          <Button variant="ghost" loading={busy} onClick={() => void importar()}>
            <FileUp size={14} aria-hidden /> Importar barras
          </Button>
          <Button variant="ghost" loading={busy} onClick={() => void importarTicks()}>
            <FileUp size={14} aria-hidden /> Importar ticks
          </Button>
        </>
      }>
      <input ref={fileRef} type="file" accept=".csv,text/csv" className="hidden"
        aria-label="Fichero CSV a importar" onChange={onImportFile} data-testid="qdm-file" />

      <p className="mx-4 mb-2 text-xs text-muted">
        El símbolo y la temporalidad se detectan del fichero; solo te pediremos
        elegir si el nombre no lo deja claro. Las horas de tus datos son hora
        del servidor de MT5, la misma que ves en MetaTrader.
      </p>

      {pendiente && (
        <section className="mx-4 mb-3 rounded-md border border-border bg-surface p-3"
          aria-label="Elegir símbolo de la importación">
          <p className="mb-2 text-sm">
            {pendiente.ambiguous
              ? <>El nombre <b className="text-text">{pendiente.fileName}</b> menciona
                  más de un símbolo, así que no lo importo a ciegas.</>
              : pendiente.candidate
                ? <>El nombre <b className="text-text">{pendiente.fileName}</b> parece
                    de <b className="text-text">{pendiente.candidate}</b>, pero ese
                    símbolo aún no existe en la app.</>
                : <>No he podido detectar el símbolo en el nombre{' '}
                    <b className="text-text">{pendiente.fileName}</b>.</>}
            {' '}Elige a qué símbolo pertenecen estos datos:
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <label className="text-xs text-muted" htmlFor="qdm-pend-sym">Símbolo</label>
            <select id="qdm-pend-sym" className={selectCls} value={pendienteSymbol}
              aria-label="Símbolo de estos datos"
              onChange={e => setPendienteSymbol(+e.target.value)}>
              {Object.entries(symbols).map(([id, name]) => (
                <option key={id} value={id}>{name}</option>
              ))}
            </select>
            <Button size="sm" variant="primary" loading={busy}
              onClick={() => void confirmarPendiente()}>
              Importar como {symbols[pendienteSymbol] ?? ''}
            </Button>
            <Button size="sm" variant="ghost" disabled={busy}
              onClick={() => setPendiente(null)}>
              Cancelar
            </Button>
          </div>
        </section>
      )}

      {notice && (
        <p className={`mx-4 mb-2 rounded-md border p-3 text-sm ${
          noticeIsError
            ? 'border-danger/40 bg-danger/10 text-danger'
            : 'border-success/40 bg-success/10 text-success'
        }`} role={noticeIsError ? 'alert' : 'status'}>{notice}</p>
      )}

      {inicioImport != null && (
        <section className="mx-4 mb-3 rounded-md border border-border bg-surface p-3"
          aria-label="Progreso de la importación de ticks">
          <div className="mb-2 flex flex-wrap items-center justify-between gap-2 text-sm">
            <span>
              Importando ticks…{' '}
              {progresoTicks
                ? <><b className="text-text">{fmtNum(progresoTicks.ticks, 0)}</b> ticks procesados
                    {' '}({fmtNum(progresoTicks.bytesRead / 1e6, 0)} de{' '}
                    {fmtNum(progresoTicks.bytesTotal / 1e6, 0)} MB)</>
                : 'leyendo el fichero'}
            </span>
            <span className="text-muted">
              {progresoTicks ? `${Math.round(progresoTicks.progress * 100)} % · ` : ''}
              {segundosImport} s
            </span>
          </div>
          <div className="h-2 overflow-hidden rounded-full bg-surface-raised"
            role="progressbar" aria-label="Progreso de la importación de ticks"
            aria-valuemin={0} aria-valuemax={100}
            aria-valuenow={progresoTicks ? Math.round(progresoTicks.progress * 100) : undefined}>
            <div className="h-full rounded-full bg-accent transition-[width]"
              style={{ width: `${progresoTicks ? Math.round(progresoTicks.progress * 100) : 2}%` }} />
          </div>
          <p className="mt-2 text-xs text-muted">
            Un año de ticks puede tardar minutos, sobre todo en modo desarrollo.
            Mientras el porcentaje avance, está trabajando, no colgado.
          </p>
        </section>
      )}

      {calidad && (
        <section className="mx-4 mb-3 rounded-md border border-border bg-surface p-3">
          <h2 className="mb-2 text-sm font-semibold text-muted">Calidad del fichero importado</h2>
          <div className="mb-2 flex flex-wrap gap-3 text-xs text-muted">
            <span><b className="text-text">{fmtNum(calidad.nBars, 0)}</b> barras</span>
            {calidad.timeframe && (
              <span>temporalidad detectada <b className="text-text">{calidad.timeframe}</b></span>
            )}
            <span><b className="text-text">{fmtNum(calidad.huecos, 0)}</b> intervalos sin barras estimados (mayor: {fmtNum(calidad.huecoMax, 0)})</span>
            <span><b className="text-text">{fmtNum(calidad.skipped, 0)}</b> filas descartadas</span>
            <span><b className="text-text">{fmtNum(calidad.sinVolumen, 0)}</b> sin volumen</span>
            <span><b className="text-text">{fmtNum(calidad.preciosIncoherentes, 0)}</b> precios incoherentes</span>
          </div>
          <ul className="list-inside list-disc text-xs text-muted">
            {calidad.avisos.map((a, i) => <li key={i}>{a}</li>)}
          </ul>
          {calidad.huecos > 0 && (
            <p className="mt-2 text-xs text-muted">
              La estimación no conoce las sesiones del símbolo y puede contar cierres de mercado. No confirma por sí sola que falten datos durante horas de negociación.
            </p>
          )}
          {calidad.skipped > 0 && (
            <p className="mt-2 text-xs text-muted">
              Desglose de filas descartadas: columnas insuficientes {fmtNum(calidad.skippedReasons.malformedColumns, 0)};
              fecha/hora inválida {fmtNum(calidad.skippedReasons.invalidTimestamp, 0)};
              apertura no numérica {fmtNum(calidad.skippedReasons.invalidOpen, 0)};
              máximo no numérico {fmtNum(calidad.skippedReasons.invalidHigh, 0)};
              mínimo no numérico {fmtNum(calidad.skippedReasons.invalidLow, 0)};
              cierre no numérico {fmtNum(calidad.skippedReasons.invalidClose, 0)};
              OHLC incoherente {fmtNum(calidad.skippedReasons.incoherentOhlc, 0)}.
            </p>
          )}
          <p className="mt-2 text-xs text-muted">
            Estos intervalos se estiman comparando timestamps y no tienen en cuenta
            horarios de negociación, cierres diarios, fines de semana o festivos.
            Por eso no equivalen necesariamente a datos perdidos durante mercado abierto.
            Revisa las fechas antes de concluir que faltan barras.
            El volumen cero se informa por separado y puede reducir la precisión del backtest.
          </p>
        </section>
      )}

      {calidadTicks && (
        <section className="mx-4 mb-3 rounded-md border border-border bg-surface p-3"
          aria-label="Calidad de los ticks importados">
          <h2 className="mb-2 text-sm font-semibold text-muted">Calidad de los ticks importados</h2>
          <div className="mb-2 flex flex-wrap gap-3 text-xs text-muted">
            <span><b className="text-text">{fmtNum(calidadTicks.ticks, 0)}</b> ticks</span>
            <span>del <b className="text-text">{fmtFechaServidor(calidadTicks.dateFromMs)}</b>
              {' '}al <b className="text-text">{fmtFechaServidor(calidadTicks.dateToMs)}</b> (hora del servidor)</span>
            <span>hueco mayor <b className="text-text">{fmtHueco(calidadTicks.huecoMaxMs)}</b></span>
            <span><b className="text-text">{fmtNum(calidadTicks.duplicadosExactos, 0)}</b> duplicados</span>
            <span><b className="text-text">{fmtNum(calidadTicks.desordenados, 0)}</b> desordenados</span>
            <span><b className="text-text">{fmtNum(calidadTicks.skipped, 0)}</b> filas descartadas</span>
            <span>spread mediano <b className="text-text">{fmtNum(calidadTicks.spreadMediano, 5)}</b></span>
            <span>spread máximo <b className="text-text">{fmtNum(calidadTicks.spreadMax, 5)}</b></span>
          </div>
          <ul className="list-inside list-disc text-xs text-muted">
            {calidadTicks.avisos.map((a, i) => <li key={i}>{a}</li>)}
          </ul>
          <p className="mt-2 text-xs text-muted">
            El fichero original no se ha tocado y los ticks quedan guardados en tu
            ordenador. El hueco mayor incluye cierres de mercado (fines de semana
            y festivos): no significa por sí solo que falten datos.
          </p>
        </section>
      )}

      <div className="p-4">
        <div className="mb-2 flex items-center justify-end gap-2">
          <label className="text-xs text-muted" htmlFor="qdm-fmt">Formato al exportar</label>
          <select id="qdm-fmt" className={selectCls} value={fmtSel}
            aria-label="Formato al exportar"
            onChange={e => setFmtSel(e.target.value as 'csv' | 'qfd')}>
            <option value="csv">csv</option>
            <option value="qfd">qfd</option>
          </select>
        </div>
        {!files ? <TableSkeleton /> : files.length === 0 ? (
          <EmptyState title="Sin datasets" hint="Importa un CSV o descarga histórico desde el módulo Datos." />
        ) : (
          <div className="overflow-x-auto qf-scroll">
            <table className="w-full min-w-[720px] text-sm">
              <thead>
                <tr className="bg-surface text-left text-xs text-muted">
                  <th className="px-3 py-2 font-medium">Símbolo</th>
                  <th className="px-3 py-2 font-medium">Temporalidad</th>
                  <th className="px-3 py-2 font-medium">Origen</th>
                  <th className="px-3 py-2 font-medium">Cantidad</th>
                  <th className="px-3 py-2 font-medium">Tamaño</th>
                  <th className="px-3 py-2 font-medium">Estado</th>
                  <th className="px-3 py-2 font-medium">Acciones</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {files.map(df => (
                  <tr key={df.id} className="hover:bg-surface-raised">
                    <td className="px-3 py-2">{symName(df.symbolId)}</td>
                    <td className="px-3 py-2 font-mono">{df.timeframe}</td>
                    <td className="px-3 py-2">{kindLabel[df.storageKind]}</td>
                    <td className="px-3 py-2 font-mono">
                      {esTicks(df)
                        ? `${fmtNum(df.nTicks ?? df.nBars, 0)} ticks`
                        : `${fmtNum(df.nBars, 0)} barras`}
                    </td>
                    <td className="px-3 py-2 font-mono">{fmtNum(df.compressedBytes / 1e6, 1)} MB</td>
                    <td className="px-3 py-2">
                      <Badge tone={df.status === 'ready' ? 'pass' : 'running'}
                        label={df.status === 'ready' ? 'LISTO' : '…'} />
                    </td>
                    <td className="px-3 py-2">
                      <div className="flex items-center gap-1">
                        {esTicks(df) && (
                          <span className="text-xs text-muted">guardados localmente</span>
                        )}
                        {!esTicks(df) && (destinos[df.id]?.length ?? 0) > 0 && (
                          <>
                            <select
                              className="h-7 rounded-md border border-border-input bg-surface px-1 font-mono text-xs"
                              aria-label={`Temporalidad destino para ${symName(df.symbolId)} ${df.timeframe}`}
                              value={tfResample[df.id] ?? ''}
                              onChange={e => setTfResample({ ...tfResample, [df.id]: e.target.value })}>
                              <option value="">a…</option>
                              {destinos[df.id].map(t => <option key={t} value={t}>{t}</option>)}
                            </select>
                            <Button size="sm" variant="ghost" loading={busy}
                              disabled={!tfResample[df.id]}
                              onClick={() => void onResample(df.id)}
                              aria-label={`Resamplear ${symName(df.symbolId)} ${df.timeframe}`}>
                              Resamplear
                            </Button>
                          </>
                        )}
                        {!esTicks(df) && (
                          <Button size="sm" variant="ghost" loading={busy}
                            onClick={() => void onExport(df)} aria-label={`Exportar ${symName(df.symbolId)} ${df.timeframe}`}>
                            <FileDown size={13} aria-hidden /> Exportar
                          </Button>
                        )}
                        {confirmarBorrado === df.id ? (
                          <span className="flex items-center gap-1">
                            <span className="text-xs text-danger">
                              ¿Eliminar estos datos de SophieQuant? Tu fichero original no se toca.
                            </span>
                            <Button size="sm" variant="danger" loading={busy}
                              onClick={() => void onEliminar(df)}
                              aria-label={`Confirmar eliminar ${symName(df.symbolId)} ${df.timeframe}`}>
                              Sí, eliminar
                            </Button>
                            <Button size="sm" variant="ghost" disabled={busy}
                              onClick={() => setConfirmarBorrado(null)}>
                              Cancelar
                            </Button>
                          </span>
                        ) : (
                          <Button size="sm" variant="ghost" disabled={busy}
                            onClick={() => setConfirmarBorrado(df.id)}
                            aria-label={`Eliminar ${symName(df.symbolId)} ${df.timeframe}`}>
                            <Trash2 size={13} aria-hidden /> Eliminar
                          </Button>
                        )}
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </Page>
  )
}

/* ───────────────────── S23 · Ajustes globales ────────────────────── */


/** Una fila editable de metadatos de mercado. */
function MetaFila({ sym, onGuardar }: {
  sym: {
    id: number; name: string
    pipSize: number; contractSize: number; commission: number
    swapLong: number; swapShort: number
    spreadAsia: number | null; spreadLondon: number | null; spreadNy: number | null
  }
  onGuardar: (m: {
    pipSize?: number; contractSize?: number; commission?: number
    swapLong?: number; swapShort?: number
    spreadAsia?: number | null; spreadLondon?: number | null; spreadNy?: number | null
  }) => void
}) {
  const [v, setV] = useState({
    pipSize: sym.pipSize,
    contractSize: sym.contractSize,
    commission: sym.commission,
    swapLong: sym.swapLong,
    swapShort: sym.swapShort,
    spreadAsia: sym.spreadAsia,
    spreadLondon: sym.spreadLondon,
    spreadNy: sym.spreadNy,
  })
  const num = 'h-7 w-20 rounded-md border border-border-input bg-surface px-1.5 font-mono text-xs'
  const campo = (clave: keyof typeof v, etiqueta: string) => (
    <input type="number" step="0.01" className={num} aria-label={`${etiqueta} de ${sym.name}`}
      value={v[clave] ?? ''}
      onChange={e => setV({ ...v, [clave]: e.target.value === '' ? null : +e.target.value })} />
  )
  return (
    <tr className="hover:bg-surface-raised">
      <td className="px-2 py-1 font-medium">{sym.name}</td>
      <td className="px-2 py-1">{campo('pipSize', 'Pip')}</td>
      <td className="px-2 py-1">{campo('contractSize', 'Contrato')}</td>
      <td className="px-2 py-1">{campo('commission', 'Comision')}</td>
      <td className="px-2 py-1">{campo('swapLong', 'Swap largo')}</td>
      <td className="px-2 py-1">{campo('swapShort', 'Swap corto')}</td>
      <td className="px-2 py-1">{campo('spreadAsia', 'Spread Asia')}</td>
      <td className="px-2 py-1">{campo('spreadLondon', 'Spread Londres')}</td>
      <td className="px-2 py-1">{campo('spreadNy', 'Spread Nueva York')}</td>
      <td className="px-2 py-1 text-right">
        <Button size="sm" variant="ghost"
          aria-label={`Guardar metadatos de ${sym.name}`}
          onClick={() => onGuardar(v as never)}>Guardar</Button>
      </td>
    </tr>
  )
}

export function S23Settings() {
  const [simbolos, setSimbolos] = useState<Awaited<ReturnType<typeof api.listSymbolMeta>>>([])
  const [metaMsg, setMetaMsg] = useState<string | null>(null)
  const [metaError, setMetaError] = useState<string | null>(null)

  useEffect(() => {
    api.listSymbolMeta().then(setSimbolos)
  }, [])

  async function guardarMeta(id: number, meta: Parameters<typeof api.updateSymbolMeta>[1]) {
    setMetaMsg(null)
    setMetaError(null)
    try {
      await api.updateSymbolMeta(id, meta)
      setMetaMsg('Metadatos del s\u00edmbolo guardados. A partir de ahora el motor los usa en los pr\u00f3ximos an\u00e1lisis.')
      setSimbolos(await api.listSymbolMeta())
    } catch (e) {
      setMetaError(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <Page title="Ajustes" icon={<Activity size={16} />}>
      <div className="mx-auto max-w-5xl space-y-4 p-4">
        <section className="rounded-md border border-border bg-surface p-3">
          <h2 className="mb-1 text-sm font-semibold text-muted">Metadatos de mercado por símbolo</h2>
          <p className="mb-3 text-xs text-muted">
            El motor usa estos valores, no los genéricos: el pip, el tamaño de contrato, la
            comisión, los swaps por noche y el spread de cada sesión (Asia / Londres / Nueva York).
            Los swaps del broker cambian cada semana: actualízalos.
          </p>
          {metaError && (
            <p className="mb-2 rounded-md border border-danger/40 bg-danger/10 p-2 text-xs text-danger" role="alert">
              No se pudieron guardar los metadatos: {metaError}
            </p>
          )}
          {metaMsg && (
            <p className="mb-2 rounded-md border border-border bg-surface-raised p-2 text-xs text-muted" role="status">
              {metaMsg}
            </p>
          )}
          {simbolos.length === 0 ? (
            <p className="text-xs text-muted">Sin s\u00edmbolos dados de alta.</p>
          ) : (
            <div className="overflow-x-auto qf-scroll">
              <table className="w-full min-w-[720px] text-sm">
                <thead>
                  <tr className="text-left text-xs text-muted">
                    <th className="px-2 py-1 font-medium">S\u00edmbolo</th>
                    <th className="px-2 py-1 font-medium">Pip</th>
                    <th className="px-2 py-1 font-medium">Contrato</th>
                    <th className="px-2 py-1 font-medium">Comisi\u00f3n</th>
                    <th className="px-2 py-1 font-medium">Swap largo</th>
                    <th className="px-2 py-1 font-medium">Swap corto</th>
                    <th className="px-2 py-1 font-medium">Spread Asia</th>
                    <th className="px-2 py-1 font-medium">Londres</th>
                    <th className="px-2 py-1 font-medium">N. York</th>
                    <th className="px-2 py-1" />
                  </tr>
                </thead>
                <tbody className="divide-y divide-border">
                  {simbolos.map(sym => (
                    <MetaFila key={sym.id} sym={sym} onGuardar={(m) => guardarMeta(sym.id, m)} />
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </section>
      </div>
    </Page>
  )
}

/* ───────────────────── S24 · Laboratorio ───────────────────────── */

type AnalyzerTab = 'resumen' | 'verdicts' | 'historial' | 'mc' | 'mm'

export function S24Analyzer() {
  const [rows, setRows] = useState<StrategyRec[] | null>(null)
  const [files, setFiles] = useState<string[]>([])
  const [tab, setTab] = useState<AnalyzerTab>('resumen')
  const [risk, setRisk] = useState(1.0)
  const [busy, setBusy] = useState(false)
  const [mc, setMc] = useState<PortfolioMcResult | null>(null)
  const fileRef = useRef<HTMLInputElement>(null)
  const [progresoTicks, setProgresoTicks] = useState<ImportTicksProgress | null>(null)
  const [inicioImport, setInicioImport] = useState<number | null>(null)
  const [segundosImport, setSegundosImport] = useState(0)
  const [confirmarBorrado, setConfirmarBorrado] = useState<number | null>(null)

  // reloj de la importación: aunque el progreso no llegue, se ve que vive
  useEffect(() => {
    if (inicioImport == null) return
    const iv = setInterval(
      () => setSegundosImport(Math.floor((Date.now() - inicioImport) / 1000)), 500)
    return () => clearInterval(iv)
  }, [inicioImport])

  useEffect(() => { api.listBank({}).then(setRows) }, [])

  async function onImport(e: React.ChangeEvent<HTMLInputElement>) {
    const got = Array.from(e.target.files ?? []).map(f => f.name)
    if (got.length) {
      setFiles(prev => [...prev, ...got])
      setTab('resumen')
    }
    e.target.value = ''
  }

  async function runMc() {
    const ids = (rows ?? []).slice(0, 8).map(r => r.id)
    if (!ids.length) return
    setBusy(true); setMc(null)
    setMc(await api.runPortfolioMc(ids))
    setBusy(false)
  }

  const loaded = rows && rows.length > 0
  const tabs: Array<{ key: AnalyzerTab; label: string }> = [
    { key: 'resumen', label: 'Resumen' },
    { key: 'verdicts', label: 'Veredictos' },
    { key: 'historial', label: 'Historial' },
    { key: 'mc', label: 'Monte Carlo de cartera' },
    { key: 'mm', label: 'Gestión de capital' },
  ]
  const winRate = rows?.length ? rows.reduce((a, r) => a + (r.lastRun?.metrics?.winRate ?? 0), 0) / rows.length : 0

  return (
    <Page title="Laboratorio" icon={<Boxes size={16} />}
      actions={
        <Button variant="ghost" onClick={() => fileRef.current?.click()}>
          <FileUp size={14} aria-hidden /> Importar resultados o CSV
        </Button>
      }>
      <input ref={fileRef} type="file" multiple className="hidden"
        aria-label="Ficheros de análisis a importar" onChange={onImport} data-testid="qa-file" />

      <div className="p-4">
        {!loaded || !rows?.length ? (
          <EmptyState title="Sin archivos de análisis"
            hint="Importa un archivo de resultados o usa el banco local: el panel analiza métricas, Monte Carlo de cartera y gestión de capital." />
        ) : (
          <div className="space-y-4">
            {/* tabs */}
            <div role="tablist" aria-label="Análisis" className="flex flex-wrap gap-2">
              {tabs.map(t => (
                <button key={t.key} role="tab" aria-selected={tab === t.key} type="button"
                  onClick={() => setTab(t.key)}
                  className={`rounded-md border px-3 py-1.5 text-sm ${
                    tab === t.key ? 'border-accent text-accent' : 'border-border text-muted hover:border-border-input'}`}>
                  {t.label}
                </button>
              ))}
            </div>

            {files.length > 0 && (
              <p className="text-xs text-muted" aria-label="Archivos importados">
                Archivos importados en esta sesión: {files.join(', ')}
              </p>
            )}

            {tab === 'resumen' && (
              <div className="space-y-3">
                <StatRow>
                  <StatCard label="Estrategias cargadas" value={rows.length} />
                  <StatCard label="Tasa de acierto media" value={winRate} unit="%" />
                  <StatCard label="Beneficio neto acumulado" value={rows.reduce((a, r) => a + (r.lastRun?.metrics?.netProfit ?? 0), 0)} unit="USD" />
                  <StatCard label="Con problemas detectados" value={rows.filter(r => r.problems.length).length} tone="fail" />
                </StatRow>
                <div className="overflow-x-auto qf-scroll">
                  <table className="w-full min-w-[640px] text-sm">
                    <thead>
                      <tr className="bg-surface text-left text-xs text-muted">
                        <th className="px-3 py-2 font-medium">Estrategia</th>
                        <th className="px-3 py-2 font-medium">Net</th>
                        <th className="px-3 py-2 font-medium">PF</th>
                        <th className="px-3 py-2 font-medium">Max DD</th>
                        <th className="px-3 py-2 font-medium">Problemas</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-border">
                      {rows.slice(0, 20).map(r => (
                        <tr key={r.id} className="hover:bg-surface-raised">
                          <td className="px-3 py-2">
                            <Link className="text-accent hover:underline" to={`/strategy/${r.id}`}>{r.name}</Link>
                          </td>
                          <td className={`px-3 py-2 font-mono ${(r.lastRun?.metrics?.netProfit ?? 0) >= 0 ? 'text-success' : 'text-danger'}`}>
                            {fmtMoney(r.lastRun?.metrics?.netProfit)}
                          </td>
                          <td className="px-3 py-2 font-mono">{fmtNum(r.lastRun?.metrics?.profitFactor)}</td>
                          <td className="px-3 py-2 font-mono">{fmtNum(r.lastRun?.metrics?.maxDD, 1)}%</td>
                          <td className="px-3 py-2 text-xs">{r.problems.length ? r.problems.join('; ') : '—'}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            )}

            {tab === 'verdicts' && (
              <VerdictCard
                strategyIds={(rows ?? []).map(r => r.id)}
                title="Veredictos de robustez por estrategia"
              />
            )}

            {tab === 'historial' && (
              <HistoryPanel allowFilter title="Historial de analisis" />
            )}

            {tab === 'mc' && (
              <div className="max-w-2xl space-y-3">
                <Button variant="primary" loading={busy} onClick={runMc}>
                  <Play size={14} aria-hidden /> Correr Monte Carlo de cartera
                </Button>
                {!mc ? (
                  <EmptyState title="Sin simulación"
                    hint="500 simulaciones de la cartera: percentiles de equity final y probabilidad de rotura." />
                ) : (
                  <>
                    <StatRow>
                      <StatCard label="Simulaciones" value={mc.trials} />
                      <StatCard label="Equity p95 (ilusionista)" value={mc.p95} unit="USD" />
                      <StatCard label="Equity mediana" value={mc.p50} unit="USD" />
                      <StatCard label="Equity p5 (conservador)" value={mc.p5} unit="USD" tone="fail" />
                      <StatCard label="Prob. de rotura" value={mc.ruinProb} unit="%" mono
                        tone={mc.ruinProb < 0.02 ? 'pass' : 'fail'} />
                    </StatRow>
                    <EquityChart series={[10_000, mc.p5, mc.p50, mc.p95]} height={140}
                      label="Curva indicativa de percentiles" />
                  </>
                )}
              </div>
            )}

            {tab === 'mm' && (
              <div className="max-w-2xl space-y-3">
                <label className="block text-xs text-muted" htmlFor="qa-risk">
                  Riesgo por operación: <span className="font-mono text-text">{fmtNum(risk, 1)}%</span>
                </label>
                <input id="qa-risk" type="range" min={0.2} max={5} step={0.1} value={risk}
                  onChange={e => setRisk(+e.target.value)} className="w-full" />
                <StatRow>
                  <StatCard label="Tasa de acierto media usada" value={winRate} unit="%" />
                  <StatCard label="Ganancia esperada / op" value={fmtNum(risk * (winRate / 100) * 1.6, 2)} unit="%" />
                  <StatCard label="DD esperado con este riesgo" value={fmtNum(risk * 14, 1)} unit="%"
                    tone={risk * 14 > 30 ? 'fail' : 'neutral'} />
                </StatRow>
                <p className="text-xs text-muted">
                  Simulación equiponderada orientativa (banco local). Con el puente Rust, el
                  mm usa la distribución real de trades de cada estrategia de la cartera.
                </p>
              </div>
            )}
          </div>
        )}
      </div>
    </Page>
  )
}
