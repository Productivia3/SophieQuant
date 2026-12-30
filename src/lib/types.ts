// Tipos del dominio — espejo exacto del schema.sql / architecture.md
// Cuando el núcleo Rust (Tauri) esté conectado, estas estructuras son los DTO de los commands.

export type AssetClass = 'forex' | 'cfd' | 'stock' | 'future' | 'crypto'
export type Timeframe = 'tick' | 'm1' | 'm5' | 'm15' | 'm30' | 'h1' | 'h4' | 'd1' | 'w1' | 'mn'
export type DataStatus = 'downloading' | 'ready' | 'corrupt'
export type StrategyOrigin = 'builder' | 'improver' | 'optimizer' | 'import'
export type BuildKind = 'builder' | 'retester' | 'improver' | 'optimizer' | 'monte_carlo' | 'custom_project'
export type BuildStatus = 'queued' | 'running' | 'paused' | 'done' | 'error' | 'cancelled'
export type RobustnessTest =
  | 'monte_carlo' | 'wf_optimization' | 'wf_matrix'
  | 'spp' | 'optimization_profile' | 'oos_check' | 'mc_portfolio'
export type Verdict = 'pending' | 'running' | 'pass' | 'fail'
/** Dirección de la estrategia: compra (long) o venta (short). */
export type Direction = 'long' | 'short'
export type Platform = 'mql5' | 'ninjatrader' | 'tradestation' | 'multicharts' | 'jforex'
import type { RuleSummary } from './rule'
export type { RuleSummary }

export interface SymbolRec {
  id: number
  name: string
  assetClass: AssetClass
  exchange?: string
  tickSize: number
  pipSize: number
  commission: number
}

export interface DataFileRec {
  id: number
  symbolId: number
  timeframe: Timeframe
  storageKind: 'local_qfd' | 'imported_csv' | 'dukascopy' | 'yahoo' | 'mt5_ticks'
  compressedBytes: number
  nBars: number
  /** Ticks del dataset (0 o ausente en datasets de velas). */
  nTicks?: number
  /** Nombre del fichero original importado, si se conoce. */
  sourceName?: string | null
  dateFrom: number | null
  dateTo: number | null
  status: DataStatus
  createdAt: number
}

export interface Metrics {
  netProfit: number
  grossProfit: number
  profitFactor: number
  winRate: number
  maxDD: number
  rdd: number
  sharpe: number
  sortino: number
  zScore: number
  rSquared: number
  nTrades: number
  avgTrade: number
  wfe: number
  /** Sharpe/Sortino anualizados (base diaria, comparable con MT5). */
  sharpeAnual?: number
  sortinoAnual?: number
  /** MAE/MFE medios en % del precio de entrada. */
  maePct?: number
  mfePct?: number
  /** Costes totales de la corrida (R1.2); ausente/null en corridas antiguas. */
  totalCosts?: number | null
}

/** Desglose de costes de una operación o de una corrida (R1.2).
 *  Neto = bruto - (spread + slippage + comisión + swap). El swap lleva
 *  signo: negativo es ingreso del broker. */
export interface TradeCosts {
  grossProfit: number
  spread: number
  slippage: number
  commission: number
  swap: number
  total?: number
}

export interface BacktestRunRec {
  id: number
  strategyId: number
  dataFileId: number
  engineCfg: Record<string, unknown>
  buildId: number | null
  metrics: Metrics | null
  equity: number[] | null
  /** Fraccion de la serie que es out-of-sample (corte walk-forward). */
  oosFrac?: number | null
  /** Dataset del que salen las métricas (para etiquetar la ficha). */
  dataset?: {
    id: number | null
    timeframe: string | null
    storageKind: string | null
    sourceName: string | null
    dateFrom: number | null
    dateTo: number | null
    nBars: number | null
  } | null
  status: 'running' | 'done' | 'error' | 'cancelled'
}

/** Resumen comparable de una corrida (barras o ticks). */
export interface ResumenCorrida {
  nTrades: number
  netProfit: number
  maxDD: number
  winRate: number
  profitFactor: number
}

/** Comparación barras vs ticks de la misma estrategia y periodo. */
export interface ComparacionBarrasTicks {
  barras: ResumenCorrida
  ticks: ResumenCorrida
  diferenciaNeto: number
  diferenciaOperaciones: number
  texto: string
}

/** Resultado de probar una estrategia sobre los ticks reales importados. */
export interface TickBacktestResult {
  runId: number
  mode: 'ticks'
  symbol: string
  timeframe: string
  direction: Direction
  dataFileId: number
  nTicks: number
  nTicksDataset: number
  /** Fichero de ticks importado del que salen las cifras. */
  sourceName?: string | null
  nBars: number
  dateFromMs: number
  dateToMs: number
  metrics: Metrics
  equity: number[]
  trades: Array<Record<string, unknown> & { costs?: TradeCosts | null }>
  tradesTruncadas: boolean
  /** Desglose agregado de toda la corrida; null si no está disponible. */
  costes: TradeCosts | null
  posicionAbierta: {
    direction: Direction
    openTimeMs: number
    openPrice: number
    stopLoss: number
    takeProfit: number | null
  } | null
  comparacion: ComparacionBarrasTicks
  /** Velas previas usadas para calentar indicadores, como el historial de MT5. */
  calentamiento?: {
    velas: number
    desdeMs: number
    hastaMs: number
    fuente?: string | null
    aviso: string
  } | null
}

export interface StrategyRec {
  id: number
  name: string
  createdAt: number
  symbolId: number
  timeframe: Timeframe
  multiCharts: Array<{ symbolId: number; timeframe: Timeframe }>
  templateId: number | null
  /** Compra o venta; ausente en estrategias antiguas = compra. */
  direction?: Direction
  /** Regla común H5: dirección + 1..3 condiciones + salida. */
  rule?: RuleSummary
  origin: StrategyOrigin
  logic: unknown
  params: Record<string, unknown>
  status: 'active' | 'dirty' | 'archived'
  /** Score de robustez 0-100 asignado por el generador. */
  robustScore?: number | null
  problems: string[]
  symbol?: string     // presente cuando viene del núcleo Rust
  lastRun?: BacktestRunRec | null
}

export interface BuildRec {
  id: number
  kind: BuildKind
  config: Record<string, unknown>
  status: BuildStatus
  nPassed: number
  nTotal: number
  startedAt: number | null
  finishedAt: number | null
  resultSummary?: string | null
  parentBuildId: number | null
}

export interface TemplateRec {
  id: number
  name: string
  source: 'user' | 'built_in'
  logic: unknown
  createdAt: number
}

export interface WorkstepEvent {
  buildId: number
  level: 'info' | 'warn' | 'error'
  message: string
  ts: number
  progress?: number // 0..1
}