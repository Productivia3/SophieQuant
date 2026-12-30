import { useEffect, useMemo, useRef, useState } from 'react'
import { useSearchParams } from 'react-router-dom'
import { BookOpen, Search } from 'lucide-react'
import { Page } from '../components/Page'
import { glossary } from '../lib/glossary'

const flujo = [
  {
    titulo: '1. Diseñar',
    texto: 'En el Constructor eliges símbolo y timeframe y pulsas «Generar estrategias». Todo lo demás viene ya decidido con valores seguros: máximo 3 condiciones de entrada por estrategia, filtros razonables y robustez estricta activada. Las opciones avanzadas están ahí si las quieres, pero no hace falta tocarlas.',
  },
  {
    titulo: '2. Probar',
    texto: 'El motor prueba cada candidata sobre tus datos históricos, primero en velas y, si importaste ticks de MT5, también tick a tick con el precio real de compra y venta. Los costes (spread, slippage, comisión y swap) se descuentan siempre: el beneficio que ves ya es neto.',
  },
  {
    titulo: '3. Veredicto',
    texto: 'En la ficha, «Operaciones sobre el gráfico» dibuja las velas con flechas de compra y venta, patrones e indicadores de la regla; al pulsar una flecha ves por qué se ejecutó esa orden, con los valores de cada condición. El veredicto de robustez dice si la estrategia aguanta fuera de los datos con los que se buscó. Sin evidencia nunca hay aprobado: una estrategia sin operaciones o sin tramo de validación no pasa, aunque el beneficio parezca bonito. Si una estrategia ya no te sirve, «Eliminar» en su fila del Banco o en su ficha la borra con sus corridas y veredictos, tras confirmar; en el Banco también puedes marcar varias con las casillas y eliminarlas de una vez; tus datos importados y el .mq5 ya guardado fuera no se tocan.',
  },
  {
    titulo: '4. Exportar',
    texto: 'Exportar genera el código del EA para MetaTrader 5 con su identidad: número mágico propio, símbolo y timeframe esperados y huella de la estrategia. Con el botón «Guardar .mq5» lo guardas directamente como archivo, sin copiar y pegar; luego lo compilas en MetaEditor y lo pruebas en el Strategy Tester con ticks reales antes de fiarte.',
  },
  {
    titulo: '5. Demo',
    texto: 'La última prueba es la cuenta Demo: 8 semanas siguiendo varias estrategias distintas para ver si diseñar y seguirlas resulta sencillo en el uso real. Las 50 operaciones por estrategia son evidencia estadística aparte y no bloquean el cierre de esas 8 semanas. Nada de esto promete rentabilidad. El registro es automático: todos los EA escriben en un único MQL5/Files/SophieQuant/demo.csv con su magic en cada línea; si MT5 corre en un VPS descargas ese fichero y en «Seguimiento demo» lo importas para ver operaciones, beneficio y avisos por estrategia, sin apuntar nada a mano y sin datos de cuenta. Reimportar el mismo fichero cada semana solo añade lo nuevo.',
  },
]

const metricas = glossary.filter(t => t.good)

