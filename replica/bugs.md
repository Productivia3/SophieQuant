# Bugs — QuantForge

Verificación local: 2026-10-29 · Entorno: Windows, Playwright con Chromium y capa fake; motor Rust local.

Suite completa: Playwright + axe y tests Rust; el recuento final figura en `test-plan.md`.

### BUG-001: Progressbar sin nombre accesible

- Severity: S2 (a11y WCGA 1.1.1 — herramienta de WA, core flow)
- Flow / case: F01 / F01-H1
- Screen: S03
- Build: sin commit · Browser: Chromium 156, 1440px

Steps
1. Ir a /#/build/new y pulsar "Correr build"
2. Escanear axe en S03

Expected: el role="progressbar" tiene accessible name
Actual: `aria-progressbar-name` — impact serious
Evidence: `e2e/f-core.spec.ts` F01-H1 (fallo de la pasada 1) + html `<div role="progressbar" …>`
Suspected cause: componente Progressbar sin aria-label
Status: **fixed** — `aria-label="Progreso del build"` en el componente (src/pages/index.tsx). Test: F01-H1 pasa.

### BUG-002: Checkbox "Monte Carlo integrado" sin label accesible

- Severity: S2 (a11y WCAG 4.1.2, impact critical en axe)
- Flow / case: F05 / F01
- Screen: S02
- Build: sin commit · Browser: Chromium 156

Steps
1. Ir a /#/build/new
2. Axe scan

Expected: todo input tiene label
Actual: `label` — `<input type="checkbox">` sin label ni aria-label
Evidence: e2e x-transversal axe /build/new (fallo pasada 1)
Suspected cause: input inline sin aria-label
Status: **fixed** — `aria-label="Monte Carlo integrado"` añadido. Test: axe /build/new pasa.

### BUG-003: selector de test ambiguo con dos enlaces "Datos" (falso positivo)

- Severity: no es bug de la app — bug del propio test (strict mode)
- Flow / case: F01 / F01-E1
- Screen: S02

Steps
1. Test: elegir TF d1 → aviso "no hay datos" → click en enlace "Datos"

Expected: navegar a /#/data
Actual: dos enlaces coinciden (sidebar + el del aviso)
Evidence: strict mode violation
Status: **fixed in test** — scoped a `p` del aviso. Test pasa.

### BUG-004: documento desbordaba el viewport en móvil por tablas sin contenedor de scroll

- Severity: S3
- Flow / case: transversal / X-H1b
- Screen: S04, S20
- Steps: viewport 420px → /#/bank → scrollWidth 435 > 420
- Status: **fixed** — tablas envueltas en `div.overflow-x-auto` (S04 y S20).

### BUG-005: sidebar fija de 224px no colapsa en pantallas ≤700px

- Severity: S3 (usability móvil; no bloquea desktop — producto desktop)
- Flow / case: transversal / X-H1b
- Screen: todas (layout shell)
- Build: sin commit · Browser: Chromium 156, 420px x 800

Steps
1. `page.setViewportSize({width:420})` → /#/bank
2. medir documentElement.scrollWidth

Expected: sidebar colapsa a drawer/hamburguesa; scrollWidth ≤ viewport
Actual: `nav.flex w-[224px] shrink-0` siempre visible; main queda en 196px; documentEl.scrollWidth 435 (recortado por body overflow-x hidden, sin scroll lateral real)
Evidence: e2e-probe + test X-H1b (documentado como expectativa en vez de falla)
Suspected cause: shell sin breakpoints responsive
Status: **fixed (Fase 4)** — drawer fijo desplazado fuera de pantalla con hamburguesa
(`data-testid="nav-burger"`), overlay clicable con `aria-label="Cerrar menú"`, `aria-expanded`
en el burger, cierre al navegar. Tests: `f-phase4.spec.ts` X-BUG005-1/2 + axe móvil 0 violaciones
+ X-H1b actualizado (scrollWidth ≤ 420). Verificado de nuevo en la suite completa.

### BUG-006 – Parseo de timestamps ISO roto en el importador Rust (hallado por los tests QA)

- Found: tanda QA Rust (14 unit tests escritos tras `cargo check` OK); el trazo con `--nocapture`
  mostró `2024-01-02 09:00:00` → epoch `638653781001600` (año leído como `20240102`).
