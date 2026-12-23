// rule.ts — espejo en la interfaz de la regla común del motor (H5).
// Una estrategia = dirección (compra/venta) + 1 a 3 condiciones de entrada
// del catálogo + gestión de salida (stop/objetivo/trailing, que no cuentan
// en el máximo de 3). La validación que manda es la del núcleo Rust; esto
// solo evita ofrecer en pantalla lo que el motor va a rechazar.

import type { Direction } from './types'

export const MAX_CONDICIONES = 3

export type ConditionRec = { kind: string; [campo: string]: string | number }

export interface ExitRec {
  slAtrMult: number
  tpAtrMult: number
  trailingAtrMult: number
}

export interface RuleRec {
  direction: Direction
  conditions: ConditionRec[]
  exit: ExitRec
}

/** Resumen que devuelve el núcleo para la ficha y el editor. */
export interface RuleSummary {
  direction: Direction
  summary: string
  nConditions: number
  maxConditions: number
  conditions: Array<{
    kind: string
    label: string
    description: string
    params: number[]
    condition: ConditionRec
  }>
  exit: ExitRec
  rule: RuleRec
  error?: string
}

export interface ParamMeta {
  field: string
  label: string
  min: number
  max: number
  step: number
}

export interface CatalogEntry {
  /** Clave única en el selector (los patrones comparten kind «pattern»). */
  key: string
  label: string
  description: string
  condition: ConditionRec
  params: ParamMeta[]
}

const PATRONES: Array<{ name: string; label: string; description: string; polaridad: 'alcista' | 'bajista' | 'neutro' }> = [
  { name: 'doji', label: 'Doji', description: 'Vela de indecisión: abre y cierra casi al mismo precio.', polaridad: 'neutro' },
  { name: 'hammer', label: 'Martillo', description: 'Mecha inferior larga: los vendedores empujaron y los compradores recuperaron el precio.', polaridad: 'alcista' },
  { name: 'shooting_star', label: 'Estrella fugaz', description: 'Mecha superior larga: los compradores empujaron y los vendedores recuperaron el precio.', polaridad: 'bajista' },
  { name: 'bullish_engulfing', label: 'Engulfing alcista', description: 'Una vela alcista envuelve por completo el cuerpo de la vela bajista anterior.', polaridad: 'alcista' },
  { name: 'bearish_engulfing', label: 'Engulfing bajista', description: 'Una vela bajista envuelve por completo el cuerpo de la vela alcista anterior.', polaridad: 'bajista' },
  { name: 'bullish_harami', label: 'Harami alcista', description: 'Vela pequeña dentro del cuerpo de la vela bajista anterior: la caída se frena.', polaridad: 'alcista' },
  { name: 'bearish_harami', label: 'Harami bajista', description: 'Vela pequeña dentro del cuerpo de la vela alcista anterior: la subida se frena.', polaridad: 'bajista' },
  { name: 'morning_star', label: 'Morning star', description: 'Tres velas: caída, pausa pequeña y recuperación alcista fuerte.', polaridad: 'alcista' },
  { name: 'evening_star', label: 'Evening star', description: 'Tres velas: subida, pausa pequeña y caída bajista fuerte.', polaridad: 'bajista' },
  { name: 'piercing_line', label: 'Piercing line', description: 'Vela alcista que abre bajo el mínimo anterior y cierra por encima de la mitad de su cuerpo.', polaridad: 'alcista' },
  { name: 'dark_cloud_cover', label: 'Dark cloud cover', description: 'Vela bajista que abre sobre el máximo anterior y cierra por debajo de la mitad de su cuerpo.', polaridad: 'bajista' },
]

