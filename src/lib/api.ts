// Capa de datos — firmas idénticas a los Tauri commands de replica/architecture.md.
// Híbrido: cuando corre dentro de la app Tauri (window.__TAURI__), los commands
// reales de Rust responden; fuera (navegador), cae a la implementación fake con seed.
// Contrato en `src/lib/types.ts` y `replica/architecture.md`.

import type {
  BuildRec, BuildKind, DataFileRec, Metrics, Platform,
  Direction, StrategyRec, SymbolRec, TemplateRec, BacktestRunRec, WorkstepEvent, Timeframe,
  TickBacktestResult,
} from './types'
import {
  etiquetaCondicion, reglaSeed, resumenDesdeRegla, resumenRegla, validarRegla,
  type RuleRec,
} from './rule'

// ── seed ───────────────────────────────────────────────────────────

const now = Date.now()
const DAY = 86_400_000

const symbolsSeed: SymbolRec[] = [
  { id: 1, name: 'EURUSD', assetClass: 'forex', tickSize: 0.00001, pipSize: 0.0001, commission: 0 },
  { id: 2, name: 'GBPUSD', assetClass: 'forex', tickSize: 0.00001, pipSize: 0.0001, commission: 0 },
  { id: 3, name: 'USDJPY', assetClass: 'forex', tickSize: 0.001, pipSize: 0.01, commission: 0 },
  { id: 4, name: 'AAPL', assetClass: 'stock', exchange: 'NASDAQ', tickSize: 0.01, pipSize: 0.01, commission: 1 },
  { id: 5, name: 'ES', assetClass: 'future', exchange: 'CME', tickSize: 0.25, pipSize: 0.25, commission: 2.1 },
]

const dataFilesSeed: DataFileRec[] = [
  { id: 1, symbolId: 1, timeframe: 'tick', storageKind: 'mt5_ticks', compressedBytes: 172_000_000, nBars: 0, nTicks: 24_600_000, sourceName: 'EURUSD_ticks.csv', dateFrom: now - 5 * 365 * DAY, dateTo: now, status: 'ready', createdAt: now - 40 * DAY },
  { id: 2, symbolId: 1, timeframe: 'm1', storageKind: 'local_qfd', compressedBytes: 12_300_000, nBars: 1_890_000, dateFrom: now - 5 * 365 * DAY, dateTo: now, status: 'ready', createdAt: now - 39 * DAY },
  { id: 3, symbolId: 2, timeframe: 'm1', storageKind: 'dukascopy', compressedBytes: 9_900_000, nBars: 1_700_000, dateFrom: now - 3 * 365 * DAY, dateTo: now, status: 'ready', createdAt: now - 20 * DAY },
  { id: 4, symbolId: 2, timeframe: 'h1', storageKind: 'local_qfd', compressedBytes: 320_000, nBars: 26_000, dateFrom: now - 3 * 365 * DAY, dateTo: now, status: 'ready', createdAt: now - 20 * DAY },
]