- Cause: `parse_time` borraba los guiones ANTES de dividir, fusionando `2024-01-02` en un solo entero.
- Fix: reescrito `parse_time` (datastore.rs): división explícita fecha/hora, soporta `T`, puntos (MT4)
  y barras (Yahoo), exige y-m-d completos; además filas con timestamp roto ahora se **saltan** (antes
  abortaban todo el import) y las cabeceras `time,open,...` se ignoran sin contar como ruido; y las
  barras se ordenan por tiempo tras importar (prerrequisito del motor, nadie lo hacía).
- Bonus QA: `Platform::from_str` ahora acepta `MT4/MT5` en cualquier capitalización (era case-sensitive).
- Status: **fixed** – tests Rust en verde (importer ruido/gaps, QFN roundtrip, no-lookahead,
  determinismo del backtest y del genético, golden mínimo MQL4/5).

### BUG-007: veredictos de muestra WF se calculaban con proxies incorrectos

- Severity: S2 (podía presentar como suficiente una muestra OOS insuficiente).
- Flow / case: matriz walk-forward, item de mínimo de muestra y parada.
- Expected: contar los trades OOS, medir la duración real del tramo y comparar el drawdown OOS con el peak IS.
- Actual: se infería el número de trades a partir del profit factor, se asignaba un año a cualquier muestra no vacía y se comparaba `maxDD` contra `0.8`.
- Status: **fixed** — la matriz reejecuta la mejor celda con la configuración del símbolo; los flags salen de trades, fechas y equity. Tests de umbrales en Rust y aviso explícito en la capa fake.

### BUG-008: estrategias marcadas dirty sin detalle no avisaban en resultados

- Severity: S3 (estado visible en el banco, pero no explicado al abrir la estrategia).
- Flow / case: F02-E1, estrategia 3 de la semilla fake.
- Expected: un aviso de revisión también cuando `status=dirty` y no hay mensajes en `problems`.
- Actual: el detalle solo mostraba aviso si `problems` contenía elementos.
- Status: **fixed** — el detalle muestra un aviso y una acción recomendada; e2e F02-E1 pasa.

### BUG-009: controles de formulario sin indicador visible de foco por teclado

- Severity: S2 (problema de accesibilidad por teclado).
- Flow / case: X-E2, formulario de generación S02.
- Expected: foco visible al recorrer y operar el formulario con Tab y flechas.
- Actual: el control recibía foco pero no tenía un estilo de foco global definido.
- Status: **fixed** — `:focus-visible` aplica un contorno acentuado; e2e comprueba alcance, edición y foco visible.

### BUG-010: JSX inválido en cambios locales de Phase 2 bloqueaba el build

- Severity: S2 (la aplicación web no compilaba).
- Flow / case: build de producción.
- Expected: TypeScript y Vite compilan.
- Actual: cierres de expresiones JSX y sintaxis del editor estaban malformados.
- Status: **fixed** — estructura reparada y `npm run build` en verde.

### BUG-011: el Banco fallaba al listar estrategias en Tauri

- Severity: S2 (pantalla principal de resultados bloqueada en escritorio).
- Flow / case: F02 / F09, `list_bank`.
- Steps: importar datos y generar una estrategia; abrir/refrescar el Banco.
- Expected: `list_bank` devuelve las estrategias y sus métricas.
- Actual: error SQLite `Invalid column index: 17`; la consulta devuelve índices 0–13.
- Evidence: reproducido en WebView Tauri contra la base aislada `com.sophiequant.qa`.
- Status: **fixed** — se eliminó la lectura sobrante del índice 17 y se añadió una prueba Rust para listar una estrategia con una corrida vacía.

### BUG-012: la exportación válida quedaba bloqueada en Tauri

- Severity: S2 (la exportación de escritorio no terminaba).
- Flow / case: F08-H3.
- Steps: seleccionar una estrategia existente y ejecutar `export_strategy` en MT5.
- Expected: recibir el código y registrar la exportación.
- Actual: el command esperaba indefinidamente al volver a adquirir el mutex de SQLite mientras aún conservaba el guard anterior.
- Evidence: la invocación IPC válida excedió el timeout; el export inválido sí devolvía su error antes de llegar al bloqueo.
- Status: **fixed** — se libera el guard antes de la segunda adquisición. Verificado en Tauri: código de 2046 caracteres y registro completado.

### BUG-013: el número de pasadas no se persistía durante una generación

