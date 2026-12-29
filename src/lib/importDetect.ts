// Detección del símbolo desde el nombre del fichero exportado de MT5.
//
// Jesús (2026-12-29): al importar no debe tener que elegir símbolo ni
// temporalidad a mano, porque puede equivocarse. MT5 pone el símbolo en el
// nombre (GBPUSD_202601020001_202612242159.csv, GBPUSD_H1_...csv) y la
// temporalidad de barras ya la detecta el motor del intervalo entre velas.
// Solo si el nombre no deja claro el símbolo se le pide que elija.

export interface SymbolDetection {
  /** Nombre del símbolo conocido detectado, o null si no está claro. */
  symbol: string | null
  /** Candidato leído del nombre que no existe en la app (p. ej. XAUUSD). */
  candidate: string | null
  /** El nombre menciona más de un símbolo conocido: hay que elegir. */
  ambiguous: boolean
}

const TIMEFRAMES = new Set([
  'M1', 'M2', 'M3', 'M4', 'M5', 'M6', 'M10', 'M12', 'M15', 'M20', 'M30',
  'H1', 'H2', 'H3', 'H4', 'H6', 'H8', 'H12', 'D1', 'W1', 'MN1',
])

/** Nombre base sin ruta ni extensión, en mayúsculas. */
function baseName(fileName: string): string {
  const base = fileName.split(/[\\/]/).pop() ?? fileName
  return base.replace(/\.[^.]*$/, '').toUpperCase()
}

/**
 * Detecta el símbolo de un fichero entre los símbolos que existen en la app.
 *
 * Acepta el nombre tal cual de MT5 y los sufijos típicos de broker:
 * GBPUSD_2026..., GBPUSD_H1_..., GBPUSD.r_2026..., GBPUSDm_H1...,
 * GBPUSD.pro_... Si el nombre menciona dos símbolos conocidos, o ninguno,
 * devuelve symbol=null para que la pantalla pida elección explicándolo.
 */
export function detectSymbolFromFileName(
  fileName: string,
  knownSymbols: string[],
): SymbolDetection {
  const base = baseName(fileName)
  const known = [...knownSymbols]
    .map(s => s.toUpperCase())
    .sort((a, b) => b.length - a.length)

  const found = new Set<string>()
  for (const symbol of known) {
    let from = 0
    for (;;) {
      const i = base.indexOf(symbol, from)
      if (i < 0) break
      const before = i === 0 ? '' : base[i - 1]
      const after = base[i + symbol.length] ?? ''
      // Antes debe haber inicio o separador; después, separador, fin, o un
      // sufijo corto de broker pegado (GBPUSDm, GBPUSDpro) seguido de
      // separador. Así EURUSD no se detecta dentro de otra palabra larga.
      const beforeOk = before === '' || !/[A-Z0-9]/.test(before)
      const rest = base.slice(i + symbol.length)
      const suffix = rest.match(/^[A-Z]{1,4}(?=[_.\- ]|$)/)
      const afterOk = after === '' || !/[A-Z0-9]/.test(after) || suffix != null
      if (beforeOk && afterOk) found.add(symbol)
      from = i + symbol.length
    }
  }

  if (found.size === 1) {
    return { symbol: [...found][0], candidate: null, ambiguous: false }
  }
  if (found.size > 1) {
    return { symbol: null, candidate: null, ambiguous: true }
  }

  // Ningún símbolo conocido: si el primer trozo parece un símbolo (letras,
  // no una temporalidad ni una palabra genérica), se nombra en el aviso para
  // que se entienda que ese símbolo aún no existe en la app.
  const first = base.split(/[_\-. ]+/).filter(Boolean)[0] ?? ''
  const generic = new Set(['DATOS', 'DATA', 'TICKS', 'BARRAS', 'HISTORICO', 'EXPORT', 'MT5'])
  const candidate =
    /^[A-Z]{3,10}$/.test(first) && !TIMEFRAMES.has(first) && !generic.has(first)
      ? first
      : null
  return { symbol: null, candidate, ambiguous: false }
}