// PRNG determinístico (mulberry32): dados estables entre recargas
function mulberry32(seed: number) {
  return function () {
    seed |= 0; seed = (seed + 0x6D2B79F5) | 0
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}
const rnd = mulberry32(20261020)

function synthStrategy(id: number, symbolId: number, tf: Timeframe): StrategyRec {
  const names = ['MA cross + RSI filter', 'BB reversion (fuzzy 60%)', 'Breakout ATR-stop',
    'Donchian trend, SLMR exit', 'Stoch divergence v2', 'MACD scalp H1', 'Channel pullback']
  const m = mkMetrics()
  return {
    id, name: `S${String(id).padStart(3, '0')} ${names[id % names.length]}`,
    createdAt: now - Math.floor(rnd() * 30) * DAY,
    symbolId, timeframe: tf, multiCharts: rnd() > 0.8 ? [{ symbolId: symbolId + 1, timeframe: 'h4' }] : [],
    templateId: null, origin: 'builder',
    // el seed mezcla compra y venta para que el banco enseñe ambas
    direction: id % 3 === 0 ? 'short' : 'long',
    // regla común coherente: 1..3 condiciones del catálogo según la id
    rule: resumenDesdeRegla(reglaSeed(id, id % 3 === 0 ? 'short' : 'long')),
    logic: { entry: 'placeholder', exit: 'placeholder', blocks: 3 + (id % 5) },
    params: { period: 10 + (id % 20), threshold: +(rnd() * 2).toFixed(2) },
    status: rnd() > 0.95 ? 'dirty' : 'active',
    problems: rnd() > 0.9 ? ['Pico de operativa en oct 2023'] : [],
    lastRun: {
      id, strategyId: id, dataFileId: tf === 'h1' ? 4 : 2, engineCfg: { spread: 1, slippage: 1 },
      buildId: 1, metrics: m, equity: equitySeries(m), status: 'done',
    },
  }
}

function mkMetrics(): Metrics {
  const pf = +(0.9 + rnd() * 1.6).toFixed(3)
  const nTrades = 40 + Math.floor(rnd() * 900)
  return {
    netProfit: +(rnd() * 40_000 - 5_000).toFixed(2),
    grossProfit: +(rnd() * 90_000).toFixed(2),
    profitFactor: pf,
    winRate: +(0.42 + rnd() * 0.4).toFixed(3),
    maxDD: +(rnd() * 25 + 2).toFixed(2),
    rdd: +(rnd() * 270 + 10).toFixed(1),
    sharpe: +(rnd() * 3.4 - 0.4).toFixed(2),
    sortino: +(rnd() * 4 - 0.2).toFixed(2),
    zScore: +(rnd() * 4 - 2).toFixed(2),
    rSquared: +rnd().toFixed(3),
    nTrades,
    totalCosts: +(nTrades * 3.2).toFixed(2),
    avgTrade: +(rnd() * 240 - 40).toFixed(2),
    wfe: +(rnd() * 100).toFixed(1),
  }
}

function equitySeries(m: Metrics): number[] {
  // random walk con drift según netProfit — solo para los gráficos fake
  const n = 500
  const out = [0]
  const drift = m.netProfit / n / 100
  for (let i = 1; i < n; i++) out.push(out[i - 1] + drift * 100 + (rnd() - 0.5) * 8)
  return out
}

const strategiesSeed: StrategyRec[] = Array.from({ length: 18 }, (_, i) =>
  synthStrategy(i + 1, i % 3 + 1, i % 2 ? 'h1' : 'm1'))

const templatesSeed: TemplateRec[] = [
  { id: 1, name: 'Base MA cross', source: 'built_in', logic: { kind: 'ma_cross' }, createdAt: now },
  { id: 2, name: 'Reversión osciladora', source: 'built_in', logic: { kind: 'osc_reversion' }, createdAt: now },
  { id: 3, name: 'Breakout con filtro de tendencia', source: 'built_in', logic: { kind: 'breakout_trend' }, createdAt: now },
]

// ── eventos de build (fake publisher) ──────────────────────────────

type BuildListener = (e: WorkstepEvent) => void
const listeners = new Set<BuildListener>()
export function onBuildEvent(fn: BuildListener): () => void {
  listeners.add(fn)
  let active = true
  let unlisten: (() => void) | undefined
  if (isTauri()) {
    void import('@tauri-apps/api/event')
      .then(({ listen }) => listen<{
        buildId: number
        level: 'info' | 'warn' | 'error'
        message: string
        progress: number
      }>('build-event', ({ payload }) => {
        emit({
          buildId: payload.buildId,
          level: payload.level,
          message: payload.message,
          progress: payload.progress,
          ts: Date.now(),
        })
      }))
      .then(stop => {
        if (active) unlisten = stop
        else stop()
      })
      .catch(error => {
        if (active) {
          emit({
            buildId: 0,
            level: 'error',
            message: `No se pudo conectar al registro del build: ${error instanceof Error ? error.message : String(error)}`,
            ts: Date.now(),
          })
        }
      })
  }
  return () => {
    active = false
    listeners.delete(fn)
    unlisten?.()
  }
}
function emit(e: WorkstepEvent) { listeners.forEach(l => l(e)) }

// ── implementación fake ────────────────────────────────────────────

const db = {
  symbols: symbolsSeed,
  dataFiles: dataFilesSeed,
  strategies: strategiesSeed,
  templates: templatesSeed,
  builds: [] as BuildRec[],
  runs: strategiesSeed.map(s => s.lastRun) as BacktestRunRec[],
  /** Historial de analisis (solo en el fake: en escritorio va en la base de datos). */
  analysisRuns: [] as AnalysisRun[],
  demoEvents: [] as DemoEventRec[],
}

const delay = (ms = 220) => new Promise(r => setTimeout(r, ms))

// ── puente Tauri: los datos fake solo se usan en el navegador de desarrollo ──
type TauriGlobal = {
  __TAURI__?: {
    core?: { invoke?: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T> }
  }
}
function isTauri(): boolean {
  return typeof window !== 'undefined' && typeof (window as unknown as TauriGlobal).__TAURI__ === 'object'
}
async function real<T>(cmd: string, args?: Record<string, unknown>): Promise<T | undefined> {
  if (!isTauri()) return undefined
  const inv = (window as unknown as TauriGlobal).__TAURI__?.core?.invoke
  if (!inv) throw new Error('La comunicación con el motor de SophieQuant no está disponible.')
  const result = await inv<T>(cmd, args)
  if (result == null) throw new Error(`El comando ${cmd} no devolvió ningún resultado.`)
  return result
}

async function realNullable<T>(cmd: string, args?: Record<string, unknown>): Promise<T | null | undefined> {
  if (!isTauri()) return undefined
  const inv = (window as unknown as TauriGlobal).__TAURI__?.core?.invoke
  if (!inv) throw new Error('La comunicación con el motor de SophieQuant no está disponible.')
  return await inv<T | null>(cmd, args)
}

async function realVoid(cmd: string, args?: Record<string, unknown>): Promise<boolean> {
  if (!isTauri()) return false
  const inv = (window as unknown as TauriGlobal).__TAURI__?.core?.invoke
  if (!inv) throw new Error('La comunicación con el motor de SophieQuant no está disponible.')
  await inv<void>(cmd, args)
  return true
}

async function realStrict<T>(cmd: string, args?: Record<string, unknown>): Promise<T | undefined> {
  if (!isTauri()) return undefined
  const inv = (window as unknown as TauriGlobal).__TAURI__?.core?.invoke
  if (!inv) throw new Error('La comunicación con el motor de SophieQuant no está disponible.')
  const result = await inv<T>(cmd, args)
  if (result == null) throw new Error(`El comando ${cmd} no devolvió ningún resultado.`)
  return result
}

// Normalización del shape de Rust → shape del front
function normBankRow(r: Record<string, unknown>): StrategyRec {
  // list_bank devuelve { lastRun: {...} }; get_strategy devuelve metrics/equity en la raiz
  const rawLast = r.lastRun
  const last = (rawLast ?? {
    equity: (r.equity as number[] | null | undefined) ?? null,
    oosFrac: (r.oosFrac as number | null | undefined) ?? null,
  }) as { equity?: number[] | null; status?: string; oosFrac?: number | null; metrics?: Metrics | null }
  const flatMetrics = {
    netProfit: r.netProfit,
    profitFactor: r.profitFactor,
    winRate: r.winRate,
    maxDD: r.maxDD,
    sharpe: r.sharpe,
    nTrades: r.nTrades,
  }
  const hasFlatMetrics = Object.values(flatMetrics).some(value => value != null)
  const nestedMetrics = r.metrics ?? last.metrics
  const m = (nestedMetrics ?? (hasFlatMetrics ? flatMetrics : null)) as Metrics | null
  const createdRaw = typeof r.createdAt === 'number' ? r.createdAt : 0
  return {
    id: r.id as number,
    name: r.name as string,
    // Rust guarda segundos (unixepoch); el seed del navegador, ms.
    createdAt: createdRaw > 0 && createdRaw < 1e12 ? createdRaw * 1000 : createdRaw,
    symbolId: 0,
    timeframe: (r.timeframe ?? 'm1') as Timeframe,
    multiCharts: [],
    templateId: null,
    direction: (r.direction === 'short' ? 'short' : 'long') as Direction,
    rule: (r.rule as StrategyRec['rule']) ?? undefined,
    origin: 'builder',
    logic: null,
    params: {},
    status: (r.status as StrategyRec['status']) ?? 'active',
    robustScore: (r.robustScore as number | null | undefined) ?? null,
    problems: [],
    lastRun: {
      id: r.id as number, strategyId: r.id as number, dataFileId: 0,
      engineCfg: {}, buildId: null,
      metrics: m,
      equity: last.equity ?? null,
      oosFrac: last.oosFrac ?? null,
      dataset: (last as { dataset?: StrategyRec['lastRun'] extends { dataset?: infer D } ? D : never }).dataset ?? null,
      status: (last.status as 'done') ?? 'done',
    },
    symbol: r.symbol as string | undefined,
  }
}

export const api = {
  // data manager
  async listSymbols(): Promise<SymbolRec[]> {
    const r = await real<SymbolRec[]>('list_symbols')
    return r ?? db.symbols
  },
  async listDataFiles(): Promise<DataFileRec[]> {
    const r = await real<DataFileRec[]>('list_data_files')
    return r ?? [...db.dataFiles]
  },

  // templates
  async listTemplates(): Promise<TemplateRec[]> {
    const r = await real<TemplateRec[]>('list_templates')
    return r ?? db.templates
  },

  // builds
  async startBuild(cfg: {
    kind: BuildKind
    symbolId: number
    timeframe: Timeframe
    nTarget: number
    templateId?: number
    filters?: MetricFilter[]
    minTrades?: number
    porRobustez?: boolean
    monteCarlo?: boolean
    nIterations?: number
    seed?: number
    coberturaMatriz?: boolean
  }): Promise<number> {
    const r = await real<number>('start_build', {
      config: {
        kind: cfg.kind,
        symbolId: cfg.symbolId,
        timeframe: cfg.timeframe,
        templateId: cfg.templateId ?? 1,
        nTarget: cfg.nTarget,
        filters: cfg.filters ?? [
          { metric: 'profitFactor', op: '>=', value: 1.15 },
          { metric: 'maxDD', op: '<=', value: 35 },
        ],
        minTrades: cfg.minTrades ?? 20,
        porRobustez: cfg.porRobustez ?? true,
        monteCarlo: cfg.monteCarlo ?? true,
        nIterations: cfg.nIterations ?? 4000,
        seed: cfg.seed ?? 1000,
        coberturaMatriz: cfg.coberturaMatriz ?? true,
      },
    })
    if (r != null) return r
    await delay(120)
    const id = db.builds.length + 1
    const b: BuildRec = { id, kind: cfg.kind, config: cfg as unknown as Record<string, unknown>, status: 'running', nPassed: 0, nTotal: cfg.nTarget, startedAt: Date.now(), finishedAt: null, parentBuildId: null }
    db.builds.push(b)
    // simulación: emite progreso y crea "estrategias" poco a poco
    ;(async () => {
      try {
        for (let i = 0; i < cfg.nTarget * 40; i++) {
          if (b.status !== 'running') break
          if (i % 10 === 0) {
            emit({ buildId: id, level: 'info', ts: Date.now(), message: `iteración ${i} — pasadas ${b.nPassed}/${cfg.nTarget}`, progress: i / (cfg.nTarget * 40) })
          }
          if (rnd() > 0.985 && b.nPassed < cfg.nTarget) {
            b.nPassed++
            const s = synthStrategy(db.strategies.length + 1, cfg.symbolId, cfg.timeframe)
            db.strategies.push(s)
            emit({ buildId: id, level: 'info', ts: Date.now(), message: `PASSED #${b.nPassed}: ${s.name} (PF ${s.lastRun?.metrics?.profitFactor})` })
          }
        }
        b.status = b.nPassed >= cfg.nTarget ? 'done' : 'done'
        b.finishedAt = Date.now()
        const diagnostico = `Diagnóstico: semilla ${cfg.seed ?? 1000}; en el navegador esto es una simulación con datos de ejemplo. En la aplicación de escritorio se muestra cuántas candidatas se probaron, cuántas pasaron los filtros, cuántas quedaron guardadas y qué bloqueó a las demás.`
        b.resultSummary = b.nPassed >= cfg.nTarget
          ? `${diagnostico}\nObjetivo alcanzado: ${b.nPassed}/${cfg.nTarget} estrategias.`
          : `${diagnostico}\nNo se alcanzó el objetivo de ${cfg.nTarget} estrategias: solo ${b.nPassed} superaron todos los criterios.`
        emit({ buildId: id, level: 'info', ts: Date.now(), message: `build completado — ${b.nPassed} estrategias pasaron los filtros`, progress: 1 })
      } catch (err) {
        b.status = 'error'
        emit({ buildId: id, level: 'error', ts: Date.now(), message: String(err) })
      }
    })()
    return id
  },
  async pauseBuild(id: number): Promise<void> { if (await realVoid('pause_build', { id })) return; const b = db.builds.find(x => x.id === id); if (b) b.status = 'paused'; await delay(60) },
  async resumeBuild(id: number): Promise<void> { if (await realVoid('resume_build', { id })) return; const b = db.builds.find(x => x.id === id); if (b) { b.status = 'running'; await delay(60); } },
  async cancelBuild(id: number): Promise<void> { if (await realVoid('cancel_build')) return; const b = db.builds.find(x => x.id === id); if (b) { b.status = 'cancelled'; b.finishedAt = Date.now(); await delay(60) } },
  async listBuilds(): Promise<BuildRec[]> {
    const r = await real<BuildRec[]>('list_builds')
    return r ?? [...db.builds].reverse()
  },

  // bank
  async listBank(filter: { symbolId?: number }): Promise<StrategyRec[]> {
    const r = await real<StrategyRec[]>('list_bank')
    if (r) {
      const rows = r.map(x => normBankRow(x as unknown as Record<string, unknown>))
      return rows.filter(s => !filter?.symbolId || s.symbolId === filter.symbolId)
    }
    await delay(120)
    return db.strategies
      .filter(s => !filter?.symbolId || s.symbolId === filter.symbolId)
      .sort((a, b) => (b.lastRun?.metrics?.netProfit ?? -1e9) - (a.lastRun?.metrics?.netProfit ?? -1e9))
  },
  async getStrategy(id: number): Promise<StrategyRec | null> {
    const r = await realNullable<Record<string, unknown>>('get_strategy', { id })
    if (r) return normBankRow(r)
    if (isTauri()) return null
    await delay(90)
    return db.strategies.find(s => s.id === id) ?? null
  },
  /**
   * Elimina una estrategia del Banco con sus corridas, veredictos e
   * historial. En escritorio manda el motor (transacción en SQLite); en el
   * navegador solo quita la de ejemplo. No toca datos importados ni ningún
   * .mq5 ya guardado fuera.
   */
  async deleteStrategy(id: number): Promise<void> {
    const r = await real<{ id: number }>('delete_strategy', { strategyId: id })
    if (r) return
    if (isTauri()) throw new Error('El motor no confirmó la eliminación de la estrategia.')
    const i = db.strategies.findIndex(s => s.id === id)
    if (i < 0) throw new Error('Esa estrategia ya no existe en el Banco.')
    db.strategies.splice(i, 1)
    db.runs = db.runs.filter(run => run?.strategyId !== id)
  },

  /**
   * Elimina varias estrategias del Banco de una vez. En escritorio el
   * motor lo hace en una sola transacción (todas o ninguna); en el
   * navegador solo quita las de ejemplo. No toca datos importados.
   */
  async deleteStrategies(ids: number[]): Promise<number> {
    const unicos = [...new Set(ids)]
    if (!unicos.length) throw new Error('No hay ninguna estrategia seleccionada para eliminar.')
    const r = await real<{ eliminadas: number }>('delete_strategies', { strategyIds: unicos })
    if (r) return r.eliminadas
    if (isTauri()) throw new Error('El motor no confirmó la eliminación de las estrategias.')
    for (const id of unicos) {
      if (!db.strategies.some(s => s.id === id)) {
        throw new Error('No se ha eliminado ninguna: una de las seleccionadas ya no existe en el Banco.')
      }
    }
    db.strategies = db.strategies.filter(s => !unicos.includes(s.id))
    db.runs = db.runs.filter(run => !unicos.includes(run?.strategyId))
    return unicos.length
  },

  // ── Seguimiento demo automático desde MT5 (H8) ─────────────────────
  // El EA escribe solo MQL5/Files/SophieQuant/demo_<magic>.csv; aquí se
  // importa ese fichero. Nada de registro manual ni datos de cuenta.
  async pickDemoLogFile(): Promise<string | null> {
    if (!isTauri()) return null
    const { open } = await import('@tauri-apps/plugin-dialog')
    const res = await open({
      multiple: false,
      directory: false,
      filters: [{ name: 'Registro demo de SophieQuant (CSV)', extensions: ['csv', 'txt'] }],
    })
    return typeof res === 'string' ? res : null
  },
  async importDemoLogFromPath(path: string): Promise<DemoImportResult> {
    const r = await realStrict<DemoImportResult>('import_demo_log', { path })
    if (!r) throw new Error('La importación del registro demo requiere la aplicación de escritorio.')
    return r
  },
  /** Navegador: mismo formato y mismo resumen, en memoria. */
  async importDemoLogText(texto: string): Promise<DemoImportResult> {
    if (isTauri()) throw new Error('En escritorio elige el fichero con el selector.')
    const { eventos, descartadas } = parseDemoLogText(texto)
    let nuevos = 0
    for (const e of eventos) {
      const clave = `${e.magic}|${e.dealTicket}|${e.evento}|${e.epoch}|${e.comentario}`
      if (!db.demoEvents.some(x =>
        `${x.magic}|${x.dealTicket}|${x.evento}|${x.epoch}|${x.comentario}` === clave)) {
        db.demoEvents.push(e)
        nuevos += 1
      }
    }
    return {
      nuevos,
      repetidos: eventos.length - nuevos,
      descartadas,
      resumen: demoSummaryFromEvents(db.demoEvents),
    }
  },
  async listDemoSummary(): Promise<DemoSummaryRow[]> {
    const r = await real<DemoSummaryRow[]>('list_demo_summary')
    if (r) return r
    if (isTauri()) throw new Error('El motor no devolvió el seguimiento demo.')
    return demoSummaryFromEvents(db.demoEvents)
  },

  // robustez
  async runMonteCarlo(strategyId: number, cfg: Record<string, unknown> = {}): Promise<Verdict2> {
    void cfg
    const suite = await real<McSuiteResult>('run_mc_suite', { strategyId, tests: ['shuffle'] })
    if (!suite?.results?.[0]) throw new Error('Monte Carlo solo está disponible con el motor real de escritorio.')
    return {
      testType: 'monte_carlo',
      verdict: suite.results[0].passed ? 'pass' : 'fail',
      details: { trials: suite.results[0].trials, passed: suite.results[0].passRate },
    }
  },

  // Monte Carlo multi-test; requiere el motor Rust de escritorio.
  async runMonteCarloSuite(strategyId: number, tests: string[]): Promise<McSuiteResult> {
    const r = await real<McSuiteResult>('run_mc_suite', { strategyId, tests })
    if (!r) {
      throw new Error('Monte Carlo solo está disponible con el motor real de escritorio. No se muestran resultados simulados.')
    }
    if (!Array.isArray(r.results)) {
      throw new Error('El motor devolvió un resultado de Monte Carlo con un formato no válido.')
    }
    return r
  },

  // WFMatrix (fake): heat map de combos (paramA × paramB) con clusters estables
  async runWfMatrix(strategyId: number, opts: { a: string; b: string; steps: number }): Promise<WfMatrixResult> {
    const r = await real<WfMatrixResult>('run_wfm', { strategyId, a: opts.a, b: opts.b, steps: opts.steps })
    if (r) return r
    await delay(700)
    const N = Math.max(3, Math.min(9, opts.steps))
    const aValues = Array.from({ length: N }, (_, i) => 5 + i * 5)   // p.ej. periodo 5..45
    const bValues = Array.from({ length: N }, (_, i) => +(0.5 + i * 0.25).toFixed(2)) // umbral
    const cells: WfMatrixResult['cells'] = []
    for (let i = 0; i < N; i++) {
      for (let j = 0; j < N; j++) {
        const stableZone = i >= 1 && i <= 4 && j >= 2 && j <= 4 // zona "estable" fake
        const wfe = stableZone ? 45 + rnd() * 30 : rnd() * 45
        cells.push({
          a: aValues[i], b: bValues[j],
          wfe: +wfe.toFixed(1),
          verdict: wfe >= 50 ? 'pass' : wfe >= 35 ? 'warn' : 'fail',
        })
      }
    }
    return {
      strategyId, paramA: opts.a, paramB: opts.b, aValues, bValues, cells,
      // El fake no puede acreditar suficiente histórico para emitir un veredicto positivo.
      insufficientOos: true,
      oosTradesApprox: 0,
      oosYearsApprox: 0,
      stopped: false,
    }
  },

  // candles + trades (fake, determinista por estrategia). Misma forma que
  // el motor real: indicadores de la regla, patrones y explicación.
  async getStrategyChart(strategyId: number): Promise<ChartSeries> {
    const fetched = await real<ChartSeries>('get_strategy_chart', { strategyId })
    if (fetched) return fetched
    await delay(200)
    const r = mulberry32(1000 + strategyId)
    const estrategia = db.strategies.find(s => s.id === strategyId)
    const dir = estrategia?.direction ?? 'long'
    const rule = estrategia?.rule?.rule ?? reglaSeed(strategyId, dir)
    const t0 = Math.floor((now - 180 * DAY) / 1000)
    const candles: ChartSeries['candles'] = []
    let price = 1.0850
    for (let i = 0; i < 180; i++) {
      const o = price
      const drift = (r() - 0.47) * 0.0012
      const c = o + drift
      const hi = Math.max(o, c) + r() * 0.0008
      const lo = Math.min(o, c) - r() * 0.0008
      candles.push({ t: t0 + i * 86_400, tEnd: t0 + i * 86_400, o, h: hi, l: lo, c })
      price = c
    }
    const closes = candles.map(c => c.c)
    const sma = (period: number) => closes.map((_, i) => {
      if (i < period - 1) return null
      const trozo = closes.slice(i - period + 1, i + 1)
      return trozo.reduce((a, b) => a + b, 0) / period
    })
    const ema = (period: number) => {
      const k = 2 / (period + 1)
      let avg: number | null = null
      return closes.map((c, i) => {
        if (i < period - 1) return null
        if (avg == null) avg = closes.slice(0, period).reduce((a, b) => a + b, 0) / period
        else avg = c * k + avg * (1 - k)
        return avg
      })
    }
    const overlays: NonNullable<ChartSeries['overlays']> = []
    for (const cond of rule.conditions) {
      if (cond.kind === 'ma_cross') {
        overlays.push({ key: `ema${cond.fast}`, label: `EMA ${cond.fast}`, points: ema(Number(cond.fast)) })
        overlays.push({ key: `sma${cond.slow}`, label: `SMA ${cond.slow}`, points: sma(Number(cond.slow)) })
      } else if (cond.kind === 'price_vs_ema') {
        overlays.push({ key: `ema${cond.period}`, label: `EMA ${cond.period}`, points: ema(Number(cond.period)) })
      } else if (cond.kind === 'price_vs_sma') {
        overlays.push({ key: `sma${cond.period}`, label: `SMA ${cond.period}`, points: sma(Number(cond.period)) })
      }
    }
    const dirTrade = dir === 'short' ? 'sell' as const : 'buy' as const
    const trades: ChartSeries['trades'] = []
    let n = 0
    for (let i = 60; i < 168; i += 14 + Math.floor(r() * 12)) {
      const exitIdx = Math.min(i + 8, 179)
      const entry = candles[i].c
      const exit = candles[exitIdx].c
      const signo = dirTrade === 'buy' ? 1 : -1
      const patrones = rule.conditions
        .filter(c => c.kind === 'pattern')
        .map(c => ({ name: etiquetaCondicion(c), idx: i - 1 }))
      trades.push({
        id: n++, idx: i, entryIdx: i, exitIdx, signalIdx: i - 1,
        dir: dirTrade, entry, exit,
        openTime: candles[i].t, closeTime: candles[exitIdx].t,
        signalTime: candles[i - 1].t,
        profit: Math.round(signo * (exit - entry) * 10_000 * 100) / 100,
        stopLoss: entry - signo * 0.004, takeProfit: entry + signo * 0.006,
        exitReason: 'objetivo alcanzado', atr: 0.002,
        exitManagement: rule.exit,
        patterns: patrones,
        explanation: rule.conditions.map((cond, ci) => ({
          label: etiquetaCondicion(cond),
          detail: cond.kind === 'pattern'
            ? `${etiquetaCondicion(cond)} en la vela de señal`
            : cond.kind === 'price_vs_ema' || cond.kind === 'price_vs_sma'
              ? `precio ${candles[i - 1].c.toFixed(5).replace('.', ',')} frente a su media (ejemplo del navegador)`
              : `valor en la vela de señal dentro de lo que pide la condición (ejemplo del navegador)`,
          active: true,
          trigger: ci === rule.conditions.length - 1,
        })),
        explanationNote: null,
      })
    }
    return {
      candles, trades, overlays,
      oosFrom: 0.5,
      oosLabel: 'Validación + holdout (último 50 %: no se usó para elegir parámetros)',
      nBars: candles.length, bucketBars: 1,
      dateFrom: candles[0].t, dateTo: candles[candles.length - 1].t,
    }
  },

  // ── Fase 3: retest · improver · optimizer · SPP · portfolio · projects (fake) ──

  async runRetest(
    strategyIds: number[], symbolIds: number[], timeframe: Timeframe, periodos = 1,
  ): Promise<RetestResult> {
    const r = await real<RetestResult>('run_retest', { strategyIds, symbolIds, timeframe, periodos })
    if (r) return r
    await delay(900)
    // fake: cada mercado se comporta de forma distinta (a veces sin datos)
    return {
      timeframe,
      mercados: symbolIds.map(id => ({
        symbolId: id,
        simbolo: db.symbols.find(s => s.id === id)?.name ?? `#${id}`,
        // misma regla que el panel: hay dataset de ese simbolo en esa temporalidad
        conDatos: db.dataFiles.some(d =>
          d.symbolId === id && d.timeframe === timeframe && d.status === 'ready'),
      })),
      rows: strategyIds.map(id => {
        const base = db.strategies.find(s => s.id === id)?.lastRun?.metrics
        const mk = (escala: number): Metrics => ({
          ...(base ?? ({} as Metrics)),
          netProfit: (base?.netProfit ?? 0) * escala,
          profitFactor: Math.max(0.3, (base?.profitFactor ?? 1) * (0.8 + rnd() * 0.45)),
          maxDD: Math.min(95, (base?.maxDD ?? 10) * (1.1 + rnd() * 0.9)),
          nTrades: Math.max(1, Math.round((base?.nTrades ?? 10) * (0.6 + rnd() * 0.8))),
        })
        const ver = (m: Metrics): RetestMercado['verdict'] =>
          m.profitFactor >= 1.15 && m.netProfit > 0 ? 'pass' : m.profitFactor >= 0.95 ? 'warn' : 'fail'
        const mercados: RetestMercado[] = symbolIds.map(sid => {
          const conDatos = db.dataFiles.some(d =>
            d.symbolId === sid && d.timeframe === timeframe && d.status === 'ready')
          if (!conDatos) {
            return { symbolId: sid, simbolo: db.symbols.find(s => s.id === sid)?.name ?? `#${sid}`,
              verdict: 'sin datos' as const, nota: 'sin datos en este mercado', retest: null }
          }
          const m = mk(0.55 + rnd() * 0.8)
          return { symbolId: sid, simbolo: db.symbols.find(s => s.id === sid)?.name ?? `#${sid}`,
            verdict: ver(m), nota: '', retest: m }
        })
        const conDatos = mercados.filter(x => x.verdict !== 'sin datos')
        const pass = conDatos.filter(x => x.verdict === 'pass').length
        const fail = conDatos.filter(x => x.verdict === 'fail').length
        const warn = conDatos.filter(x => x.verdict === 'warn').length
        const resumen: RetestResumen = conDatos.length === 0
          ? { verdict: 'pending', detalle: 'ningun mercado con datos', mercadosConDatos: 0, pass: 0, warn: 0, fail: 0 }
          : fail === 0 && warn === 0
            ? { verdict: 'pass', detalle: `sobrevive en ${pass} de ${conDatos.length}`, mercadosConDatos: conDatos.length, pass, warn, fail }
            : pass > 0
              ? { verdict: 'warn', detalle: `sobrevive en ${pass} de ${conDatos.length}`, mercadosConDatos: conDatos.length, pass, warn, fail }
              : { verdict: 'fail', detalle: `falla en ${fail + warn} de ${conDatos.length}`, mercadosConDatos: conDatos.length, pass, warn, fail }
        this._fakeAnalysis(id, 'retest', resumen.verdict, `mock · ${mercados.length} mercados`,
          { ...(base ? { netProfit: base.netProfit, profitFactor: base.profitFactor, maxDD: base.maxDD } : {}) })
        return {
          strategyId: id,
          origen: { strategyId: id, original: base ?? null, retest: base ?? null, verdict: 'pass' as const },
          mercados,
          resumen,
        }
      }),
    }
  },

  async runImprover(strategyId: number): Promise<ImproverResult> {
    const r = await real<ImproverResult>('run_improver', { strategyId })
    if (r) return r
    await delay(1000)
    const s = db.strategies.find(x => x.id === strategyId)
    const base = s?.lastRun?.metrics
    const bip = (m: Metrics | null | undefined, f: number): Metrics | null =>
      m ? { ...m, netProfit: m.netProfit * (1 + f), profitFactor: m.profitFactor * (1 + f * 0.6) } : null
    const mk = (name: string, f: number) => ({
      name, metrics: bip(base, f),
      improvement: base ? (base.netProfit * f) : null,
    })
    const variants = [
      mk('Entrada: ATR(fast) en lugar de fixed', 0.08 + rnd() * 0.2),
      mk('Salida: time-stop de 40 barras', -0.1 + rnd() * 0.3),
      mk('Filtro: sesión europea', 0.05 + rnd() * 0.25),
      mk('Filtro: rango de ATR mínimo', -0.2 + rnd() * 0.4),
    ]
    const original = base ?? null
    const best = variants.reduce((b, v) => ((v.improvement ?? -1) > (b?.improvement ?? -1) ? v : b), variants[0])
    const bestMetrics = best.metrics && original && best.metrics.netProfit > original.netProfit ? best.metrics : null
    this._fakeAnalysis(strategyId, 'improver',
      (best.improvement ?? 0) > 0 ? 'pass' : 'warn',
      best.name,
      bestMetrics ? { netProfit: bestMetrics.netProfit, profitFactor: bestMetrics.profitFactor, maxDD: bestMetrics.maxDD } : {})
    return { strategyId, original, variants, bestVariant: bestMetrics ? best.name : null }
  },

  async runOptimizer(strategyId: number, opts: { paramA: string; paramB: string; steps: number; kind: 'simple' | 'wf' }): Promise<OptimizerResult> {
    const r = await real<unknown>('run_optimizer', { strategyId, paramA: opts.paramA, paramB: opts.paramB, steps: opts.steps, kind: opts.kind })
    if (r != null) {
      if (!isOptimizerResult(r) || r.kind !== opts.kind) {
        throw new Error('El motor devolvió un resultado de optimización incompatible con el modo seleccionado.')
      }
      return r
    }
    await delay(1100)
    const N = Math.max(3, Math.min(9, opts.steps))
    const aValues = Array.from({ length: N }, (_, i) => 5 + i * 5)
    const bValues = Array.from({ length: N }, (_, i) => +(0.5 + i * 0.25).toFixed(2))
    if (opts.kind === 'wf') {
      const cells = aValues.flatMap((a, i) =>
        bValues.map((b, j) => {
          const stable = i >= 1 && i <= 4 && j >= 2 && j <= 4
          const wfe = +(stable ? 55 + rnd() * 45 : rnd() * 55).toFixed(1)
          const maxDD = +(8 + rnd() * (stable ? 18 : 45)).toFixed(1)
          return { a, b, wfe, maxDD, verdict: wfe >= 50 ? 'pass' as const : wfe >= 35 ? 'warn' as const : 'fail' as const }
        }))
      const best = cells.reduce((m, c) => c.wfe > m.wfe ? c : m, cells[0])
      this._fakeAnalysis(strategyId, 'optimizer',
        best.wfe >= 50 ? 'pass' : best.wfe >= 35 ? 'warn' : 'fail',
        `${opts.paramA}=${best.a} · ${opts.paramB}=${best.b}`,
        { wfe: best.wfe, maxDD: best.maxDD }, { ...opts })
      return { strategyId, kind: 'wf', paramA: opts.paramA, paramB: opts.paramB, aValues, bValues, cells, best }
    }
    const cells = aValues.flatMap((a, i) =>
      bValues.map((b, j) => {
        const stable = i >= 1 && i <= 4 && j >= 2 && j <= 4
        const pf = +(stable ? 1.6 + rnd() * 0.8 : 0.5 + rnd() * 1.1).toFixed(2)
        return { a, b, pf, maxDD: +(8 + rnd() * (stable ? 18 : 45)).toFixed(1) }
      }))
    const best = cells.reduce((m, c) => c.pf > m.pf ? c : m, cells[0])
    this._fakeAnalysis(strategyId, 'optimizer',
      best.pf >= 1.15 ? 'pass' : best.pf >= 0.95 ? 'warn' : 'fail',
      `${opts.paramA}=${best.a} · ${opts.paramB}=${best.b}`,
      { pf: best.pf, maxDD: best.maxDD }, { ...opts })
    return { strategyId, kind: 'simple', paramA: opts.paramA, paramB: opts.paramB, aValues, bValues, cells, best }
  },

  async runSpp(strategyId: number): Promise<SppResult> {
    const r = await real<SppResult>('run_spp', { strategyId })
    if (r) return r
    throw new Error('SPP requiere la aplicación de escritorio y el motor Rust; el navegador no genera resultados simulados.')
  },

  async getCorrelationMatrix(strategyIds: number[]): Promise<CorrelationMatrix> {
    const r = await real<CorrelationMatrix>('get_correlation_matrix', { strategyIds })
    if (r) return r
    await delay(400)
    const n = strategyIds.length
    const ids = strategyIds
    const values: number[][] = []
    for (let i = 0; i < n; i++) {
      values[i] = []
      for (let j = 0; j < n; j++) {
        values[i][j] = i === j ? 1.0 : +(0.2 + Math.abs((ids[i] - ids[j]) % 5) / 10 + rnd() * 0.25).toFixed(2)
        if (values[i][j] > 1) values[i][j] = 0.97
      }
    }
    // simétrica
    for (let i = 0; i < n; i++)
      for (let j = 0; j < n; j++) values[j][i] = values[i][j]
    return { ids, values }
  },

  async getPortfolioEquity(strategyIds: number[]): Promise<PortfolioEquity> {
    const r = await real<PortfolioEquity>('get_portfolio_equity', { strategyIds })
    if (r) return r
    await delay(500)
    const members = strategyIds.map(id => {
      const r = mulberry32(2000 + id)
      const eq: number[] = [10_000]
      let bal = 10_000
      const m = db.strategies.find(s => s.id === id)?.lastRun?.metrics
      const edge = (m?.netProfit ?? 3000) > 0 ? 0.004 : -0.002   // razonable para el fake
      void r
      for (let i = 0; i < 240; i++) { bal *= (1 + edge + (rnd() - 0.5) * 0.01); eq.push(bal) }
      return { strategyId: id, equity: eq.map(v => +v.toFixed(2)) }
    })
    const combined = members[0]?.equity.map((_, i) =>
      +members.reduce((a, m) => a + m.equity[i] / members.length, 0).toFixed(2)) ?? []
    return { members, combined }
  },

  // custom projects (fake)
  async runProject(steps: string[]): Promise<ProjectRunResult> {
    const r = await real<ProjectRunResult>('run_project', { steps })
    if (r) return r
    await delay(300)
    const progressed: ProjectRunResult['steps'] = []
    for (const s of steps) {
      await delay(600)
      const fail = s === 'optimizer' && rnd() < 0.2   // paso opcional puede fallar
      progressed.push({ step: s, status: fail ? 'error' : 'done' })
      if (fail) break
    }
    return { steps: progressed, finishedAt: Date.now() }
  },

  // export
  async exportStrategy(strategyId: number, platform: Platform): Promise<ExportResult> {
    const r = await real<ExportResult>('export_strategy', { strategyId, platform })
    if (r) return r
    await delay(300)
    const s = db.strategies.find(x => x.id === strategyId)
    return {
      code: genStubCode(platform, s?.name ?? 'strategy', s?.direction ?? 'long', s?.rule),
      verificacion: {
        regla: s?.rule?.summary ?? 'Regla de ejemplo',
        magic: 910_000_000 + strategyId,
        simbolo: s?.symbol ?? symbolsSeed.find(x => x.id === s?.symbolId)?.name ?? '',
        timeframe: s?.timeframe ?? '',
        hash: 'ejemplo-navegador',
        versionMotor: 'ejemplo',
        versionExport: 'H7-1',
        lotaje: { modo: 'fijo por defecto; riesgo porcentual si InpRiesgoPct > 0', lotesFijos: 0.1, riesgoPct: 0 },
        parametros: { p1: 20, p2: 50 },
        supuestos: [
          'Los datos son de BARRAS, no de ticks: dentro de la barra el EA ve un precio que el backtest no ve.',
          'El backtest aplico 1.0 pips de spread, 0.5 de slippage y 0.00 por lote de comision; el broker puede aplicar otros.',
          'El tamano del backtest fue fijo (0.1 lotes). El EA trae ese lote por defecto; si activas el riesgo porcentual en MT5, los numeros dejan de ser comparables.',
          'El EA solo gestiona posiciones con su numero magico: ignora posiciones manuales y de otros EA. En cuentas netting no abrira si ya hay una posicion ajena en el simbolo.',
          'Si el broker rechaza una orden, el EA lo escribe en el registro de MT5 con el motivo.',
          s?.direction === 'short'
            ? 'La estrategia opera en venta: vende esperando que el precio baje, con stop encima de la entrada y objetivo debajo.'
            : 'La estrategia opera en compra: compra esperando que el precio suba, con stop debajo de la entrada y objetivo encima.',
          'No se aplicaron horarios ni filtros de sesion: la regla actua en todas las barras.',
          'El diagnostico de intervalos no conoce las sesiones del simbolo; compara el historico con el calendario de negociacion antes de concluir que faltan barras.',
        ],
        checklist: [
          'Compila el .mq5 en MetaEditor: debe terminar con 0 errores. Anota cualquier warning.',
          'Carga el EA en MT5 con los valores por defecto que trae el archivo.',
          'En Strategy Tester usa ticks reales, el mismo periodo y el mismo balance inicial que el backtest.',
          'Guarda el informe del tester anonimizado, con broker, zona horaria del servidor y especificacion del simbolo.',
          'Usa el MISMO simbolo y la MISMA temporalidad que en el backtest.',
          'Comprueba el spread real del broker ahora y comparalo con el supuesto.',
          'Comprueba si tu broker cobra comision por lote y ajustala en el input del EA.',
          'Cuenta las operaciones: deben ser similares a las del backtest.',
          'Mira el informe del tester de MT5 y compara el equity linea a linea.',
          'Las barras ausentes durante horas de negociacion pueden afectar las senales; los intervalos estimados tambien pueden corresponder a cierres normales del mercado.',
          'El backtest es de posicion fija y una posicion cada vez. Este EA no garantiza rentabilidad.',
        ],
        plataforma: 'MetaTrader 5',
        documento: 'replica/export-verificacion.md',
      },
    }
  },
  // ── Fase 4: profile de optimización · resultados de cartera ·
  // quant data manager · ajustes · analyzer (fake) ──

  async runOptProfile(strategyId: number): Promise<OptProfileResult> {
    const r = await real<OptProfileResult>('run_opt_profile', { strategyId })
    if (r) return r
    await delay(1100)
    // Perfil tipo Pardo: curva net vs valor del parámetro. Estrategia robusta = meseta
    // estable (unimodal, plana alrededor del óptimo); frágil = pico afilado de azar.
    const s = db.strategies.find(x => x.id === strategyId)
    const strong = (s?.lastRun?.metrics?.profitFactor ?? 1) > 1.3
    const N = 12
    const values = Array.from({ length: N }, (_, i) => 4 + i * 4)   // periodo 4..48
    const points = values.map((v, i) => {
      const center = 6   // ideal en i≈6 (valor 28)
      const d = Math.abs(i - center)
      const plateau = strong ? Math.exp(-d * d * 0.02) : Math.exp(-d * d * 0.35)
      const net = 4200 * plateau - 400 + rnd() * 350
      return { param: v, netProfit: +net.toFixed(2) }
    })
    const bestIdx = points.reduce((m, p, i) => (p.netProfit > points[m].netProfit ? i : m), 0)
    // meseta: rango de valores con net >= 80% del mejor
    const best = points[bestIdx].netProfit
    const ok = points.filter(p => p.netProfit >= best * 0.8).map(p => p.param)
    const shape = strong ? (Math.max(...ok) - Math.min(...ok) >= values[1] * 4 ? 'meseta' : 'unimodal') : 'puntual'
    this._fakeAnalysis(strategyId, 'opt_profile',
      shape === 'meseta' ? 'pass' : shape === 'unimodal' ? 'warn' : 'fail',
      `mejor ${points[bestIdx].param}`,
      { bestParam: points[bestIdx].param, stableFrom: Math.min(...ok), stableTo: Math.max(...ok) })
    return {
      strategyId, param: 'p1 · periodo', points,
      stableFrom: Math.min(...ok), stableTo: Math.max(...ok),
      shape,
      bestParam: points[bestIdx].param,
    }
  },

  /**
   * Calcula la cartera con un modelo de ponderacion y guarda la corrida.
   * Modelos: equiponderado, inverso a volatilidad, paridad de riesgo o
   * pesos propios.
   */
  async runPortfolioWeighting(
    strategyIds: number[],
    model: WeightingModel = 'equal_vol',
    customWeights: number[] = [],
  ): Promise<{ runId: number; resultado: PortfolioCalc }> {
    const r = await real<{ runId: number; resultado: PortfolioCalc }>('run_portfolio_weighting', {
      strategyIds, model, customWeights,
    })
    if (r) return r
    await delay(700)
    // fake: pesos coherentes con el modelo (la menos volatil pesa mas)
    const n = strategyIds.length
    const vols = strategyIds.map((id, i) => 4 + i)
    const brutos = vols.map((v, i) => {
      if (model === 'equal_weight') return 1
      if (model === 'equal_vol') return 1 / Math.max(v, 0.1)
      if (model === 'risk_parity') return 1 / Math.max(v, 0.1)
      return customWeights[i] ?? 1
    })
    const total = brutos.reduce((a, b) => a + b, 0) || 1
    const pesos = brutos.map(b => b / total)
    const miembros: PortfolioMember[] = strategyIds.map((id, i) => {
      const m = db.strategies.find(s => s.id === id)?.lastRun?.metrics ?? null
      return {
        strategyId: id,
        nombre: db.strategies.find(s => s.id === id)?.name ?? `#${id}`,
        metrics: m,
        correlation: 0.2,
        volatility: vols[i],
        weight: pesos[i],
        weightPct: Math.round(pesos[i] * 1000) / 10,
        riskContribution: Math.round(pesos[i] * 1000) / 10,
      }
    })
    const equity = [10_000, 10_400, 10_250, 10_700, 10_900]
    return {
      runId: 1,
      resultado: {
        model,
        modelLabel: model === 'equal_vol' ? 'Inverso a volatilidad' : model === 'risk_parity'
          ? 'Paridad de riesgo' : model === 'custom' ? 'Personalizado' : 'Equiponderado',
        miembros,
        combinada: {
          equity,
          maxDD: 6.4,
          netProfit: equity[equity.length - 1] - equity[0],
          volatility: 7.2,
        },
        portfolioVol: 7.2,
      },
    }
  },

  /** Historial de corridas de cartera. */
  async listPortfolioRuns(limit = 50): Promise<{ rows: Array<{ id: number; model: string; modelLabel: string; metrics: unknown; createdAt: number }> }> {
    const r = await real<{ rows: Array<{ id: number; model: string; modelLabel: string; metrics: unknown; createdAt: number }> }>(
      'list_portfolio_runs', { limit })
    if (r?.rows) return r
    await delay(100)
    return { rows: [] }
  },

  async getPortfolioResults(strategyIds: number[], model: WeightingModel = 'equal_vol', customWeights: number[] = []): Promise<PortfolioResults> {
    const fetched = await real<PortfolioResults>('get_portfolio_results', { strategyIds, model, customWeights })
    if (fetched) return fetched
    await delay(900)
    const members = strategyIds.map(id => {
      const r = mulberry32(3100 + id)
      const m = db.strategies.find(s => s.id === id)?.lastRun?.metrics
      const net = (m?.netProfit ?? 2500) * (0.7 + r() * 0.6)
      const corr = +(0.15 + r() * 0.65).toFixed(2)
      return {
        strategyId: id,
        netProfit: +net.toFixed(2),
        maxDD: +(5 + r() * 18).toFixed(1),
        correlation: corr,
        weight: +(100 / strategyIds.length).toFixed(1),
        verdict: corr >= 0.75 ? ('warn' as const) : ('pass' as const),
      }
    })
    const combinedNet = +members.reduce((a, m) => a + m.netProfit, 0).toFixed(2)
    const combinedDD = +Math.max(...members.map(m => m.maxDD)) * 0.62   // diversificación suaviza
    const r = mulberry32(9999)
    const combinedEquity: number[] = [10_000]
    let bal = 10_000
    for (let i = 0; i < 240; i++) {
      bal *= 1 + 0.0035 - (r() * 0.008)
      combinedEquity.push(+bal.toFixed(2))
    }
    return {
      members, combinedEquity,
      totals: {
        netProfit: combinedNet,
        maxDD: +combinedDD.toFixed(1),
        sharpe: +((1.4 + r() * 0.9)).toFixed(2),
        diversification: +((1 - combinedDD / Math.max(...members.map(m => m.maxDD))).toFixed(2)),
      },
    }
  },

  // Importacion: en escritorio usa el selector nativo (plugin de dialogo) y el
  // command real import_data_csv; en el navegador sigue el input de ficheros.
  // elija el CSV y pasárselo a import_data_csv (el command ya existe en Rust).
  /** ¿Estamos en la app de escritorio (Tauri) o en el navegador de desarrollo? */
  isDesktop(): boolean {
    return isTauri()
  },

  /**
   * Selector de ficheros nativo (plugin de diálogo de Tauri).
   * Devuelve la ruta elegida o null si el usuario cancela.
   * En el navegador (modo de desarrollo web) devuelve null: ahí se usa el
   * input[type=file] de siempre.
   */
  async pickCsvFile(): Promise<string | null> {
    if (!isTauri()) return null
    const { open } = await import('@tauri-apps/plugin-dialog')
    const res = await open({
      multiple: false,
      directory: false,
      filters: [{ name: 'Datos de mercado (CSV)', extensions: ['csv', 'txt'] }],
    })
    return typeof res === 'string' ? res : null
  },

  /**
   * Selector nativo para el export de ticks de MT5. En el navegador devuelve
   * null: importar ticks guarda años de datos en el disco local, así que es
   * cosa de la app de escritorio y no se simula.
   */
  async pickTickFile(): Promise<string | null> {
    if (!isTauri()) return null
    const { open } = await import('@tauri-apps/plugin-dialog')
    const res = await open({
      multiple: false,
      directory: false,
      filters: [{ name: 'Ticks exportados de MT5 (CSV)', extensions: ['csv', 'txt'] }],
    })
    return typeof res === 'string' ? res : null
  },

  /**
   * Importa ticks MT5 de verdad: el motor los guarda localmente (.sqt) y
   * devuelve el informe. `onProgress` recibe bytes leídos/total y ticks
   * procesados durante la importación (un fichero de 1,43 GB parecía
   * colgado sin decir nada).
   */
  async importTicksMt5FromPath(
    path: string, symbolId: number,
    onProgress?: (p: ImportTicksProgress) => void,
  ): Promise<{ dataset: DataFileRec; calidad: TickImportQuality }> {
    if (!isTauri()) {
      throw new Error('La importación de ticks MT5 requiere la aplicación de escritorio.')
    }
    let unlisten: (() => void) | undefined
    if (onProgress) {
      try {
        const { listen } = await import('@tauri-apps/api/event')
        unlisten = await listen<ImportTicksProgress>(
          'import-ticks-progress', ({ payload }) => onProgress(payload))
      } catch {
        // sin canal de progreso la importación sigue; la pantalla muestra
        // al menos el tiempo transcurrido
      }
    }
    try {
      const r = await realStrict<{ dataset: DataFileRec; calidad: TickImportQuality }>(
        'import_ticks_mt5', { symbolId, path })
      if (!r) throw new Error('La importación de ticks MT5 requiere la aplicación de escritorio.')
      return r
    } finally {
      unlisten?.()
    }
  },

  /**
   * Elimina un dataset importado (fila y copia local). El fichero original
   * del usuario no se toca. En escritorio el motor bloquea si hay corridas
   * que dependen de él; en el navegador solo quita el de ejemplo.
   */
  async deleteDataFile(id: number): Promise<void> {
    const r = await real<{ id: number }>('delete_data_file', { dataFileId: id })
    if (r) return
    if (isTauri()) throw new Error('El motor no confirmó la eliminación del dataset.')
    const i = db.dataFiles.findIndex(f => f.id === id)
    if (i >= 0) db.dataFiles.splice(i, 1)
  },

  /**
   * Prueba la estrategia sobre los ticks reales importados de su símbolo.
   * Solo en escritorio: los ticks viven en el ordenador del usuario y el
   * navegador no simula el resultado.
   */
  async runTickBacktest(strategyId: number): Promise<TickBacktestResult> {
    const r = await realStrict<TickBacktestResult>('run_tick_backtest', { strategyId })
    if (!r) {
      throw new Error(
        'Probar sobre ticks requiere la aplicación de escritorio y los ticks importados en tu ordenador. ' +
        'En el navegador no se simula ningún resultado.')
    }
    return r
  },

  /**
   * Importa un CSV de verdad: el motor lo lee, detecta la temporalidad del
   * propio fichero (no se pide al usuario: etiquetarla mal era el error
   * posible), lo limpia y lo guarda como QFN.
   */
  async importDatasetFileFromPath(
    path: string, symbolId: number,
  ): Promise<{ dataset: DataFileRec; calidad: ImportQuality }> {
    const r = await realStrict<{ dataset: DataFileRec; calidad: ImportQuality }>(
      'import_data_csv', { symbolId, timeframe: null, path })
    if (!r) throw new Error('La importacion real solo funciona en la app de escritorio.')
    return r
  },

  async importDatasetFile(
    fileName: string, sizeBytes: number, symbolId = 1,
  ): Promise<DataFileRec> {
    await delay(700)
    void sizeBytes
    void fileName
    const df: DataFileRec = {
      id: 1000 + db.dataFiles.length,
      symbolId,
      timeframe: 'm1',
      storageKind: 'imported_csv',
      compressedBytes: Math.round(sizeBytes || 4_200_000),
      nBars: 950_000 + Math.floor(rnd() * 400_000),
      dateFrom: now - 2 * 365 * DAY,
      dateTo: now - 3 * DAY,
      status: 'ready',
      createdAt: Date.now(),
    }
    db.dataFiles.push(df)
    return df
  },

  async exportDataset(
    dataFileId: number,
    format: 'csv' | 'qfd',
    defaultFileName: string,
  ): Promise<{ fileName: string; filePath: string; bytes: number } | null> {
    if (!isTauri()) {
      throw new Error('La exportación de datasets requiere la aplicación de escritorio.')
    }
    const { save } = await import('@tauri-apps/plugin-dialog')
    const destinationPath = await save({
      defaultPath: defaultFileName,
      filters: [{
        name: format === 'csv' ? 'CSV' : 'Dataset QFD',
        extensions: [format],
      }],
    })
    if (!destinationPath) return null
    const result = await realStrict<{ fileName: string; filePath: string; bytes: number }>(
      'export_dataset', { dataFileId, format, destinationPath })
    if (!result) throw new Error('El motor no devolvió la confirmación de la exportación.')
    return result
  },

  /**
   * Guarda el EA generado como fichero .mq5, sin copiar/pegar.
   * En escritorio abre el diálogo nativo de guardar y el motor escribe el
   * fichero en la ruta elegida; devuelve null si el usuario cancela.
   * En el navegador descarga el fichero con el mismo nombre.
   */
  async saveMq5File(
    code: string,
    fileName: string,
  ): Promise<{ fileName: string; filePath: string | null; bytes: number } | null> {
    if (!code.trim()) throw new Error('No hay código generado que guardar.')
    if (isTauri()) {
      const { save } = await import('@tauri-apps/plugin-dialog')
      const destinationPath = await save({
        defaultPath: fileName,
        filters: [{ name: 'Experto de MetaTrader 5', extensions: ['mq5'] }],
      })
      if (!destinationPath) return null
      const result = await realStrict<{ fileName: string; filePath: string; bytes: number }>(
        'save_mq5_file', { destinationPath, code })
      if (!result) throw new Error('El motor no devolvió la confirmación del guardado.')
      return result
    }
    const blob = new Blob([code], { type: 'text/plain;charset=utf-8' })
    const url = URL.createObjectURL(blob)
    try {
      const a = document.createElement('a')
      a.href = url
      a.download = fileName
      document.body.appendChild(a)
      a.click()
      a.remove()
    } finally {
      URL.revokeObjectURL(url)
    }
    return { fileName, filePath: null, bytes: blob.size }
  },

  /**
   * Compatibilidad: guarda una plantilla histórica y recalcula. El editor
   * actual usa saveStrategyRule con la regla común de hasta 3 condiciones.
   */
  async saveStrategyLogic(
    strategyId: number,
    templateId: number,
    params: number[],
    logic: Record<string, unknown>,
  ): Promise<SavedStrategy> {
    const r = await realStrict<SavedStrategy>('save_strategy_logic', { strategyId, templateId, params, logic })
    if (r) return r
    await delay(500)
    const strategy = db.strategies.find(s => s.id === strategyId)
    if (!strategy) throw new Error(`Estrategia ${strategyId} no encontrada`)
    return {
      strategyId,
      nombre: strategy.name,
      plantilla: 'vista previa',
      params: { p: params },
      metrics: strategy.lastRun?.metrics ?? null,
      equity: strategy.lastRun?.equity ?? [],
      oosFrac: 0.5,
      nTrades: strategy.lastRun?.metrics?.nTrades ?? 0,
      preview: true,
    }
  },

  /**
   * Guarda la regla común editada (1..3 condiciones) y recalcula. La
   * validación que manda es la del núcleo Rust: más de 3 condiciones se
   * rechaza igual en generador, editor y exportador.
   */
  async saveStrategyRule(strategyId: number, rule: RuleRec): Promise<SavedStrategy> {
    const error = validarRegla(rule)
    if (error) throw new Error(error)
    const r = await realStrict<SavedStrategy>('save_strategy_rule', { strategyId, rule })
    if (r) return r
    await delay(500)
    const strategy = db.strategies.find(s => s.id === strategyId)
    if (!strategy) throw new Error(`Estrategia ${strategyId} no encontrada`)
    // vista previa del navegador: se actualiza la regla en pantalla, pero
    // las métricas no se recalculan sin el motor de escritorio
    strategy.rule = resumenDesdeRegla(rule)
    strategy.direction = rule.direction
    return {
      strategyId,
      nombre: strategy.name,
      plantilla: resumenRegla(rule),
      params: { p: [] },
      metrics: strategy.lastRun?.metrics ?? null,
      equity: strategy.lastRun?.equity ?? [],
      oosFrac: 0.5,
      nTrades: strategy.lastRun?.metrics?.nTrades ?? 0,
      preview: true,
    }
  },

  /** Registra una entrada en el historial del fake (el escritorio usa la DB). */
  _fakeAnalysis(
    strategyId: number,
    kind: string,
    verdict: AnalysisRun['verdict'],
    label: string,
    metrics: Record<string, number | string | null>,
    params: Record<string, unknown> = {},
  ): void {
    const nombres: Record<string, string> = {
      retest: 'Retesteo', improver: 'Refinador', optimizer: 'Optimizador',
      wf_matrix: 'Matriz WF', monte_carlo: 'Monte Carlo',
      spp: 'Permutaciones (SPP)', opt_profile: 'Perfil de optimizacion',
    }
    db.analysisRuns.push({
      id: db.analysisRuns.length + 1,
      strategyId,
      nombre: db.strategies.find(s => s.id === strategyId)?.name ?? `#${strategyId}`,
      kind,
      kindLabel: nombres[kind] ?? kind,
      verdict,
      label,
      metrics,
      params,
      detail: null,
      createdAt: Math.floor(Date.now() / 1000),
      comparacion: [],
      hayPrevia: false,
    })
  },

  /**
   * Historial de analisis. En escritorio sale de la base de datos; en el
   * navegador, del almacen en memoria (para poder probar el flujo).
   */
  async listAnalysisRuns(
    strategyId?: number,
    kind?: string,
    limit = 200,
  ): Promise<{ rows: AnalysisRun[]; kinds: AnalysisKind[] }> {
    const r = await real<{ rows: AnalysisRun[]; kinds: AnalysisKind[] }>(
      'list_analysis_runs', { strategyId: strategyId ?? null, kind: kind ?? null, limit })
    if (r?.rows) return r

    await delay(120)
    const kinds: AnalysisKind[] = [
      { key: 'retest', label: 'Retesteo' },
      { key: 'improver', label: 'Refinador' },
      { key: 'optimizer', label: 'Optimizador' },
      { key: 'wf_matrix', label: 'Matriz WF' },
      { key: 'monte_carlo', label: 'Monte Carlo' },
      { key: 'spp', label: 'Permutaciones (SPP)' },
      { key: 'opt_profile', label: 'Perfil de optimizacion' },
    ]
    const todas = db.analysisRuns
      .filter(r => strategyId == null || r.strategyId === strategyId)
      .filter(r => !kind || r.kind === kind)
      .sort((a, b) => b.id - a.id)
      .slice(0, limit)
    const rows = todas.map(r => {
      const previa = db.analysisRuns
        .filter(x => x.strategyId === r.strategyId && x.kind === r.kind && x.id < r.id)
        .sort((a, b) => b.id - a.id)[0]
      const comparacion = previa
        ? Object.keys(r.metrics)
            .filter(k => typeof r.metrics[k] === 'number' && typeof previa.metrics[k] === 'number')
            .map(k => ({
              metrica: k,
              antes: previa.metrics[k] as number,
              despues: r.metrics[k] as number,
              delta: Math.round(((r.metrics[k] as number) - (previa.metrics[k] as number)) * 100) / 100,
            }))
        : []
      return { ...r, comparacion, hayPrevia: !!previa }
    })
    return { rows, kinds }
  },

  /**
   * Abre el selector de ficheros nativo y devuelve la ruta elegida.
   * `extensions` filtra por tipo (p. ej. ['py']).
   */
  async pickFile(extensions: string[] = []): Promise<string | null> {
    if (!isTauri()) return null
    const { open } = await import('@tauri-apps/plugin-dialog')
    const res = await open({
      multiple: false,
      directory: false,
      filters: extensions.length ? [{ name: extensions.join('/'), extensions }] : undefined,
    })
    return typeof res === 'string' ? res : null
  },

  /**
   * Ejecuta un script de Python sobre los datos de la estrategia.
   * El script recibe --input <json> y debe escribir --output <json>.
   */
  async runCustomAnalysis(
    strategyId: number, scriptPath: string,
  ): Promise<{ id: number; resultado: { veredicto: string; etiqueta: string; metricas: Record<string, number>; notas: string }; input: unknown; script: string }> {
    const r = await realStrict<{ id: number; resultado: { veredicto: string; etiqueta: string; metricas: Record<string, number>; notas: string }; input: unknown; script: string }>(
      'run_custom_analysis', { strategyId, scriptPath })
    if (!r) throw new Error('El analisis personalizado solo funciona en la app de escritorio.')
    return r
  },

  /** Historial de analisis personalizados. */
  async listCustomAnalyses(strategyId?: number): Promise<Array<{ id: number; script: string; verdict: string; label: string; output: { veredicto: string; etiqueta: string; metricas: Record<string, number>; notas: string }; createdAt: number }>> {
    const r = await real<{ rows: Array<{ id: number; script: string; verdict: string; label: string; output: { veredicto: string; etiqueta: string; metricas: Record<string, number>; notas: string }; createdAt: number }> }>(
      'list_custom_analyses', { strategyId: strategyId ?? null })
    if (r?.rows) return r.rows
    await delay(80)
    return []
  },

  /** Exporta las barras de la estrategia a CSV (util para scripts). */
  async exportStrategyCsv(strategyId: number): Promise<string> {
    const r = await realStrict<string>('export_strategy_csv', { strategyId })
    if (!r) throw new Error('La exportacion real solo funciona en la app de escritorio.')
    return r
  },

  /** Borra una entrada del historial. */
  async deleteAnalysisRun(id: number): Promise<boolean> {
    const r = await real<boolean>('delete_analysis_run', { id })
    if (r != null) return r
    db.analysisRuns = db.analysisRuns.filter(x => x.id !== id)
    return true
  },

  /** Metricas por las que se puede filtrar y pesos del score (los pide el motor). */
  async listBuildMetrics(): Promise<{ metrics: BuildMetric[]; pesos: RobustnessWeight[] }> {
    const r = await real<{ metrics: BuildMetric[]; pesos: RobustnessWeight[] }>('list_build_metrics')
    if (r?.metrics) return r
    return {
      metrics: [
        { key: 'profitFactor', label: 'Profit factor' },
        { key: 'sharpe', label: 'Sharpe' },
        { key: 'sortino', label: 'Sortino' },
        { key: 'maxDD', label: 'Drawdown máximo (%)' },
        { key: 'rdd', label: 'Recovery factor' },
        { key: 'netProfit', label: 'Beneficio neto' },
        { key: 'grossProfit', label: 'Beneficio bruto' },
        { key: 'winRate', label: 'Tasa de acierto' },
        { key: 'zScore', label: 'Z-score' },
        { key: 'rSquared', label: 'R²' },
        { key: 'avgTrade', label: 'Beneficio medio por operación' },
        { key: 'nTrades', label: 'Número de operaciones' },
      ],
      pesos: [
        { key: 'wfe', peso: 0.35, desc: 'Eficiencia walk-forward: cuánto se conserva fuera de muestra' },
        { key: 'mc', peso: 0.3, desc: 'Supervivencia frente al remuestreo de operaciones' },
        { key: 'spp', peso: 0.2, desc: 'Estabilidad frente a las permutaciones de la regla (SPP)' },
        { key: 'perfil', peso: 0.15, desc: 'Forma del perfil: meseta frente a pico aislado' },
      ],
    }
  },

  /**
   * Sugiere que estrategias meter en la cartera, con el motivo de cada descarte.
   */
  async suggestPortfolio(
    candidateIds: number[], maxCorrelation = 0.7, maxMembers = 8,
  ): Promise<{
    elegidos: Array<{ strategyId: number; nombre: string; volatility: number; calidad: number; pesoSugerido: number }>
    descartados: Array<{ strategyId: number; nombre: string; motivo: string; correlacion?: number }>
    notas: string
  }> {
    const r = await real<{
      elegidos: Array<{ strategyId: number; nombre: string; volatility: number; calidad: number; pesoSugerido: number }>
      descartados: Array<{ strategyId: number; nombre: string; motivo: string; correlacion?: number }>
      notas: string
    }>('suggest_portfolio', { candidateIds, maxCorrelation, maxMembers })
    if (r) return r
    await delay(500)
    // fake: las cuatro primeras se eligen y el resto se descarta por solape
    const elegidos = candidateIds.slice(0, Math.min(4, candidateIds.length)).map((id, i) => ({
      strategyId: id,
      nombre: db.strategies.find(s => s.id === id)?.name ?? `#${id}`,
      volatility: 4 + i,
      calidad: 1.2 - i * 0.1,
      pesoSugerido: 100 / Math.min(4, candidateIds.length),
    }))
    const descartados = candidateIds.slice(elegidos.length).map(id => ({
      strategyId: id,
      nombre: db.strategies.find(s => s.id === id)?.name ?? `#${id}`,
      motivo: 'se solapa con las elegidas (correlacion 0.81)',
      correlacion: 0.81,
    }))
    return {
      elegidos, descartados,
      notas: 'seleccion greedily por calidad (beneficio por volatilidad) evitando correlaciones por encima de 0.70',
    }
  },

  /**
   * Perfil de riesgo de una estrategia: MAE/MFE, expectativa y capital diario.
   */
  async analyzeStrategyRisk(strategyId: number): Promise<{
    maePct: number; mfePct: number; peorMaePct: number; mejorMfePct: number
    expectativa: number; expectativaPct: number; nTrades: number
    capitalDiario: Array<{ t: number; v: number }>
    notas: string
  }> {
    const r = await realStrict<{
      maePct: number; mfePct: number; peorMaePct: number; mejorMfePct: number
      expectativa: number; expectativaPct: number; nTrades: number
      capitalDiario: Array<{ t: number; v: number }>
      notas: string
    }>('analyze_strategy_risk', { strategyId })
    if (!r) throw new Error('El analisis de riesgo real solo funciona en la app de escritorio.')
    return r
  },

  /** Metadatos de mercado de los simbolos (los que usa el motor de verdad). */
  async listSymbolMeta(): Promise<Array<{
    id: number; name: string; assetClass: string
    tickSize: number; pipSize: number; commission: number; contractSize: number
    swapLong: number; swapShort: number
    spreadAsia: number | null; spreadLondon: number | null; spreadNy: number | null
  }>> {
    const r = await real<{ symbols: Array<{
      id: number; name: string; assetClass: string
      tickSize: number; pipSize: number; commission: number; contractSize: number
      swapLong: number; swapShort: number
      spreadAsia: number | null; spreadLondon: number | null; spreadNy: number | null
    }> }>('get_symbol_meta')
    if (r?.symbols) return r.symbols
    await delay(80)
    return []
  },

  /** Actualiza los metadatos de mercado de un simbolo. */
  async updateSymbolMeta(symbolId: number, meta: {
    tickSize?: number; pipSize?: number; commission?: number; contractSize?: number
    swapLong?: number; swapShort?: number
    spreadAsia?: number | null; spreadLondon?: number | null; spreadNy?: number | null
  }): Promise<boolean> {
    const r = await realStrict<boolean>('update_symbol_meta', { symbolId, ...meta })
    if (r == null) return false
    return r
  },

  /** Veredictos ya calculados (cache en la DB). */
  async listVerdicts(strategyIds: number[]): Promise<StrategyVerdicts[]> {
    const r = await real<{ rows: StrategyVerdicts[] }>('get_strategy_verdicts', { strategyIds })
    if (r?.rows) return r.rows
    await delay()
    return strategyIds.map(id => ({
      strategyId: id,
      nombre: db.strategies.find(s => s.id === id)?.name ?? `#${id}`,
      checks: {
        walkForward: { estado: 'pending' as const, detalle: 'requiere la aplicación de escritorio', valor: null },
        monteCarlo: { estado: 'pending' as const, detalle: 'requiere la aplicación de escritorio', valor: null },
        spp: { estado: 'pending' as const, detalle: 'requiere la aplicación de escritorio', valor: null },
        perfil: { estado: 'pending' as const, detalle: 'requiere la aplicación de escritorio', valor: null },
        holdout: { estado: 'pending' as const, detalle: 'requiere la aplicación de escritorio', valor: null },
      },
      overall: 'pending' as const,
      calculadoEn: null,
    }))
  },

  /** Calcula los veredictos de forma secuencial para informar el progreso real. */
  async computeVerdicts(
    strategyIds: number[],
    onProgress?: (completed: number, total: number, result: StrategyVerdicts) => void,
  ): Promise<StrategyVerdicts[]> {
    const rows: StrategyVerdicts[] = []
    for (const id of strategyIds) {
      let result: StrategyVerdicts
      if (isTauri()) {
        const response = await real<{ rows: StrategyVerdicts[] }>(
          'compute_strategy_verdicts', { strategyIds: [id] })
        const row = response?.rows.find(verdict => verdict.strategyId === id)
        if (!row) throw new Error(`El motor no devolvió el veredicto de la estrategia ${id}.`)
        result = row
      } else {
        result = {
          strategyId: id,
          nombre: db.strategies.find(s => s.id === id)?.name ?? `#${id}`,
          checks: {
            walkForward: { estado: 'pending', detalle: 'requiere la aplicación de escritorio', valor: null },
            monteCarlo: { estado: 'pending', detalle: 'requiere la aplicación de escritorio', valor: null },
            spp: { estado: 'pending', detalle: 'requiere la aplicación de escritorio', valor: null },
            perfil: { estado: 'pending', detalle: 'requiere la aplicación de escritorio', valor: null },
            holdout: { estado: 'pending', detalle: 'requiere la aplicación de escritorio', valor: null },
          },
          overall: 'pending',
          calculadoEn: null,
        }
      }
      rows.push(result)
      onProgress?.(rows.length, strategyIds.length, result)
    }
    return rows
  },

  async runPortfolioMc(strategyIds: number[]): Promise<PortfolioMcResult> {
    const r = await real<PortfolioMcResult>('run_portfolio_mc', { strategyIds })
    if (r) return r
    await delay(1000)
    const trials = 500
    const base = mulberry32(4242)
    const eq: number[] = [10_000]
    let bal = 10_000
    for (let i = 0; i < 240; i++) {
      bal *= 1 + 0.003 - base() * 0.01
      eq.push(+bal.toFixed(2))
    }
    const p5 = eq[Math.floor(eq.length * 0.05)]
    const p50 = eq[Math.floor(eq.length * 0.5)]
    const p95 = eq[eq.length - 1]
    void strategyIds
    return { trials, p5, p50, p95, ruinProb: +(base() * 0.04).toFixed(3) }
  },
}

export interface Verdict2 {
  testType: 'monte_carlo'
  verdict: 'pass' | 'fail'
  details: { trials: number; passed: number }
}

export interface McSuiteResult {
  strategyId: number
  results: Array<{
    test: string
    passed: boolean
    passRate: number
    metric: 'netProfit' | 'maxDrawdown'
    trials: number
    percentiles: { p5: number; p50: number; p95: number }
  }>
}

export interface WfMatrixResult {
  strategyId: number
  paramA: string
  paramB: string
  aValues: number[]
  bValues: number[]
  cells: Array<{ a: number; b: number; wfe: number; verdict: 'pass' | 'warn' | 'fail' }>
  /** Bandera si la muestra OOS es insuficiente (< 30 trades o < 1 año). */
  insufficientOos?: boolean
  /** Approximate number of OOS trades (proxy a partir del PF de la mejor celda). */
  oosTradesApprox?: number
  /** Approximate number of OOS years (proxy a partir de los tiempos de las trades). */
  oosYearsApprox?: number
  /** Bandera si la equity OOS rompió la regla de parada (DD > 80% del peak IS). */
  stopped?: boolean
}

export interface ChartTrade {
  id?: number
  /** Cubo de entrada (compatibilidad con el gráfico anterior). */
  idx: number
  entryIdx?: number
  exitIdx?: number
  signalIdx?: number | null
  dir: 'buy' | 'sell'
  entry: number
  exit: number
  openTime?: number
  closeTime?: number
  signalTime?: number | null
  profit?: number
  stopLoss?: number | null
  takeProfit?: number | null
  exitReason?: string
  atr?: number | null
  exitManagement?: { slAtrMult: number; tpAtrMult: number; trailingAtrMult: number }
  patterns?: Array<{ name: string; idx: number }>
  explanation?: Array<{ label: string; detail: string; active: boolean; trigger: boolean }>
  explanationNote?: string | null
}

export interface ChartSeries {
  candles: Array<{ t?: number; tEnd?: number; o: number; h: number; l: number; c: number }>
  trades: ChartTrade[]
  /** Indicadores de precio de la propia regla, alineados con las velas. */
  overlays?: Array<{ key: string; label: string; points: Array<number | null> }>
  /** Fraccion del dataset que es out-of-sample (validación + holdout). */
  oosFrom?: number
  oosLabel?: string
  nBars?: number
  bucketBars?: number
  dateFrom?: number | null
  dateTo?: number | null
}

// ── Fase 3 ──
export interface RetestRow {
  strategyId: number
  original: Metrics | null
  retest: Metrics | null
  verdict: 'pass' | 'warn' | 'fail'
}
export interface RetestMercado {
  symbolId: number
  simbolo: string
  /** pass | warn | fail | sin datos */
  verdict: 'pass' | 'warn' | 'fail' | 'sin datos'
  nota: string
  retest: Metrics | null
  nBars?: number
}

export interface RetestResumen {
  verdict: 'pass' | 'warn' | 'fail' | 'pending'
  detalle: string
  mercadosConDatos: number
  pass: number
  warn: number
  fail: number
}

export interface RetestPeriodo {
  indice: number
  desde: number
  hasta: number
  barras: number
  verdict: 'pass' | 'warn' | 'fail'
  nota: string
  metrics: Metrics
}

export interface RetestConsistencia {
  verdict: 'pass' | 'warn' | 'fail' | 'pending'
  detalle: string
  pasados: number
  total: number
  peorPF?: number
}

export interface RetestFila {
  strategyId: number
  /** out-of-sample dentro de su propio mercado */
  origen: RetestRow
  /** ventanas OOS evaluadas por separado */
  periodos?: RetestPeriodo[]
  /** consistencia entre esas ventanas */
  consistencia?: RetestConsistencia
  /** la misma regla en cada mercado destino */
  mercados: RetestMercado[]
  resumen: RetestResumen
}

export interface RetestResult {
  timeframe: string
  mercados: Array<{ symbolId: number; simbolo: string; conDatos: boolean }>
  rows: RetestFila[]
}
export interface ImproverResult {
  strategyId: number
  original: Metrics | null
  variants: Array<{ name: string; metrics: Metrics | null; improvement: number | null }>
  bestVariant: string | null
}
interface OptimizerResultBase {
  strategyId: number
  paramA: string
  paramB: string
  aValues: number[]
  bValues: number[]
}
export type OptimizerResult =
  | (OptimizerResultBase & {
    kind: 'simple'
    cells: Array<{ a: number; b: number; pf: number; maxDD: number }>
    best: { a: number; b: number; pf: number; maxDD: number }
  })
  | (OptimizerResultBase & {
    kind: 'wf'
    cells: Array<{ a: number; b: number; wfe: number; maxDD: number; verdict: 'pass' | 'warn' | 'fail' }>
    best: { a: number; b: number; wfe: number; maxDD: number; verdict: 'pass' | 'warn' | 'fail' }
  })

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value)
}