- Severity: S3 (tras refrescar, el progreso mostraba cero aunque existieran estrategias generadas).
- Flow / case: F01-E3.
- Steps: iniciar un build, dejar que avance y refrescar S03.
- Expected: recuperar estado y pasadas desde SQLite.
- Actual: el estado se persistía, pero `n_passed` se quedaba en cero.
- Evidence: reproducido en Tauri; la base aislada tenía estrategias mientras `list_builds` devolvía cero pasadas.
- Status: **fixed** — el reporter persiste `n_passed`/`n_total` en cada actualización; prueba Rust y refresh Tauri verificados.

### BUG-014: el importador descartaba todas las filas de algunos CSV de mercado

- Severity: S2 (bloqueaba importar datasets exportados con otro separador/columnas de fecha y hora).
- Flow / case: F09 / F09-E3.
- Steps: importar un CSV con `;` o tabuladores, encabezados de plataforma como `<DATE>/<TIME>` y OHLC, o decimales con coma.
- Expected: detectar el dialecto y convertir las barras en OHLC.
- Actual: el importador solo dividía por coma y esperaba timestamp en una única columna; devolvía `0 barras útiles` y descartaba todas.
- Evidence: error reportado por el usuario: `CSV con solo 0 barras útiles (49533 descartadas)`; los dialectos representativos quedaron cubiertos con pruebas de regresión.
- Status: **fixed** — detecta coma, punto y coma o tabulador; reconoce cabeceras OHLC y columnas de fecha/hora separadas; acepta coma decimal con separador `;` y fechas DMY.

### BUG-015: Monte Carlo mostraba resultados engañosos y una tasa de shuffle tautológica

- Severity: S2 (los resultados podían presentarse como fiables aunque varias opciones no simulaban lo que decían).
- Flow / case: F13 / F13-H1.
- Steps: ejecutar Monte Carlo en una estrategia rentable y comparar shuffle, drawdown y opciones de reconstrucción.
- Expected: cada perturbación cambia la magnitud analizada, el resultado explica métrica/unidad e iteraciones, y los tipos no implementados no se muestran como cálculos reales.
- Actual: shuffle medía solo beneficio neto, invariante al orden de trades; algunas opciones no implementadas caían en un jitter genérico ±8%; las cifras se rotulaban como PF aunque eran beneficio neto o drawdown; el navegador generaba resultados sintéticos.
- Evidence: pruebas Rust reproducen el drawdown al agrupar pérdidas y rechazan `use_variants`; `e2e/f-montecarlo.spec.ts` verifica el contrato real, unidad y bloqueo de resultados simulados en navegador.
- Status: **fixed** — shuffle y bootstrap drawdown evalúan DD completo, skip-certain elimina un bloque contiguo, quedan visibles solo seis pruebas implementadas, se reportan métrica/iteraciones/unidades y se desactiva Monte Carlo en navegador. Se conserva `spawn_blocking` sin retener SQLite.
- Pendiente de comprobación manual: comparar resultados de una estrategia real en la ventana Tauri; el porcentaje depende de trades y perturbación y puede ser 100 % en una muestra de 100 iteraciones, pero ya no por conservar el beneficio al barajar.

### BUG-016: la selección y los veredictos no exigían evidencia completa de robustez

- Severity: S2 (podía presentar como robusta una estrategia sin superar todos los controles).
- Flow / case: F01 / robustez estricta; F05 / SPP; veredictos.
- Steps: generar estrategias con el filtro de robustez activo; revisar las pruebas SPP, el perfil de parámetros y el score del banco.
- Expected: solo calificar si la búsqueda usa IS, hay al menos 30 operaciones OOS, WFE ≥50%, todas las pruebas MC, la perturbación de parámetros SPP y cada meseta de parámetros pasan; las señales invertidas/aleatorias son controles negativos diagnósticos, no condiciones para conservar la rentabilidad.
- Actual: además de los problemas iniciales, la calificación SPP exigía que entradas/salidas invertidas, señales opuestas y entradas aleatorias conservaran el beneficio de la estrategia, lo cual descartaba estrategias por fallar controles negativos. El resumen agregado tampoco mostraba qué pruebas MC o parámetros fallaban.
- Evidence: cobertura Rust en `src-tauri/src/engine/robust.rs`, `ops.rs`, `verdicts.rs` y `genetic.rs`; pruebas e2e en `e2e/f-filters.spec.ts`, `e2e/f-phase3.spec.ts`, `e2e/f-verdicts.spec.ts` y `e2e/f-historial.spec.ts`.
- Status: **fix implemented; native retest pending** — la calificación fail-closed exige WFE/OOS, todas las pruebas MC, perturbación de parámetros SPP y meseta en cada parámetro; los controles negativos SPP ya no bloquean la calificación ni reducen su score. Se detallan en el resumen los tests MC y parámetros fallidos. Los resultados web simulados siguen bloqueados y los cachés obsoletos no se sirven. Rust focalizado pasó 10/10; falta validar en la ventana Tauri con EURUSD H1. Esto reduce falsos descartes conceptuales sin relajar MC ni la meseta, y no demuestra rentabilidad futura.

