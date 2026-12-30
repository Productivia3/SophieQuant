import { useRef, useState } from 'react'
import type { ChartSeries, ChartTrade } from '../lib/api'
import { Button } from './Button'
import { HelpTip } from './HelpTip'

const OVERLAY_COLORS = [
  'var(--color-warning)', 'var(--chart-buy)', 'var(--color-accent)',
  'var(--chart-sell)', 'var(--color-success)',
]

function fechaHora(ts?: number | null): string {
  if (!ts) return '—'
  const d = new Date(ts * 1000)
  const p = (n: number) => String(n).padStart(2, '0')
  return `${d.getUTCFullYear()}-${p(d.getUTCMonth() + 1)}-${p(d.getUTCDate())} ${p(d.getUTCHours())}:${p(d.getUTCMinutes())}`
}
function fecha(ts?: number | null): string {
  return fechaHora(ts).slice(0, 10)
}
function precio(v?: number | null): string {
  if (v == null || !Number.isFinite(v)) return '—'
  return Math.abs(v) < 10 ? v.toFixed(5).replace('.', ',') : v.toFixed(2).replace('.', ',')
}
function dinero(v?: number | null): string {
  if (v == null || !Number.isFinite(v)) return '—'
  const s = Math.abs(v).toLocaleString('es-ES', { minimumFractionDigits: 2, maximumFractionDigits: 2 })
  return `${v < 0 ? '−' : '+'}${s} USD`
}

/**
 * Gráfico de operaciones de la ficha: velas reales (agregadas si son
 * muchas), flechas de compra/venta clicables, patrones e indicadores de
 * la regla, y explicación de la orden seleccionada en sencillo.
 */
// Grados de zoom: fracción del periodo visible. Jesús pidió varios grados
// y desplazamiento horizontal en vez de un único botón de acercar
// (2026-12-30): con años de velas, un solo acercamiento no dejaba ver el
// patrón ni recorrer el gráfico.
const NIVELES_ZOOM = [1, 1 / 2, 1 / 4, 1 / 8, 1 / 16]
const ETIQUETAS_ZOOM = ['Todo', 'Mitad', 'Cuarto', 'Octavo', 'Detalle']

