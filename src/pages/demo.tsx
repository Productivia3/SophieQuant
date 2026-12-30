import { useEffect, useRef, useState } from 'react'
import { FlaskConical, Import } from 'lucide-react'
import { Page } from '../components/Page'
import { Button } from '../components/Button'
import { EmptyState } from '../components/EmptyState'
import { api, type DemoSummaryRow } from '../lib/api'
import { fmtMoney, fmtNum } from '../lib/utils'

/**
 * Seguimiento demo automático (H8): el EA escribe solo su registro en
 * MQL5/Files/SophieQuant/demo.csv y aquí se importa ese fichero.
 * Nada de registro manual ni datos de cuenta.
 */
export function S27Demo() {
  const [rows, setRows] = useState<DemoSummaryRow[] | null>(null)
  const [busy, setBusy] = useState(false)
  const [msg, setMsg] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const fileRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    api.listDemoSummary().then(setRows).catch(e => {
      setRows([])
      setError(e instanceof Error ? e.message : String(e))
    })
  }, [])

  async function importar() {
    if (busy) return
    setError(null); setMsg(null)
    if (!api.isDesktop()) {
      fileRef.current?.click()
      return
    }
    setBusy(true)
    try {
      const path = await api.pickDemoLogFile()
      if (!path) return
      const r = await api.importDemoLogFromPath(path)
      setRows(r.resumen)
      setMsg(`Registro importado: ${r.nuevos} eventos nuevos, ${r.repetidos} ya conocidos` +
        (r.descartadas ? `, ${r.descartadas} líneas descartadas.` : '.'))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  async function importarTexto(file: File) {
    setBusy(true); setError(null); setMsg(null)
    try {
      const r = await api.importDemoLogText(await file.text())
      setRows(r.resumen)
      setMsg(`Registro importado: ${r.nuevos} eventos nuevos, ${r.repetidos} ya conocidos` +
        (r.descartadas ? `, ${r.descartadas} líneas descartadas.` : '.'))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Page title="Seguimiento demo" icon={<FlaskConical aria-hidden size={16} />}
      actions={
        <Button variant="primary" size="sm" loading={busy} onClick={() => void importar()}>
          <Import size={14} aria-hidden /> Importar registro de MT5
        </Button>
      }>
      <input ref={fileRef} type="file" accept=".csv,text/csv" className="hidden"
        aria-label="Elegir registro demo"
        onChange={e => {
          const f = e.target.files?.[0]
          if (f) void importarTexto(f)
          e.target.value = ''
        }} />
      <div className="mx-auto max-w-4xl space-y-4 p-4">
        <section className="rounded-md border border-border bg-surface p-3 text-sm text-muted">
          <h2 className="mb-1 text-sm font-semibold text-text">Sin registro manual</h2>
          <p>
            Todos los EA exportados escriben sus aperturas, cierres y rechazos en
            un único fichero común,
            <span className="font-mono text-text"> MQL5/Files/SophieQuant/demo.csv</span>,
            cada línea con su magic. Si MT5 corre en un VPS, descarga ese único
            fichero a este ordenador, pulsa «Importar registro de MT5» y el
            resumen se separa por estrategia filtrando por magic. Puedes
            reimportar el mismo fichero cada semana: solo se añade lo nuevo.
            No se guarda ningún dato de cuenta.
          </p>
          <p className="mt-1">
            Si el EA ya estaba puesto en demo antes de esta versión, vuelve a
            exportarlo, compílalo y sustitúyelo en el gráfico para que empiece
            a escribir su registro.
          </p>
        </section>

        {msg && <p className="text-sm text-muted" role="status">{msg}</p>}
        {error && <p className="text-sm text-danger" role="alert">{error}</p>}

        {!rows ? (
          <p className="text-sm text-muted">Cargando seguimiento…</p>
        ) : rows.length === 0 ? (
          <EmptyState title="Todavía no hay registro demo importado"
            hint="Cuando los EA operen en demo, importa el demo.csv común y aquí verás operaciones, beneficio y avisos por estrategia." />
        ) : (
          <div className="space-y-3">
            {rows.map(r => (
              <section key={r.magic} className="rounded-md border border-border bg-surface p-3">
                <h2 className="text-sm font-semibold text-text">{r.nombre}</h2>
                <p className="text-xs text-muted">
                  {r.simbolo} {r.timeframe} · magic {r.magic}
                  {r.ultimaEpoch > 0 &&
                    ` · última actividad ${new Date(r.ultimaEpoch * 1000).toLocaleString('es-ES')}`}
                </p>
                <dl className="mt-2 grid grid-cols-2 gap-2 text-sm sm:grid-cols-4">
                  <div>
                    <dt className="text-xs text-muted">Operaciones cerradas</dt>
                    <dd className="font-mono text-text">{r.cerradas}
                      {r.abiertas > 0 && <span className="text-muted"> ({r.abiertas} abierta{r.abiertas > 1 ? 's' : ''})</span>}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-xs text-muted">Beneficio neto demo</dt>
                    <dd className={`font-mono ${r.beneficioNeto >= 0 ? 'text-success' : 'text-danger'}`}>
                      {fmtMoney(r.beneficioNeto)}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-xs text-muted">Ganadoras</dt>
                    <dd className="font-mono text-text">
                      {r.cerradas ? `${r.ganadoras} de ${r.cerradas}` : '—'}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-xs text-muted">Drawdown cerrado</dt>
                    <dd className="font-mono text-text">{fmtMoney(r.drawdownCerrado)}</dd>
                  </div>
                </dl>
                <p className="mt-1 text-xs text-muted">
                  El drawdown es el de la curva de beneficio ya cerrado; no ve
                  el flotante mientras una operación está abierta.
                </p>
                {r.esperado && (
                  <p className="mt-2 text-sm text-muted">
                    En el backtest hizo {fmtMoney(r.esperado.beneficioNetoBacktest)} en{' '}
                    {r.esperado.operacionesBacktest} operaciones
                    {r.esperado.beneficioPorOperacion != null &&
                      <> ({fmtMoney(r.esperado.beneficioPorOperacion)} por operación)</>},
                    con drawdown máximo del {fmtNum(r.esperado.maxDdBacktest, 1)} %.
                    Comparar sirve para detectar que algo va mal, no promete que
                    la demo repita el pasado.
                  </p>
                )}
                {r.rechazos > 0 && (
                  <p className="mt-2 text-sm text-warning">
                    {r.rechazos} rechazo{r.rechazos > 1 ? 's' : ''} del broker registrado{r.rechazos > 1 ? 's' : ''}.
                  </p>
                )}
                {r.avisos.length > 0 && (
                  <ul className="mt-1 list-disc pl-5 text-xs text-muted">
                    {r.avisos.map((a, i) => <li key={i}>{a}</li>)}
                  </ul>
                )}
              </section>
            ))}
          </div>
        )}
      </div>
    </Page>
  )
}