function isOptimizerResult(value: unknown): value is OptimizerResult {
  if (!isRecord(value) || !isFiniteNumber(value.strategyId) ||
      typeof value.paramA !== 'string' || typeof value.paramB !== 'string' ||
      !Array.isArray(value.aValues) || !value.aValues.length ||
      !value.aValues.every(isFiniteNumber) ||
      !Array.isArray(value.bValues) || !value.bValues.length ||
      !value.bValues.every(isFiniteNumber) ||
      !Array.isArray(value.cells) || !value.cells.length || !isRecord(value.best)) return false

  const validCommon = (cell: unknown): cell is Record<string, unknown> & { a: number; b: number } =>
    isRecord(cell) && isFiniteNumber(cell.a) && isFiniteNumber(cell.b)
  if (value.kind === 'simple') {
    const validSimple = (cell: unknown) =>
      validCommon(cell) && isFiniteNumber(cell.pf) && isFiniteNumber(cell.maxDD)
    return value.cells.every(validSimple) && validSimple(value.best)
  }
  if (value.kind === 'wf') {
    const validWf = (cell: unknown) =>
      validCommon(cell) && isFiniteNumber(cell.wfe) && isFiniteNumber(cell.maxDD) &&
      (cell.verdict === 'pass' || cell.verdict === 'warn' || cell.verdict === 'fail')
    return value.cells.every(validWf) && validWf(value.best)
  }
  return false
}
export interface SppResult {
  strategyId: number
  results: Array<{ key: string; label: string; impactPct: number; verdict: 'pass' | 'warn' | 'fail'; gate?: boolean }>
  overall: 'pass' | 'warn' | 'fail'
}
export interface CorrelationMatrix {
  ids: number[]
  values: number[][]
}
// ── Editor sin código: guardar y recalcular ─────────────────────────
export interface SavedStrategy {
  strategyId: number
  nombre: string
  plantilla: string
  params: { p: number[] }
  metrics: Metrics | null
  equity: number[]
  oosFrac: number
  nTrades: number
  preview?: boolean
}