### BUG-017: el optimizador mostraba un gráfico confuso y resultados Walk-Forward indefinidos

- Severity: S2 (una modalidad principal no presentaba resultados legibles).
- Flow / case: F04 / F04-H1, F04-H2, F04-H3.
- Steps: abrir Optimizador, ejecutar Simple y luego Walk-Forward; abrir también el mapa desde el detalle de una estrategia.
- Expected: cada modo muestra sus métricas con ejes y leyenda comprensibles, y se puede distinguir la combinación resaltada.
- Actual: el SVG isométrico no explicaba los ejes ni los valores. Walk-Forward devolvía `wfe`/`verdict`, mientras la vista intentaba leer `pf`/`maxDD`; el gráfico quedaba vacío y las tarjetas mostraban `undefined`.
- Evidence: `e2e/f-phase3.spec.ts` F04-H1/H2/H3 y `src-tauri/src/engine/ops.rs` test `optimizer_devuelve_metricas_y_mejor_combinacion_segun_modo`.
- Status: **fixed** — el mapa tabular presenta PF/DD en Simple y WFE/DD/veredicto en Walk-Forward; se valida el formato devuelto por el motor, se muestra un error explícito ante respuestas incompatibles y el título de la opción de detalle refleja el mapa actual.

### BUG-018: la exportación de datasets confirmaba éxito sin indicar dónde se guardó

- Severity: S2 (función de exportación inutilizable desde el flujo normal de escritorio).
- Flow / case: Gestor de datos / B6.
- Steps: elegir un dataset, pulsar **Exportar** y confirmar el formato.
- Expected: aparece una ventana «Guardar como»; tras confirmar, el archivo queda en la ruta elegida y el mensaje muestra esa ruta. Cancelar no debe afirmar éxito.
- Actual: se mostraba una confirmación, pero no aparecía diálogo ni era visible el archivo; el backend lo escribía silenciosamente en la carpeta interna de datos de la aplicación.
- Evidence: resultado de prueba manual del usuario en `PRUEBAS_MANUALES.md` B6; inspección del command `export_dataset`; regresión browser en `e2e/f-phase4.spec.ts` S21-E1.
- Status: **fix implemented; native manual retest pending** — se añade diálogo nativo de guardado, escritura a la ruta elegida, verificación del tamaño y error explícito fuera de Tauri. Prueba Rust cubre CSV/QFD y la ruta destino; Playwright comprueba que el navegador no anuncia una exportación ficticia.

### BUG-019: el constructor no mostraba un resultado final ni razones completas de descarte

- Severity: S2 (resultado de una generación sin estrategias no quedaba explicado).
- Flow / case: F01 / C2.
- Steps: iniciar una generación con objetivo de 10, filtros y robustez estricta cuando ningún candidato cumple todos los criterios.
- Expected: estado final visible y un resumen que indique cuánto avanzó y los filtros/criterios que descartaron candidatos; debe seguir disponible al volver a abrir la generación.
- Actual: el resumen era solo un evento efímero; el frontend no estaba suscrito al evento Tauri `build-event`, la pantalla no mostraba el resultado persistido y el motor reportaba solo el primer filtro base que fallaba.
- Evidence: Playwright reprodujo que un build `done` con `0/10` y `resultSummary` no mostraba un resumen accesible; tests Rust verifican el desglose de criterios y la persistencia.
- Status: **fixed** — se conecta el listener Tauri, se persiste el resumen final en SQLite (con migración idempotente), se muestra estado/resultado en S03 y el motor cuenta rechazos por cada filtro y cada criterio de robustez estricta. Ver `e2e/f-core.spec.ts`, `src-tauri/src/engine/genetic.rs` y `src-tauri/src/commands.rs`.

### BUG-020: la búsqueda genética exploraba mal los parámetros con plantilla fija y sin supervivientes