export function StrategyTradesChart({ series }: { series: ChartSeries }) {
  const trades = series.trades ?? []
  const [sel, setSel] = useState(0)
  const [nivel, setNivel] = useState(0)
  const [desde, setDesde] = useState(0)
  const [overlayOn, setOverlayOn] = useState<Record<string, boolean>>({})
  const arrastre = useRef<{ x: number; desde: number; activo: boolean } | null>(null)
  const trade: ChartTrade | undefined = trades[Math.min(sel, Math.max(trades.length - 1, 0))]

  const n = series.candles.length
  const anchoVentana = Math.max(30, Math.min(n, Math.round(n * NIVELES_ZOOM[nivel])))
  const maxDesde = Math.max(0, n - anchoVentana)
  const desdeClamp = Math.max(0, Math.min(desde, maxDesde))
  const ventana = { desde: desdeClamp, hasta: Math.min(n, desdeClamp + anchoVentana) }

  function centrarEn(idx: number, ancho: number) {
    setDesde(Math.max(0, Math.min(idx - Math.floor(ancho / 2), Math.max(0, n - ancho))))
  }
  function cambiarNivel(nuevo: number) {
    const nivelClamp = Math.max(0, Math.min(NIVELES_ZOOM.length - 1, nuevo))
    const ancho = Math.max(30, Math.min(n, Math.round(n * NIVELES_ZOOM[nivelClamp])))
    setNivel(nivelClamp)
    // al acercar, la orden seleccionada queda en el centro; al alejar a
    // «Todo» se vuelve al periodo completo
    if (nivelClamp === 0) setDesde(0)
    else if (trade) centrarEn(trade.entryIdx ?? trade.idx, ancho)
  }

  if (series.candles.length === 0) {
    return (
      <p className="text-sm text-muted">
        Todavía no hay velas para dibujar: importa los datos de este símbolo
        en Datos y vuelve a la ficha.
      </p>
    )
  }

  const visibles = series.candles.slice(ventana.desde, ventana.hasta)
  const w = 1000
  const h = 340
  const pad = 14
  const lo = Math.min(...visibles.map(c => c.l))
  const hi = Math.max(...visibles.map(c => c.h))
  const span = hi - lo || 1
  const y = (v: number) => h - pad - ((v - lo) / span) * (h - pad * 2)
  const x = (idx: number) =>
    pad + ((idx - ventana.desde) / Math.max(visibles.length - 1, 1)) * (w - pad * 2)
  const bw = Math.max(1.4, (w - pad * 2) / visibles.length - 1.6)
  const oosIdx = series.oosFrom != null
    ? Math.round((1 - series.oosFrom) * (series.candles.length - 1)) : null
  const enVentana = (idx: number) => idx >= ventana.desde && idx < ventana.hasta

  function elegir(i: number) {
    setSel(i)
    // con zoom, Anterior/Siguiente y pulsar una flecha centran la ventana
    // en esa orden para no perderla de vista
    const t = trades[i]
    if (t && nivel > 0) centrarEn(t.entryIdx ?? t.idx, anchoVentana)
  }

  return (
    <div>
      <div className="mb-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted">
        <span><span aria-hidden className="text-[var(--chart-buy)]">▲</span> compra</span>
        <span><span aria-hidden className="text-[var(--chart-sell)]">▼</span> venta</span>
        <span><span aria-hidden className="text-[var(--color-warning)]">◆</span> patrón</span>
        {(series.overlays ?? []).map((o, i) => (
          <label key={o.key} className="flex cursor-pointer items-center gap-1">
            <input type="checkbox" checked={overlayOn[o.key] !== false}
              aria-label={`Mostrar ${o.label}`}
              onChange={e => setOverlayOn({ ...overlayOn, [o.key]: e.target.checked })} />
            <span aria-hidden className="inline-block h-0.5 w-4 rounded"
              style={{ background: OVERLAY_COLORS[i % OVERLAY_COLORS.length] }} />
            {o.label}
          </label>
        ))}
        <span className="ml-auto flex items-center gap-1">
          {trades.length} operaciones
          {series.bucketBars != null && series.bucketBars > 1
            && ` · cada vela agrupa ${series.bucketBars} barras`}
          {' '}· hora del servidor de MT5
          <HelpTip termId="oos" />
        </span>
      </div>

      <div className="mb-1 flex flex-wrap items-center gap-2 text-xs text-muted">
        <span>Zoom: <b className="text-text">{ETIQUETAS_ZOOM[nivel]}</b></span>
        <Button variant="secondary" size="sm" disabled={nivel <= 0}
          aria-label="Alejar el gráfico" onClick={() => cambiarNivel(nivel - 1)}>− Alejar</Button>
        <Button variant="secondary" size="sm" disabled={nivel >= NIVELES_ZOOM.length - 1}
          aria-label="Acercar el gráfico" onClick={() => cambiarNivel(nivel + 1)}>+ Acercar</Button>
        <Button variant="ghost" size="sm" disabled={nivel === 0}
          onClick={() => cambiarNivel(0)}>Ver todo</Button>
        {nivel > 0 && (
          <>
            <label className="flex items-center gap-2">
              Desplazar
              <input type="range" min={0} max={maxDesde} value={desdeClamp}
                aria-label="Desplazar el gráfico horizontalmente"
                onChange={e => setDesde(Number(e.target.value))} />
            </label>
            <span>o arrastra el gráfico a izquierda y derecha</span>
          </>
        )}
      </div>

      <svg viewBox={`0 0 ${w} ${h}`}
        className={`h-[340px] w-full touch-pan-y ${nivel > 0 ? 'cursor-grab active:cursor-grabbing' : ''}`}
        role="group"
        aria-label="Gráfico de velas con las operaciones de la estrategia"
        onPointerDown={e => {
          if (nivel === 0) return
          arrastre.current = { x: e.clientX, desde: desdeClamp, activo: false }
        }}
        onPointerMove={e => {
          const a = arrastre.current
          if (!a) return
          const dx = e.clientX - a.x
          if (!a.activo && Math.abs(dx) < 5) return
          if (!a.activo) {
            a.activo = true
            ;(e.currentTarget as SVGSVGElement).setPointerCapture(e.pointerId)
          }
          const rect = (e.currentTarget as SVGSVGElement).getBoundingClientRect()
          const velasPorPixel = anchoVentana / Math.max(rect.width, 1)
          setDesde(Math.max(0, Math.min(maxDesde, Math.round(a.desde - dx * velasPorPixel))))
        }}
        onPointerUp={() => { arrastre.current = null }}
        onPointerCancel={() => { arrastre.current = null }}>
        {[0, 1, 2, 3, 4].map(g => (
          <line key={g} x1={pad} x2={w - pad}
            y1={pad + (g * (h - pad * 2)) / 4} y2={pad + (g * (h - pad * 2)) / 4}
            stroke="var(--chart-grid)" strokeWidth={1} />
        ))}
        {oosIdx != null && enVentana(oosIdx) && (
          <>
            <rect x={x(oosIdx)} y={0} width={w - pad - x(oosIdx)} height={h}
              fill="var(--color-surface-raised)" opacity={0.75} />
            <line x1={x(oosIdx)} x2={x(oosIdx)} y1={0} y2={h}
              stroke="var(--color-border-input)" strokeWidth={1} strokeDasharray="5 4" />
            <text x={x(oosIdx) + 8} y={20} fontSize={13} fill="var(--color-text-muted)">
              Validación + holdout
            </text>
          </>
        )}
        {visibles.map((c, i) => {
          const idx = ventana.desde + i
          const up = c.c >= c.o
          const color = up ? 'var(--chart-up)' : 'var(--chart-down)'
          return (
            <g key={idx}>
              <line x1={x(idx)} x2={x(idx)} y1={y(c.h)} y2={y(c.l)}
                stroke={color} strokeWidth={1} />
              <rect x={x(idx) - bw / 2} width={bw}
                y={Math.min(y(c.o), y(c.c))}
                height={Math.max(1.5, Math.abs(y(c.o) - y(c.c)))} fill={color} />
            </g>
          )
        })}
        {(series.overlays ?? []).map((o, oi) => {
          if (overlayOn[o.key] === false) return null
          const pts: string[] = []
          o.points.forEach((v, i) => {
            if (v == null || !enVentana(i)) return
            pts.push(`${x(i).toFixed(1)},${y(v).toFixed(1)}`)
          })
          if (pts.length < 2) return null
          return (
            <polyline key={o.key} points={pts.join(' ')} fill="none"
              stroke={OVERLAY_COLORS[oi % OVERLAY_COLORS.length]}
              strokeWidth={1.6} opacity={0.95} vectorEffect="non-scaling-stroke" />
          )
        })}
        {trades.map((t, i) => {
          const entryIdx = t.entryIdx ?? t.idx
          const exitIdx = t.exitIdx ?? t.idx
          if (!enVentana(entryIdx) && !enVentana(exitIdx)) return null
          const compra = t.dir === 'buy'
          const color = compra ? 'var(--chart-buy)' : 'var(--chart-sell)'
          const seleccionada = i === sel
          const xe = x(entryIdx)
          const ye = y(t.entry)
          const xx = x(exitIdx)
          const yx = y(t.exit)
          return (
            <g key={t.id ?? i}>
              <line x1={xe} x2={xx} y1={ye} y2={yx} stroke={color}
                strokeWidth={seleccionada ? 2 : 1} opacity={seleccionada ? 0.95 : 0.5} />
              {(t.patterns ?? []).filter(p => enVentana(p.idx)).map(p => (
                <g key={p.name}>
                  <polygon
                    points={`${x(p.idx)},${y(series.candles[p.idx].h) - 26} ${x(p.idx) + 8},${y(series.candles[p.idx].h) - 15} ${x(p.idx)},${y(series.candles[p.idx].h) - 4} ${x(p.idx) - 8},${y(series.candles[p.idx].h) - 15}`}
                    fill="var(--color-warning)" />
                  {(seleccionada || trades.length <= 12 || nivel >= 2) && (
                    <text x={x(p.idx)} y={y(series.candles[p.idx].h) - 32}
                      textAnchor="middle" fontSize={nivel >= 2 ? 16 : 13} fontWeight={600}
                      fill="var(--color-warning)">{p.name}</text>
                  )}
                </g>
              ))}
              <g role="button" tabIndex={0}
                aria-label={`Operación ${i + 1}: ${compra ? 'compra' : 'venta'} del ${fecha(t.openTime)}, ${dinero(t.profit)}. Ver explicación`}
                className="cursor-pointer outline-none"
                onClick={() => elegir(i)}
                onKeyDown={e => {
                  if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); elegir(i) }
                }}>
                <circle cx={xe} cy={ye} r={13} fill="transparent" />
                <polygon
                  points={compra
                    ? `${xe},${ye + 12} ${xe - 9},${ye + 28} ${xe + 9},${ye + 28}`
                    : `${xe},${ye - 12} ${xe - 9},${ye - 28} ${xe + 9},${ye - 28}`}
                  fill={color} stroke={seleccionada ? 'var(--color-text)' : 'none'}
                  strokeWidth={seleccionada ? 1.6 : 0} />
              </g>
              <g role="button" tabIndex={0}
                aria-label={`Salida de la operación ${i + 1} del ${fecha(t.closeTime)}. Ver explicación`}
                className="cursor-pointer outline-none"
                onClick={() => elegir(i)}
                onKeyDown={e => {
                  if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); elegir(i) }
                }}>
                <circle cx={xx} cy={yx} r={12} fill="transparent" />
                <polygon
                  points={compra
                    ? `${xx},${yx - 12} ${xx - 9},${yx - 28} ${xx + 9},${yx - 28}`
                    : `${xx},${yx + 12} ${xx - 9},${yx + 28} ${xx + 9},${yx + 28}`}
                  fill={color} opacity={0.75}
                  stroke={seleccionada ? 'var(--color-text)' : 'none'}
                  strokeWidth={seleccionada ? 1.6 : 0} />
              </g>
            </g>
          )
        })}
      </svg>
      <div className="flex justify-between text-xs text-muted">
        <span>{fecha(visibles[0]?.t)}</span>
        <span>{fecha(visibles[visibles.length - 1]?.tEnd ?? visibles[visibles.length - 1]?.t)}</span>
      </div>

      {trade ? (
        <section aria-label="Operación seleccionada"
          className="mt-3 rounded-md border border-border bg-surface-raised p-3">
          <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
            <h3 className="text-sm font-semibold">
              Operación seleccionada · {trade.dir === 'buy' ? 'Compra' : 'Venta'}
            </h3>
            <span className="text-xs text-muted">
              {sel + 1} de {trades.length}
            </span>
            <span className={`ml-auto text-sm font-semibold ${(trade.profit ?? 0) >= 0 ? 'text-success' : 'text-danger'}`}>
              {dinero(trade.profit)}
            </span>
          </div>
          <p className="mt-1 text-sm">
            Entrada {fechaHora(trade.openTime)} · {precio(trade.entry)}
            {' '}· Salida {fechaHora(trade.closeTime)} · {precio(trade.exit)}
            {trade.exitReason ? ` · cerró por ${trade.exitReason}` : ''}
          </p>
          <p className="mt-2 text-xs font-semibold text-muted">
            Por qué se ejecutó esta orden
            {trade.signalTime ? ` (señal en la vela cerrada del ${fechaHora(trade.signalTime)}, entrada en la apertura siguiente)` : ''}
          </p>
          {trade.explanation && trade.explanation.length > 0 ? (
            <ul className="mt-1 space-y-1 text-sm">
              {trade.explanation.map(e => (
                <li key={e.label} className="flex flex-wrap gap-x-2">
                  <span aria-hidden className={e.active ? 'text-success' : 'text-danger'}>
                    {e.active ? '✓' : '✗'}
                  </span>
                  <b>{e.label}</b>
                  <span className="text-muted">— {e.detail}</span>
                  {e.trigger && (
                    <span className="text-xs font-semibold text-accent">dio la señal</span>
                  )}
                </li>
              ))}
            </ul>
          ) : (
            <p className="mt-1 text-sm text-muted">
              {trade.explanationNote
                ?? 'La explicación de esta operación no está disponible; no se inventan valores.'}
            </p>
          )}
          <p className="mt-2 text-xs text-muted">
            Stop {precio(trade.stopLoss)} · Objetivo {precio(trade.takeProfit)}
            {trade.exitManagement
              ? ` · stop ${String(trade.exitManagement.slAtrMult).replace('.', ',')}×ATR, objetivo ${trade.exitManagement.tpAtrMult > 0 ? `${String(trade.exitManagement.tpAtrMult).replace('.', ',')}×ATR` : 'sin objetivo'}, trailing ${trade.exitManagement.trailingAtrMult > 0 ? `${String(trade.exitManagement.trailingAtrMult).replace('.', ',')}×ATR` : 'apagado'}`
              : ''}
            {trade.atr != null ? ` · ATR en la señal ${precio(trade.atr)}` : ''}
          </p>
          <div className="mt-3 flex flex-wrap gap-2">
            <Button variant="secondary" size="sm" disabled={sel <= 0}
              onClick={() => elegir(sel - 1)}>Anterior</Button>
            <Button variant="secondary" size="sm" disabled={sel >= trades.length - 1}
              onClick={() => elegir(sel + 1)}>Siguiente</Button>
            <Button variant="secondary" size="sm"
              disabled={nivel >= NIVELES_ZOOM.length - 1}
              onClick={() => cambiarNivel(nivel + 1)}>Acercar</Button>
            <Button variant="ghost" size="sm" disabled={nivel === 0}
              onClick={() => cambiarNivel(0)}>Ver todo</Button>
          </div>
        </section>
      ) : (
        <p className="mt-3 text-sm text-muted">
          Esta estrategia no hizo ninguna operación en el periodo probado,
          así que no hay órdenes que explicar.
        </p>
      )}
    </div>
  )
}