export function S26Docs() {
  const [params] = useSearchParams()
  const termino = params.get('termino')
  const [query, setQuery] = useState('')
  const rootRef = useRef<HTMLDivElement>(null)

  const visible = useMemo(() => {
    const q = query.trim().toLowerCase()
    if (!q) return glossary
    return glossary.filter(t =>
      t.term.toLowerCase().includes(q) || t.short.toLowerCase().includes(q))
  }, [query])

  // Aterrizaje desde el «ver más» de la ayuda contextual: al término exacto.
  useEffect(() => {
    if (!termino) return
    setQuery('')
    const el = rootRef.current?.querySelector(`#doc-${CSS.escape(termino)}`)
    el?.scrollIntoView({ block: 'start' })
  }, [termino])

  const irA = (id: string) => {
    rootRef.current?.querySelector(`#${CSS.escape(id)}`)?.scrollIntoView({ block: 'start' })
  }

  return (
    <Page title="Documentación" icon={<BookOpen aria-hidden size={16} />}>
      <div ref={rootRef} className="mx-auto max-w-3xl space-y-6 p-4">
        <p className="text-sm text-muted">
          Todo lo técnico explicado en sencillo, sin dar por sabida la jerga.
          Nada de lo que sigue promete rentabilidad: una estrategia que ganó en
          el pasado puede perder en el futuro, y por eso existe el veredicto de
          robustez y la prueba en Demo.
        </p>

        <nav aria-label="Índice de la documentación" className="flex flex-wrap gap-2 text-sm">
          {[
            ['doc-flujo', 'El flujo completo'],
            ['doc-metricas', 'Qué es bueno y qué es malo'],
            ['doc-veredicto', 'Leer el veredicto'],
            ['doc-exportar', 'Exportar a MT5'],
            ['doc-glosario', 'Glosario'],
          ].map(([id, label]) => (
            <button key={id} type="button" onClick={() => irA(id)}
              className="rounded-pill border border-border bg-surface px-2.5 py-1 text-muted hover:text-text">
              {label}
            </button>
          ))}
        </nav>

        <section id="doc-flujo" className="scroll-mt-4">
          <h2 className="mb-2 text-base font-semibold">El flujo completo</h2>
          <div className="space-y-3">
            {flujo.map(p => (
              <div key={p.titulo} className="rounded-md border border-border bg-surface p-3">
                <h3 className="text-sm font-semibold">{p.titulo}</h3>
                <p className="mt-1 text-sm text-muted">{p.texto}</p>
              </div>
            ))}
          </div>
        </section>

        <section id="doc-metricas" className="scroll-mt-4">
          <h2 className="mb-2 text-base font-semibold">Qué es bueno y qué es malo en cada métrica</h2>
          <div className="overflow-x-auto qf-scroll rounded-md border border-border">
            <table className="w-full min-w-[560px] text-sm">
              <thead>
                <tr className="bg-surface text-left text-xs text-muted">
                  <th className="px-3 py-2 font-medium">Métrica</th>
                  <th className="px-3 py-2 font-medium">Cómo leerla</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {metricas.map(t => (
                  <tr key={t.id}>
                    <td className="px-3 py-2 font-medium">{t.term}</td>
                    <td className="px-3 py-2 text-muted">{t.good}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <p className="mt-2 text-xs text-muted">
            Ninguna métrica sola decide. Una estrategia interesante combina PF
            decente, Max DD soportable, suficientes operaciones y veredicto de
            robustez aprobado.
          </p>
        </section>

        <section id="doc-veredicto" className="scroll-mt-4 rounded-md border border-border bg-surface p-3">
          <h2 className="mb-2 text-base font-semibold">Cómo leer el veredicto de robustez</h2>
          <div className="space-y-2 text-sm text-muted">
            <p>
              Los datos se reparten en tres tramos: entrenamiento (50 %), donde se
              busca; validación (30 %), donde se comprueba; y holdout final
              (20 %), que no se usa para buscar ni para elegir. El veredicto son
              cinco puertas explicables: si una falla, lo dice en sencillo y no
              hay aprobado.
            </p>
            <p>
              <b className="text-text">¿Por qué a veces no se guarda ninguna estrategia?</b>{' '}
              Porque con la robustez estricta activada solo se guardan las que
              pasan todos los criterios: validación rentable con al menos 30
              operaciones, WFE de al menos el 50 %, Monte Carlo 6/6, SPP
              aprobado y perfil sin picos puntuales. Si ninguna cumple, no se
              guarda ninguna. No es que la app falle: es que ninguna candidata
              demostró aguantar fuera de muestra, y guardar la «menos mala»
              sería hacerse trampas.
            </p>
            <p>
              Ojo con las comparaciones múltiples: si pruebas miles de
              estrategias, alguna parecerá buena por pura suerte. Por eso el
              holdout no se toca y la Demo va al final.
            </p>
          </div>
        </section>

        <section id="doc-exportar" className="scroll-mt-4 rounded-md border border-border bg-surface p-3">
          <h2 className="mb-2 text-base font-semibold">Exportar a MT5 y compilar en MetaEditor</h2>
          <ol className="list-decimal space-y-1.5 pl-5 text-sm text-muted">
            <li>En Exportar, elige la estrategia y genera el código. Revisa la identidad: número mágico, símbolo y timeframe esperados y huella.</li>
            <li>Pulsa «Guardar .mq5» y guarda el archivo en la carpeta de expertos de tu MT5, sin copiar y pegar. El nombre ya lleva estrategia, símbolo, timeframe y compra o venta.</li>
            <li>Ábrelo en MetaEditor y compila: debe dar 0 errores. Anota cualquier aviso y pásalo antes de seguir.</li>
            <li>Colócalo en el símbolo y timeframe indicados, con los inputs por defecto. Si tu broker usa sufijo (por ejemplo <span className="font-mono">GBPUSD.r</span>), ajusta el símbolo esperado al nombre exacto. No lo coloques dos veces en el mismo símbolo: compartirían número mágico.</li>
            <li>Strategy Tester con ticks reales, mismo periodo y balance inicial que el backtest, y Retrasos a 0 ms para comparar con «Probar sobre ticks»: con 500 ms MT5 ejecuta medio segundo tarde. Margen de paridad aprobado: mismas operaciones y diferencia de beneficio de hasta 2 USD por operación, por los costes supuestos.</li>
            <li>Al leer el informe, «posiciones largas/cortas» puede contar tratos de compra y venta, incluidos los cierres de una estrategia que solo compra. Cuenta aperturas, no tratos, al compararlo con SophieQuant.</li>
            <li>«Probar sobre ticks» calienta los indicadores con las velas anteriores al periodo de ticks, sin operar en ese tramo, como MT5 usa su historial previo. El resultado dice cuántas velas usó; si no hay, avisa.</li>
            <li>Guarda el informe del Tester anonimizado, con broker, zona horaria del servidor y especificación del símbolo, para cerrar la paridad con MT5.</li>
            <li>Las horas que ves en SophieQuant son hora del servidor de MT5, la misma que muestra MetaTrader (en tu caso, una hora por delante de Madrid en invierno). No hay que cambiar nada en MT5: es SophieQuant quien se adapta a esa hora para que las velas coincidan.</li>
          </ol>
          <p className="mt-2 text-sm text-muted">
            El EA solo gestiona posiciones con su número mágico: las manuales y
            las de otros EA se ignoran. Si el broker rechaza una orden, queda
            registrado con su motivo en el diario de MT5.
          </p>
        </section>

        <section id="doc-glosario" className="scroll-mt-4">
          <h2 className="mb-2 text-base font-semibold">Glosario</h2>
          <label className="mb-3 flex items-center gap-2 rounded-md border border-border-input bg-surface px-2.5 py-1.5">
            <Search aria-hidden size={14} className="text-muted" />
            <span className="sr-only">Buscar en el glosario</span>
            <input
              type="search"
              value={query}
              onChange={e => setQuery(e.target.value)}
              placeholder="Buscar un término: PF, holdout, swap…"
              aria-label="Buscar en el glosario"
              className="w-full bg-transparent text-sm text-text outline-none placeholder:text-muted"
            />
          </label>
          {visible.length === 0 ? (
            <p className="text-sm text-muted">Ningún término coincide con «{query}».</p>
          ) : (
            <dl className="space-y-2">
              {visible.map(t => (
                <div
                  key={t.id}
                  id={`doc-${t.id}`}
                  className={`scroll-mt-4 rounded-md border bg-surface p-3 ${
                    termino === t.id ? 'border-accent' : 'border-border'}`}
                >
                  <dt className="text-sm font-semibold">{t.term}</dt>
                  <dd className="mt-0.5 text-sm text-muted">{t.short}</dd>
                  {t.example && (
                    <dd className="mt-1 text-sm text-muted">
                      <span className="text-text">Ejemplo:</span> {t.example}
                    </dd>
                  )}
                  {t.good && (
                    <dd className="mt-1 text-sm text-muted">
                      <span className="text-text">Cómo leerlo:</span> {t.good}
                    </dd>
                  )}
                </div>
              ))}
            </dl>
          )}
        </section>
      </div>
    </Page>
  )
}