- Severity: S2 (podía consumir el presupuesto de búsqueda sin acercarse adaptativamente a los umbrales).
- Flow / case: F01 / C2.
- Steps: configurar objetivo 10 y filtros base; el usuario reporta 4.008 candidatos evaluados, 0 pasados, y 4.008 fallos de Profit Factor, además de filtros Recovery Factor y mínimo de operaciones.
- Expected: conservar los filtros estrictos, explorar a partir de las mejores candidatas no calificadas y mostrar la distancia alcanzada frente a los umbrales.
- Actual: al no haber supervivientes `passed`, el generador mutaba solo los parámetros por defecto y descartaba las candidatas más prometedoras. Además, con una plantilla fija asociaba algunas generaciones de esa plantilla a parámetros por defecto de otra plantilla.
- Evidence: el resumen de búsqueda y el flujo de `current_gen` en `src-tauri/src/engine/genetic.rs`; tests nuevos verifican elites, uso como padres y coherencia plantilla/parámetros. La inspección local de `builds.config` identificó que el resultado 24/24 fue USDJPY H1 + Cruce de medias, mientras que el posterior 0/4008 fue EURUSD H1 + Reversión osciladora; difieren símbolo, plantilla y filtros. El segundo se ejecutó con el binario compilado después del cambio, por lo que no es prueba de una regresión con configuración equivalente.
- Status: **fix implemented; equivalent-config retest pending** — se conserva un archivo de hasta 24 mejores candidatas según criterios y proximidad normalizada, se mutan entre generaciones manteniendo exploración desde parámetros por defecto, y la plantilla fija usa sus propios parámetros. El resumen añade mejores métricas observadas. Para validar el cambio y el ajuste SPP, falta repetir el build 4 con idénticos símbolo, timeframe, plantilla y filtros; no se garantiza que EURUSD H1 + Reversión osciladora produzca estrategias que cumplan.

### BUG-021: el primer ordenamiento numérico del Banco es descendente

- Severity: S3 (el comportamiento contradice la guía; requiere un clic adicional para volver a la dirección esperada).
- Flow / case: Banco de estrategias / C5.
- Screen / build: Banco, Tauri QA, `d1f6a72` (`main`), Windows.

Steps
1. Abrir el Banco con las 20 estrategias sintéticas USDJPY H1 del perfil QA.
2. Pulsar una vez la columna **Beneficio neto** y observar las primeras filas.
3. Pulsarla por segunda y tercera vez.

Expected: el primer clic ordena ascendente y el segundo descendente.
Actual: el primer clic ordena descendente (mayor beneficio primero), el segundo ascendente y el tercero descendente.
Evidence: árbol de accesibilidad de Tauri; primera fila $384,486 tras el primer clic y $368,547 tras el segundo. `src/pages/index.tsx` inicializa en ascendente solo nombre/símbolo/TF/DD y en descendente las demás columnas numéricas.
Status: **fixed** (2026-12-21, rama `fix/clon-limpio-bugs-021-022`) — `ordenarPor` en `src/pages/index.tsx` ya no da dirección descendente inicial a las columnas numéricas: el primer clic siempre ordena ascendente y el segundo descendente, también al cambiar de columna. Regresión en `e2e/f-core.spec.ts` F02-H2 (fallaba antes del arreglo: primer clic en Beneficio neto dejaba Beta/Alpha/Gamma; ahora Gamma/Alpha/Beta, con `aria-sort` correcto y filas sin métricas al final en ambas direcciones). Pendiente repetir el caso manual C5 en Tauri/Windows.

### BUG-022: la ficha no carga los veredictos ya calculados desde el Banco

- Severity: S3 (muestra un estado vacío incorrecto; se puede recalcular desde la ficha).
- Flow / case: Banco y ficha de estrategia / C6–C7.
- Screen / build: Banco y detalle de estrategia, Tauri QA, `d1f6a72` (`main`), Windows.

Steps
1. En el Banco QA, calcular veredictos para todas las estrategias y esperar a 20/20.
2. Abrir una estrategia que muestre `FAILED` en la tabla.