// ── Seguimiento demo automático desde MT5 ───────────────────────────
export interface DemoEventRec {
  evento: string
  epoch: number
  magic: number
  simbolo: string
  timeframe: string
  dealTicket: number
  positionTicket: number
  direccion: string
  lotes: number
  precio: number
  beneficio: number
  swap: number
  comision: number
  motivo: string
  comentario: string
}
export interface DemoSummaryRow {
  magic: number
  strategyId: number | null
  nombre: string
  simbolo: string
  timeframe: string
  aperturas: number
  cerradas: number
  abiertas: number
  ganadoras: number
  beneficioNeto: number
  drawdownCerrado: number
  rechazos: number
  avisos: string[]
  ultimaEpoch: number
  esperado: {
    beneficioNetoBacktest: number
    operacionesBacktest: number
    maxDdBacktest: number
    beneficioPorOperacion: number | null
  } | null
}
export interface DemoImportResult {
  nuevos: number
  repetidos: number
  descartadas: number
  resumen: DemoSummaryRow[]
}

/** Mismo formato que parsea el motor: «;» y decimales con punto. */
export function parseDemoLogText(texto: string): { eventos: DemoEventRec[]; descartadas: number } {
  const eventos: DemoEventRec[] = []
  let descartadas = 0
  for (const cruda of texto.split(/\r?\n/)) {
    const linea = cruda.trim().replace(/^\uFEFF/, '')
    if (!linea || linea.toLowerCase().startsWith('version')) continue
    const c = linea.split(';')
    if (c.length < 16 || !['inicio', 'apertura', 'cierre', 'rechazo', 'aviso'].includes(c[1].trim().toLowerCase())) {
      descartadas += 1
      continue
    }
    const num = (i: number) => parseFloat(c[i].replace(',', '.')) || 0
    const entero = (i: number) => parseInt(c[i], 10) || 0
    eventos.push({
      evento: c[1].trim().toLowerCase(), epoch: entero(2), magic: entero(3),
      simbolo: c[4].trim(), timeframe: c[5].trim(), dealTicket: entero(6),
      positionTicket: entero(7), direccion: c[8].trim().toLowerCase(),
      lotes: num(9), precio: num(10), beneficio: num(11), swap: num(12),
      comision: num(13), motivo: c[14].trim(), comentario: c.slice(15).join(';').trim(),
    })
  }
  if (!eventos.length) {
    throw new Error('No se reconoció ninguna línea del registro. Debe ser el demo_<magic>.csv que escribe el EA de SophieQuant en MQL5/Files/SophieQuant.')
  }
  return { eventos, descartadas }
}