const INDICADORES: CatalogEntry[] = [
  {
    key: 'ma_cross', label: 'Cruce de medias',
    description: 'Entra cuando la media rápida cruza a la lenta en el sentido de la estrategia.',
    condition: { kind: 'ma_cross', fast: 20, slow: 50 },
    params: [
      { field: 'fast', label: 'Media rápida', min: 2, max: 400, step: 1 },
      { field: 'slow', label: 'Media lenta', min: 3, max: 400, step: 1 },
    ],
  },
  {
    key: 'price_vs_ema', label: 'Precio frente a EMA',
    description: 'Filtro de tendencia: el precio está del lado correcto de su media.',
    condition: { kind: 'price_vs_ema', period: 50 },
    params: [{ field: 'period', label: 'Periodo EMA', min: 2, max: 400, step: 1 }],
  },
  {
    key: 'price_vs_sma', label: 'Precio frente a SMA',
    description: 'Filtro de tendencia: el precio está del lado correcto de su media.',
    condition: { kind: 'price_vs_sma', period: 50 },
    params: [{ field: 'period', label: 'Periodo SMA', min: 2, max: 400, step: 1 }],
  },
  {
    key: 'rsi_reversion', label: 'RSI de reversión',
    description: 'Entra cuando el RSI sale de la zona extrema contraria a la estrategia.',
    condition: { kind: 'rsi_reversion', period: 14, low: 30, high: 70 },
    params: [
      { field: 'period', label: 'Periodo RSI', min: 2, max: 100, step: 1 },
      { field: 'low', label: 'Nivel bajo', min: 1, max: 98, step: 1 },
      { field: 'high', label: 'Nivel alto', min: 2, max: 99, step: 1 },
    ],
  },
  {
    key: 'macd_cross', label: 'Cruce MACD',
    description: 'Entra cuando la línea MACD cruza a su señal en el sentido de la estrategia.',
    condition: { kind: 'macd_cross', fast: 12, slow: 26, signal: 9 },
    params: [
      { field: 'fast', label: 'EMA rápida', min: 2, max: 100, step: 1 },
      { field: 'slow', label: 'EMA lenta', min: 3, max: 200, step: 1 },
      { field: 'signal', label: 'Señal', min: 2, max: 100, step: 1 },
    ],
  },
  {
    key: 'cci_reversion', label: 'CCI de reversión',
    description: 'Entra cuando el CCI recupera el nivel extremo contrario a la estrategia.',
    condition: { kind: 'cci_reversion', period: 14, low: -100, high: 100 },
    params: [
      { field: 'period', label: 'Periodo CCI', min: 5, max: 100, step: 1 },
      { field: 'low', label: 'Nivel bajo', min: -300, max: 299, step: 5 },
      { field: 'high', label: 'Nivel alto', min: -299, max: 300, step: 5 },
    ],
  },
  {
    key: 'breakout', label: 'Ruptura de ventana',
    description: 'Entra cuando el cierre rompe el extremo de la ventana en el sentido de la estrategia.',
    condition: { kind: 'breakout', lookback: 20 },
    params: [{ field: 'lookback', label: 'Velas de ventana', min: 5, max: 200, step: 1 }],
  },
  {
    key: 'atr_volatility', label: 'Volatilidad ATR',
    description: 'Filtro: solo opera cuando la volatilidad (ATR) está por encima de su propia media.',
    condition: { kind: 'atr_volatility', period: 14, lookback: 50 },
    params: [
      { field: 'period', label: 'Periodo ATR', min: 5, max: 100, step: 1 },
      { field: 'lookback', label: 'Velas de la media', min: 5, max: 200, step: 1 },
    ],
  },
]

/** Catálogo utilizable en una dirección: 8 indicadores + 6 patrones. */
export function catalogo(dir: Direction): CatalogEntry[] {
  const patrones = PATRONES
    .filter(p => p.polaridad === 'neutro'
      || (dir === 'long' && p.polaridad === 'alcista')
      || (dir === 'short' && p.polaridad === 'bajista'))
    .map(p => ({
      key: `pattern:${p.name}`,
      label: `Patrón: ${p.label}`,
      description: p.description,
      condition: { kind: 'pattern', pattern: p.name } as ConditionRec,
      params: [] as ParamMeta[],
    }))
  return [...INDICADORES, ...patrones]
}

export function metaDe(cond: ConditionRec): CatalogEntry | undefined {
  const key = cond.kind === 'pattern' ? `pattern:${cond.pattern}` : cond.kind
  return [...INDICADORES, ...catalogo('long'), ...catalogo('short')]
    .find(e => e.key === key)
}