Expected: la ficha carga el veredicto ya guardado y sus pruebas/detalles.
Actual: la ficha dice «Todavía no hay veredictos calculados para estas estrategias» y ofrece calcularlos. Al pulsar calcular, muestra el resultado de esa estrategia.
Evidence: tabla del Banco con estados `FAILED`; detalle vacío hasta recalcular. `src/components/VerdictCard.tsx` solo consulta `listVerdicts` cuando `load(false)` se invoca, pero el montaje no lo llama.
Status: **fixed** (2026-12-21, rama `fix/clon-limpio-bugs-021-022`) — `VerdictCard` carga al montar los veredictos guardados con `listVerdicts` (solo en escritorio; en el navegador no se inventan veredictos), sin recalcular, y muestra «Cargando veredictos guardados…» en vez de afirmar que no hay ninguno. El botón pasa a «Recalcular» solo si hay resultados. Regresión en `e2e/f-verdicts.spec.ts` V-H4 con escritorio simulado (fallaba antes: el detalle guardado no aparecía; ahora se ve al abrir, `compute_strategy_verdicts` no se llama hasta pulsar «Recalcular»). Pendiente repetir C6–C7 en Tauri/Windows con el perfil QA.

### Límite manual restante

- No se automatizó el diálogo nativo de selección de fichero ni se usaron datos personales. La importación se verificó llamando al command Tauri real con un CSV sintético de 800 barras.
- La importación del fichero concreto del usuario aún debe repetirse con esta versión; si sigue fallando, basta con compartir la fila de cabecera y una línea de ejemplo con valores sustituidos, no el histórico completo.
- El usuario observó aproximadamente 17.000 filas descartadas de un CSV de unas 42.000 filas en tres símbolos. Todavía no se conoce el motivo ni se confirma que sean descartes correctos; se añade desglose por causa al informe para diagnosticarlo al reimportar. Hasta entonces, no dar esos históricos por validados. Se necesitan los contadores nuevos y, si no bastan, la cabecera y 2–3 filas anonimizadas.
- BUG-018 requiere confirmar el diálogo nativo y el archivo en la ruta seleccionada en la aplicación de escritorio.

### Por comprobar: filas descartadas en CSV del usuario

- Pasos reportados: importar históricos de tres símbolos, cada uno de unas 42.000 filas.
- Resultado inicial: aproximadamente 17.000 filas descartadas por fichero. En la importación posterior el programa reportó 42.698 barras, 17.388 huecos estimados (máximo 73), 0 filas descartadas, 0 barras sin volumen y 0 OHLC incoherente.
- Actual: el importador acepta todas las filas; la cifra grande es el cómputo temporal entre timestamps. El algoritmo compara intervalos continuos y no conoce sesiones del símbolo, por lo que puede sumar noches, fines de semana y cierres planificados. No se puede concluir que las barras estén perdidas ni que todos los intervalos sean cierres normales sin saber timeframe, activo y calendario.
- Acción: se cambió el informe para llamarlos «intervalos sin barras estimados» y advertir explícitamente que pueden incluir cierres de mercado. Para distinguir una laguna de datos real se necesita revisar timestamps y el calendario de negociación del activo.

### BUG-023: Exportar a MT5 dejaba la pantalla en negro al generar código

- Severity: S2 (bloqueaba exportar y compilar en MetaEditor).
- Flow / case: Exportar a MT5 con cualquier estrategia real, Windows, 2026-12-28.
- Actual: al pulsar «Generar código» la app quedaba en negro, con cualquier estrategia.
- Evidence: `verification_rule` en `src-tauri/src/export.rs` no devolvía `parametros` y `src/pages/index.tsx` hacía `Object.entries(verif.parametros)` sin guardar; el mock de navegador sí lo devolvía y por eso los tests no lo vieron.
- Status: **fixed** (2026-12-28, rama `dev`) — el motor devuelve `parametros` (claves como los inputs del EA), la interfaz tolera campos ausentes y una frontera de error de render muestra un mensaje legible con salida en vez de pantalla negra. Regresiones: test Rust en `export.rs` y e2e `f-correcciones-20261228.spec.ts` con la forma real sin `parametros`. Pendiente retest nativo en Windows: exportar, guardar el `.mq5` y compilar en MetaEditor.

### Paquete de correcciones 2026-12-28 (conclusiones de las pruebas en Windows)

- Diagnóstico de generación agrupado por criterio con conteos (antes, cientos de líneas por parámetro) y resumen con formato en la interfaz.
- Importar velas sin pedir temporalidad: se detecta del fichero; si no se puede (p. ej. mensual), la importación lo dice. De paso, el informe de calidad ya trae `skippedReasons`, que la interfaz daba por hecho.
- Eliminar datasets desde Importar datos, con confirmación; bloquea si hay corridas dependientes y nunca toca el fichero original.
- Banco con fecha de construcción y orden por antigüedad; fuera la curva de equity de `list_bank` (no se pintaba y era el tirón al entrar) y filas memorizadas.
- Ficha y comparación velas/ticks etiquetadas con periodo, temporalidad y dataset/fichero de cada cifra.
- Progreso de importación de ticks por bytes y ticks procesados, con tiempo transcurrido.
- Warnings de compilación Rust: de 35 a 0 (lo solo-test va tras `#[cfg(test)]`, sin `allow` indiscriminados). Frontend sin warnings en `npm run build`.
- Pendiente retest nativo en Windows de todo el paquete.