function demoSummaryFromEvents(eventos: DemoEventRec[]): DemoSummaryRow[] {
  const porMagic = new Map<number, DemoEventRec[]>()
  for (const e of [...eventos].sort((a, b) => a.epoch - b.epoch)) {
    porMagic.set(e.magic, [...(porMagic.get(e.magic) ?? []), e])
  }
  return [...porMagic.entries()].map(([magic, lista]) => {
    const strategyId = magic - 910_000_000
    const estrategia = db.strategies.find(s => s.id === strategyId)
    let aperturas = 0, cerradas = 0, ganadoras = 0, neto = 0
    let acumulado = 0, pico = 0, dd = 0, rechazos = 0
    const avisos: string[] = []
    for (const e of lista) {
      if (e.evento === 'apertura') aperturas += 1
      if (e.evento === 'cierre') {
        cerradas += 1
        const resultado = e.beneficio + e.swap + e.comision
        neto += resultado
        if (resultado > 0) ganadoras += 1
        acumulado += resultado
        pico = Math.max(pico, acumulado)
        dd = Math.max(dd, pico - acumulado)
      }
      if (e.evento === 'rechazo') {
        rechazos += 1
        if (avisos.length < 5) avisos.push(`Rechazo: ${e.motivo} ${e.comentario}`.trim())
      }
      if (e.evento === 'aviso' && avisos.length < 5) avisos.push(`${e.motivo} ${e.comentario}`.trim())
    }
    const m = estrategia?.lastRun?.metrics
    return {
      magic,
      strategyId: estrategia ? strategyId : null,
      nombre: estrategia?.name ?? `EA con magic ${magic} (sin estrategia en el Banco)`,
      simbolo: lista.find(e => e.simbolo)?.simbolo ?? '',
      timeframe: lista.find(e => e.timeframe)?.timeframe ?? '',
      aperturas, cerradas, abiertas: Math.max(0, aperturas - cerradas),
      ganadoras,
      beneficioNeto: Math.round(neto * 100) / 100,
      drawdownCerrado: Math.round(dd * 100) / 100,
      rechazos, avisos,
      ultimaEpoch: Math.max(0, ...lista.map(e => e.epoch)),
      esperado: m ? {
        beneficioNetoBacktest: m.netProfit,
        operacionesBacktest: m.nTrades,
        maxDdBacktest: m.maxDD,
        beneficioPorOperacion: m.nTrades ? Math.round(m.netProfit / m.nTrades * 100) / 100 : null,
      } : null,
    }
  })
}