export function etiquetaCondicion(cond: ConditionRec): string {
  switch (cond.kind) {
    case 'ma_cross': return `Cruce de medias ${cond.fast}/${cond.slow}`
    case 'price_vs_ema': return `Precio frente a EMA ${cond.period}`
    case 'price_vs_sma': return `Precio frente a SMA ${cond.period}`
    case 'rsi_reversion': return `RSI ${cond.period} (${cond.low}/${cond.high})`
    case 'macd_cross': return `MACD ${cond.fast}/${cond.slow}/${cond.signal}`
    case 'cci_reversion': return `CCI ${cond.period} (${cond.low}/${cond.high})`
    case 'breakout': return `Ruptura de ${cond.lookback} velas`
    case 'atr_volatility': return `Volatilidad ATR ${cond.period} sobre su media de ${cond.lookback}`
    case 'pattern': return PATRONES.find(p => p.name === cond.pattern)?.label ?? 'Patrón'
    default: return cond.kind
  }
}

export function resumenRegla(rule: RuleRec): string {
  const dir = rule.direction === 'short' ? 'Venta' : 'Compra'
  return `${rule.conditions.map(etiquetaCondicion).join(' + ')} · ${dir}`
}

export function resumenDesdeRegla(rule: RuleRec): RuleSummary {
  return {
    direction: rule.direction,
    summary: resumenRegla(rule),
    nConditions: rule.conditions.length,
    maxConditions: MAX_CONDICIONES,
    conditions: rule.conditions.map(c => ({
      kind: c.kind,
      label: etiquetaCondicion(c),
      description: metaDe(c)?.description ?? '',
      params: Object.entries(c)
        .filter(([k, v]) => k !== 'kind' && typeof v === 'number')
        .map(([, v]) => v as number),
      condition: c,
    })),
    exit: rule.exit,
    rule,
  }
}

/** Validación de pantalla; la del núcleo Rust es la que manda al guardar. */
export function validarRegla(rule: RuleRec): string | null {
  if (rule.conditions.length === 0) {
    return 'La estrategia necesita al menos 1 condición de entrada.'
  }
  if (rule.conditions.length > MAX_CONDICIONES) {
    return `Máximo ${MAX_CONDICIONES} condiciones de entrada por estrategia: con más, la estrategia se ajusta demasiado al pasado y opera muy poco.`
  }
  const tipos = rule.conditions.map(c => (c.kind === 'pattern' ? `pattern:${c.pattern}` : c.kind))
  if (new Set(tipos).size !== tipos.length) {
    return 'Hay dos condiciones del mismo tipo: la segunda no aporta una idea distinta. Quita una.'
  }
  for (const cond of rule.conditions) {
    if (cond.kind === 'pattern') {
      const p = PATRONES.find(x => x.name === cond.pattern)
      if (p && p.polaridad !== 'neutro'
        && ((rule.direction === 'long' && p.polaridad === 'bajista')
          || (rule.direction === 'short' && p.polaridad === 'alcista'))) {
        return `El patrón ${p.label} no tiene sentido en una estrategia de ${rule.direction === 'short' ? 'venta' : 'compra'}.`
      }
    }
  }
  return null
}

/** Regla de ejemplo del navegador: 1..3 condiciones según la estrategia. */
export function reglaSeed(id: number, dir: Direction): RuleRec {
  const patron = dir === 'short' ? 'evening_star' : 'morning_star'
  const combos: ConditionRec[][] = [
    [{ kind: 'ma_cross', fast: 20, slow: 50 }],
    [
      { kind: 'price_vs_ema', period: 50 },
      { kind: 'pattern', pattern: patron },
    ],
    [
      { kind: 'macd_cross', fast: 12, slow: 26, signal: 9 },
      { kind: 'rsi_reversion', period: 14, low: 30, high: 70 },
      { kind: 'atr_volatility', period: 14, lookback: 50 },
    ],
  ]
  return {
    direction: dir,
    conditions: combos[id % combos.length],
    exit: { slAtrMult: 2, tpAtrMult: 3, trailingAtrMult: 0 },
  }
}