### BUG-024: la robustez estricta no calificaba a nadie con datos reales

- Severity: S2 (la generación con robustez estricta guardaba siempre 0).
- Flow / case: Constructor, Windows en release, 2026-12-29.
- Actual: GBPUSD H1 (barras 2020-01-02 a 2026-11-09, semilla 1000) 600
  candidatas, 101 pasaron filtros, 0 guardadas; GBPUSD H4 cruce de medias
  (semilla 555, objetivo 100) 432 candidatas, 100 pasaron filtros, 0
  guardadas. Bloqueos: perfil puntual 99–100/100, SPP frágil 96–98/100,
  Monte Carlo drawdown 32–71/100, WFE 35–63/100.
- Evidence: `profile_shape` exigía meseta de al menos la mitad del rango
  barrido (0,3×–2,5× del valor) al 80 % del mejor en la práctica en todos
  los parámetros; SPP exigía impacto mediano <10 % perturbando todos los
  parámetros ±10 % a la vez; el límite Monte Carlo de drawdown era
  1,3× + 2 sobre el observado para un percentil 95; y la búsqueda paraba
  con las primeras 100 que pasaban filtros de un presupuesto de 4000,
  ordenando élites por profit factor bruto (PF 999 con pocas operaciones).
- Status: **fix implemented; native retest pending** — calibración
  2026-12-29 sin falsos PASS: perfil local 0,6×–1,7× con meseta alcanzable
  (sin puntuales y mayoría en meseta), SPP por retención de la ventaja
  (mediana ≥ mitad del beneficio y ≥60 % de perturbaciones rentables),
  Monte Carlo drawdown 1,5× + 3 con tope absoluto 30 %, pool triple de
  candidatas y finalistas por puntuación con PF capado que premia
  evidencia y drawdown bajo. WFE ≥50 %, mínimo 30 operaciones OOS,
  validación rentable y «sin evidencia nunca es PASS» intactos. Método de
  robustez versión 4. Regresiones Rust de meseta razonable/pico frágil,
  SPP que conserva la ventaja y selección que no premia PF absurdo.
  Pendiente repetir en su Windows: GBPUSD H4 cruce de medias, objetivo
  100, semilla 555, PF ≥1,15, DD <35 %, robustez estricta.

### Conclusiones 2026-12-29: tamaño 0,0 MB y fuera «Resamplear»

- Al importar barras EURUSD (42.698 barras H1 detectadas sin preguntar) la
  tabla enseñaba «0,0 MB»: la fila devuelta llevaba `compressed_bytes` 0 y
  la tabla formateaba siempre en MB. Corregido: tamaño real de la copia
  local y `fmtBytes` (KB cuando es menos de 1 MB), con aserción en el test
  de importación.
- Jesús pidió quitar «Resamplear» de Importar datos («no creo que fuera una
  acción que vaya a realizar»): fuera de la interfaz, de la API y de los
  comandos Tauri, con su agregación muerta de `datastore` eliminada para no
  dejar warnings. Las temporalidades se construyen desde ticks. Los
  datasets ya importados no se tocan.

### BUG-025: guardadas con robustez estricta salían «SIN EVIDENCIA» en el Banco

- Flow / case: Banco, Windows en release, 2026-12-30. Las 12 de GBPUSD H4
  y las 8 de H1 guardadas con robustez estricta (método versión 4)
  mostraban «SIN EVIDENCIA» y score.
- Evidence: la generación guardaba `robust_detail` con `calificado: true`
  pero nadie escribía las filas de `strategy_verdicts` que lee el Banco;
  al no encontrarlas, todo quedaba pendiente sin decir por qué.
- Status: **fix implemented; native retest pending** — al guardar una
  calificada se escriben sus cinco filas (cuatro puertas de la generación
  más holdout calculado de verdad, que puede bajar el veredicto); al leer
  una calificada antigua sin filas se reconstruyen desde el detalle si la
  huella coincide y quedan guardadas, sin regenerar. Sin calificar, el
  detalle dice en sencillo por qué no hay veredicto. Sin falsos PASS:
  método antiguo o huella distinta no reconstruye nada. Regresiones Rust
  de reconstrucción y de motivo pendiente.