// ── Verificacion del export ─────────────────────────────────────────
export interface ExportVerificacion {
  regla: string
  /** Identidad del EA (H7): magic propio, símbolo/timeframe esperados y huella. */
  magic?: number
  simbolo?: string
  timeframe?: string
  hash?: string
  versionMotor?: string
  versionExport?: string
  lotaje?: { modo: string; lotesFijos: number; riesgoPct: number }
  direccion?: string
  condiciones?: string[]
  nCondiciones?: number
  maxCondiciones?: number
  /** Parámetros numéricos de la regla; el motor real los devuelve siempre,
   * pero la interfaz no debe caerse si faltan (pantalla negra 2026-12-28). */
  parametros?: Record<string, number>
  supuestos?: string[]
  checklist?: string[]
  plataforma: string
  documento: string
}

export interface ExportResult {
  code: string
  verificacion: ExportVerificacion
}

export interface ImportTicksProgress {
  bytesRead: number
  bytesTotal: number
  ticks: number
  progress: number
}

// ── Diagnostico de calidad de un import de ticks MT5 ────────────────
export interface TickImportQuality {
  totalRows: number
  ticks: number
  skipped: number
  skippedReasons: {
    malformedColumns: number
    invalidTimestamp: number
    invalidPrice: number
    sinCotizacionCompleta: number
  }
  /** Primer y último tick, hora del servidor en ms (sin convertir). */
  dateFromMs: number
  dateToMs: number
  desordenados: number
  duplicadosExactos: number
  bidMayorAsk: number
  spreadCero: number
  spreadMin: number
  spreadMediano: number
  spreadP95: number
  spreadMax: number
  huecoMaxMs: number
  ticksFinSemana: number
  avisos: string[]
}

// ── Diagnostico de calidad de un CSV importado ─────────────────────
export interface ImportQuality {
  nBars: number
  /** Temporalidad detectada por el motor del propio fichero. */
  timeframe?: string
  skipped: number
  skippedReasons: {
    malformedColumns: number
    invalidTimestamp: number
    invalidOpen: number
    invalidHigh: number
    invalidLow: number
    invalidClose: number
    incoherentOhlc: number
  }
  dateFrom: number
  dateTo: number
  avisos: string[]
  huecos: number
  huecoMax: number
  sinVolumen: number
  preciosIncoherentes: number
  timestampsRepetidos: number
  limpio: boolean
}

// ── Filtros del generador (cualquier metrica del motor) ──────────────
export interface MetricFilter {
  metric: string
  op: '>=' | '<=' | '>' | '<'
  value: number
}

export interface BuildMetric {
  key: string
  label: string
}

export interface RobustnessWeight {
  key: string
  peso: number
  desc: string
}

// ── Historial de analisis ───────────────────────────────────────────
export interface AnalysisRun {
  id: number
  strategyId: number
  nombre: string
  kind: string
  kindLabel: string
  verdict: 'pass' | 'warn' | 'fail' | 'pending' | 'running'
  label: string
  metrics: Record<string, number | string | null>
  params: Record<string, unknown>
  detail: unknown
  createdAt: number
  /** Delta frente a la corrida anterior del mismo tipo. */
  comparacion: Array<{ metrica: string; antes: number; despues: number; delta: number }>
  hayPrevia: boolean
}