- Seguimiento en su Windows (2026-12-30): al iniciar se veían veredictos,
  pero al entrar en una ficha y salir volvían a «SIN EVIDENCIA» hasta
  pulsar «Calcular evidencias», y algunas quedaban sin evidencia porque
  walk-forward y holdout decían «no consta que los parámetros se buscaran
  solo en el entrenamiento» pese a generarse con robustez estricta.
  Causa: esas estrategias se generaron antes de guardar huella y
  procedencia en el detalle, y la reconstrucción exigía la huella; las
  filas pendientes ya persistidas tampoco se revisaban.
- Status del seguimiento: **fix implemented; native retest pending** — la
  generación guarda procedencia durable (búsqueda solo en entrenamiento,
  validación y holdout no usados para buscar, dataset, método y huella);
  el legado «calificado» con método vigente y mismo dataset acredita la
  procedencia y al reconstruir se sella la huella actual; las filas
  pendientes solo por procedencia se reconstruyen al leer, sin pulsar
  «Calcular evidencias», y el veredicto queda guardado para la próxima
  lectura del Banco. Regresión Rust con detalle legado sin huella, filas
  pendientes previas y segunda lectura.

### Paridad MT5 2026-12-30: calentamiento y divergencias del EA

- Contraste con muchas operaciones sin cuadrar: «Volatilidad ATR 12 sobre
  su media de 52 + Harami alcista», compra, GBPUSD H4, año de ticks
  2026-01-02 a 2026-12-24. SophieQuant 48 operaciones −313 USD; Strategy
  Tester ticks reales 100 %, retrasos 500 ms, 65 tratos −529,80 (31 cortas
  y 34 largas en el informe, posiblemente tratos de cierre incluidos).
- Causas encontradas en el código: «Probar sobre ticks» empezaba los
  indicadores de cero el primer día de ticks (ATR 12 + media 52 en H4:
  unas dos semanas sin operar) mientras MT5 usa el historial previo y
  operaba el 12 y el 14 de enero; el trailing del EA usaba el ATR vigente
  en vez del de entrada como el motor; guarda arbitraria `iBars < 450`;
  la media del ATR del EA sumaba `EMPTY_VALUE` sin historial. Harami y la
  media del ATR (incluye la vela cerrada actual) coincidían.
- Status: **fix implemented; native retest pending** — calentamiento con
  las últimas 1000 velas previas del dataset de barras del mismo símbolo y
  temporalidad, sin operar en ese tramo y con aviso si no hay; comparación
  velas/ticks con el mismo calentamiento; trailing fijado al abrir; fuera
  la guarda de 450; media ATR con control de valores vacíos; checklist y
  documentación con Retrasos a 0 ms y cómo leer largas/cortas.
- Cierre (2026-12-30, su Windows): contraste repetido con la candidata
  «Volatilidad ATR 17 sobre su media de 81 + MACD 10/26/8 · Venta» GBPUSD
  H4, año de ticks 2026-01-02 a 2026-12-24. SophieQuant con
  calentamiento: 24 operaciones, +208 USD. Strategy Tester ticks reales,
  Retrasos 0 ms: 24 operaciones, todas cortas, +241,33 USD. Diferencia
  33 USD, aprox. 1,4 USD/operación, atribuible a costes supuestos.
  Paridad demostrada con muchas operaciones; Jesús aprobó D9: mismas
  operaciones y diferencia de beneficio de hasta 2 USD por operación
  (con el contraste anterior de 2 operaciones y 1,80 USD de diferencia).

### Conclusión 2026-12-30: zoom del gráfico con desplazamiento

- Jesús: en el gráfico de la ficha es muy difícil ver los patrones; en
  lugar de un botón de acercar quiere varios grados de zoom y poder
  desplazar horizontalmente al hacer zoom.
- Status: **implemented; native retest pending** — grados Todo/Mitad/
  Cuarto/Octavo/Detalle con + Acercar y − Alejar, barra de desplazamiento
  y arrastre horizontal, Anterior/Siguiente centrando la orden, nombre del
  patrón más grande al acercar. E2E de zoom, desplazamiento por barra y
  por arrastre, y axe. Verificado por Jesús en su Windows el 2026-12-30:
  «Perfecto, esta parte me gusta mucho». Eliminar estrategias también
  verificado ese día (borró dos).