export interface AnalysisKind {
  key: string
  label: string
}

// ── Veredictos consolidados (tarjeta de robustez) ────────────────────
export type VerdictEstado = 'pass' | 'warn' | 'fail' | 'pending'

export interface VerdictCheck {
  estado: VerdictEstado
  detalle: string
  valor: number | null
}

export interface StrategyVerdicts {
  strategyId: number
  nombre: string
  checks: {
    walkForward: VerdictCheck
    monteCarlo: VerdictCheck
    spp: VerdictCheck
    perfil: VerdictCheck
    holdout: VerdictCheck
  }
  overall: VerdictEstado
  calculadoEn: number | null
  avisoComparaciones?: string | null
}

export const VERDICT_LABELS: Record<keyof StrategyVerdicts['checks'], string> = {
  walkForward: 'Walk-forward',
  monteCarlo: 'Monte Carlo',
  spp: 'Permutaciones (SPP)',
  perfil: 'Perfil de optimización',
  holdout: 'Holdout final (no usado para buscar)',
}

export type WeightingModel = 'equal_weight' | 'equal_vol' | 'risk_parity' | 'custom'

export interface PortfolioMember {
  strategyId: number
  nombre: string
  metrics: Metrics | null
  correlation: number
  volatility: number
  weight: number
  weightPct: number
  riskContribution: number
}

export interface PortfolioCalc {
  model: WeightingModel
  modelLabel: string
  miembros: PortfolioMember[]
  combinada: {
    equity: number[]
    maxDD: number
    netProfit: number
    volatility: number
  }
  portfolioVol: number
}

export interface PortfolioEquity {
  members: Array<{ strategyId: number; equity: number[] }>
  combined: number[]
}
export interface ProjectRunResult {
  steps: Array<{ step: string; status: 'done' | 'error' }>
  finishedAt: number
}

// ── Fase 4 ──
export interface OptProfilePoint {
  param: number
  netProfit: number
}
export interface OptProfileResult {
  strategyId: number
  param: string
  points: OptProfilePoint[]
  stableFrom: number
  stableTo: number
  shape: 'meseta' | 'unimodal' | 'puntual'
  bestParam: number
}
export interface PortfolioMemberResult {
  strategyId: number
  netProfit: number
  maxDD: number
  correlation: number
  weight: number
  verdict: 'pass' | 'warn'
}
export interface PortfolioResults {
  members: PortfolioMemberResult[]
  combinedEquity: number[]
  totals: {
    netProfit: number
    maxDD: number
    sharpe: number
    diversification: number   // 0..1, cuánta DD se evitó por diversificar
  }
}
export interface PortfolioMcResult {
  trials: number
  p5: number
  p50: number
  p95: number
  ruinProb: number
}

// stub de generación de código (Fase 1: MQL5 real vendrá del Rust core)
function genStubCode(platform: Platform, name: string, direction: Direction = 'long',
  rule?: StrategyRec['rule']): string {
  const condiciones = rule
    ? `// Condiciones de entrada: ${rule.nConditions} de 3 (${rule.conditions.map(c => c.label).join(' + ')})\n`
    : ''
  const guard = `// SophieQuant export — ${platform.toUpperCase()} (stub de build V1)\n// Estrategia: ${name}\n// Direccion: ${direction === 'short' ? 'Venta' : 'Compra'}\n${condiciones}`
  if (platform === 'mql5') {
    return guard + `
#property strict
// inputs generados
input int InpPeriod = 20;
input double InpThreshold = 1.20;

// NOTE: implementación completa generada por el motor Rust; este stub solo valida el pipeline.`
  }
  return guard + `// código fuente para ${platform} — pendiente (Fase 3 exporters)`
}