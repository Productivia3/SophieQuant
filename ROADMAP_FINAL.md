# Hoja de ruta hacia SophieQuant 1.0

**Versión del plan:** 1.2
**Fecha:** 2026-12-23
**Objetivo:** una aplicación local para Windows que permita buscar, editar,
evaluar y exportar estrategias Forex a MT5, y recomendar las que presenten
mejores evidencias de robustez.

Esta hoja de ruta define un punto de cierre verificable. No promete que el
generador encuentre estrategias rentables en cada dataset ni que una estrategia
mantenga resultados futuros. Los filtros de creación son configurables por el
usuario; las pruebas de robustez sirven para explicar y ordenar candidatas, no
para bloquear la exportación de una estrategia que ya superó los filtros de
creación.

La versión 1.1 trazó el orden de trabajo en hitos (H0–H8) sobre las fases
0–7 de la versión 1.0 e incorporó las decisiones D2, D3 y D5 aprobadas por
Jesús el 2026-12-22. La versión 1.2 incorpora D4, D6 y D7, aprobadas el
2026-12-23:

- **D2:** los ticks bid/ask, las velas y el reporte de Strategy Tester de
  referencia saldrán del MT5 de Jesús. La entrega aún está pendiente (ver
  R0.6); aprobar el origen no equivale a tener los datos.
- **D3:** de momento, solo Windows. Linux queda fuera del alcance actual y
  se valorará después como posible salida posterior.
- **D5:** catálogo de 11 patrones de velas e indicadores previstos, con un
  máximo de 3 condiciones de entrada por estrategia.

- **D4:** MT4 se retira ya de documentación, interfaz y código, sin esperar
  a H7. Exportar produce solo MQL5 (`.mq5`); R5.3 queda hecho.
- **D6:** sin Demo exploratoria temprana. La Demo va al final (H8).
  Ajuste aprobado por Jesús el 2026-12-30: 8 semanas para comprobar si diseñar y seguir varias estrategias distintas resulta sencillo; las 50 operaciones por estrategia quedan como evidencia estadística aparte y no bloquean el cierre de esas 8 semanas. Motivo: la
  candidata seria hizo 24 operaciones en un año de ticks, así que 50 en
  8 semanas es imposible a ese ritmo. Nada de esto promete rentabilidad.
- **D7:** herramienta personal, no producto publicable en 1.0. Licencia,
  publicación, soporte e instalador firmado no son requisitos de la 1.0.

La decisión D1 no está aprobada todavía y figura como pendiente en la tabla
de decisiones; esta versión no la adopta en silencio.

## Estado y seguimiento (2026-12-22)

- Verificado el 2026-12-21 en entorno de compilación y tests: Rust **94/94**,
  Playwright + accesibilidad **116/116** y contraste AA **18/18**.
- El fallo del clon limpio (`src/data/parity.json` no versionado) y
  BUG-021/BUG-022 están corregidos en la rama local
  `fix/clon-limpio-bugs-021-022` (commits `66509a9` y `d839b4d`), en revisión
  por Jesús y **sin push**. El CI añadido en esa rama aún no se ha ejecutado
  en GitHub. Nada de eso forma parte de `main` todavía.
- La Fase 0 sigue sin cerrar: R0.1–R0.5 parciales y R0.6 pendiente de la
  entrega de datos y reporte de MT5 (D2).
- Pendientes de evidencia nativa en Windows: retest C5–C7 en Tauri y cierre
  de los bugs con arreglo sin retest (BUG-016/018/020).
- El README aún no refleja estas cifras ni todo el alcance Windows/MT5; su
  actualización de cifras es tarea de H0. Las menciones a MT4 ya están
  retiradas por D4 (2026-12-23).

## Alcance acordado

- **Instrumentos:** Forex con datos proporcionados por el usuario. CSV/QFD para
  barras y datos tick bid/ask exportados de MT5 para calibración y backtest.
- **Búsqueda:** el usuario elige símbolo, timeframe y método/plantilla en cada
  búsqueda. El motor debe funcionar genéricamente con todas las combinaciones
  admitidas; no se exige una búsqueda batch de todos los símbolos y métodos.
- **Estrategias:** largos y cortos; indicadores y reglas visuales combinables;
  parámetros editables y recalculables en local. **Cada estrategia puede usar
  como máximo 3 condiciones de entrada** (D5). Stop loss, take profit y
  trailing stop no cuentan en ese máximo, porque no deciden la entrada:
  protegen y cierran una operación ya abierta. La regla se aplica igual en
  el generador, el editor y el exportador, y el número de condiciones de
  entrada es visible en la ficha de la estrategia.
- **Riesgo y órdenes:** lote fijo o riesgo porcentual seleccionable; una
  posición por defecto y límite configurable; SL/TP y trailing stop, con
  validación de tamaños y restricciones del símbolo.
- **Indicadores iniciales:** SMA, EMA, RSI, ATR, MACD y CCI.
- **Patrones iniciales:** doji, martillo, estrella fugaz, engulfing alcista y
  bajista, harami alcista y bajista, morning star, evening star, piercing line
  y dark cloud cover. Son los 11 casos del catálogo actual (D5); ampliar el
  catálogo podrá valorarse en versiones posteriores.
- **Robustez:** WFE/OOS, Monte Carlo, SPP, perfil de optimización y controles de
  overfitting con estados, resultados y motivos visibles. Los filtros de
  creación siguen siendo decisión del usuario.
- **MT5:** exportación MQL5 únicamente; MetaTrader 4 quedó retirado de
  documentación, interfaz y código por D4 (2026-12-23), sin esperar a H7.
  Validación de Strategy Tester y Demo en hedging y netting, priorizando
  hedging.
- **Ejecución:** SophieQuant no se conecta a un broker ni opera en real. El EA
  exportado se prueba en MetaTrader Demo.
- **Plataformas (D3):** aplicación local instalable en **Windows**. Linux
  queda diferido fuera del alcance actual: no hay benchmark Linux, instalador
  Linux ni MT5 bajo Wine como requisitos ni gates de la 1.0. El CI en Ubuntu
  puede seguir usándose como entorno de compilación y tests, sin que eso lo
  convierta en plataforma de producto. Se evitarán supuestos solo-Windows en
  el motor cuando hacerlo salga barato, sin convertirlo en gate. No se
  requiere conexión a un servicio remoto de SophieQuant.
- **Herramienta personal (D7):** SophieQuant 1.0 es para uso personal de
  Jesús en su Windows, no un producto publicable. No son requisitos de la
  1.0 la licencia de distribución, la publicación, el soporte a terceros ni
  el instalador firmado. El aviso de que no hay garantía de rentabilidad se
  mantiene por honestidad en la interfaz y la documentación, no como trámite
  legal de producto.
- **Calibración (D2):** GBPUSD H1, 2018–2026, con ticks bid/ask, velas y
  reporte de Strategy Tester exportados del MT5 de Jesús, del mismo broker
  que se usará en el Probador de Estrategias. Broker, símbolo exacto, periodo
  disponible, zona horaria del servidor y estrategia de referencia del
  reporte están por concretar en la entrega; el reporte se guardará
  anonimizado, sin credenciales ni datos de cuenta sensibles.
- **Prueba demo (D6, ajustada el 2026-12-30):** solo al final, en H8; no
  hay Demo exploratoria temprana en hitos anteriores. 8 semanas para comprobar si diseñar y seguir varias estrategias distintas resulta sencillo; las 50 operaciones por estrategia quedan como evidencia estadística aparte y no bloquean el cierre de esas 8 semanas.
  Si una estrategia no llega a 50 operaciones, su evidencia estadística
  queda inconclusa y se sigue contando aparte, sin extrapolar.
  Registro automático (2026-12-30, petición de Jesús: nada manual): el EA
  exportado escribe aperturas, cierres y rechazos en
  `MQL5/Files/SophieQuant/demo.csv` común (un solo fichero para todos los EA, filtrado por magic; se descarga del VPS) y «Seguimiento demo» importa
  ese fichero, deduplicando al reimportar, sin datos de cuenta.

### Fuera del alcance de 1.0

- Linux (diferido por D3; posible salida posterior, no prometida en la 1.0) y
  macOS.
- Ejecución real o conexión de órdenes de SophieQuant con brokers.
- Búsqueda batch de todos los símbolos/timeframes disponibles o ejecución
  automática de todos los métodos en una sola búsqueda.
- Acciones, futuros, proveedores de datos integrados y datos descargados por
  la aplicación.
- MetaTrader 4 (retirado por D4), publicación en mercados de EAs y garantía
  de rentabilidad.
- Publicación de SophieQuant como producto, licencia de distribución,
  soporte a terceros e instalador firmado (D7: herramienta personal).
- Otros indicadores/patrones no incluidos en el catálogo inicial; podrán
  añadirse en versiones posteriores sin reabrir el cierre de 1.0.
- Estrategias con más de 3 condiciones de entrada (D5).

## Reglas de aceptación

1. Los umbrales de creación (PF, drawdown, número de operaciones, etc.) se
   configuran antes de buscar. No se relajan automáticamente para producir
   resultados.
2. Toda estrategia que supera esos filtros se puede exportar a MQL5. La ficha y
   el banco muestran los resultados de cada gate; las recomendaciones ordenan
   según la evidencia, sin llamar «robusta» a una estrategia que tenga un gate
   fallido, pendiente o no evaluable.
3. La paridad con MT5 se mide con el mismo símbolo, ticks, periodo, zona horaria,
   spread, comisión, swap, divisa de cuenta, apalancamiento y reglas de fill.
   Las tolerancias de precio y métricas se fijan **después** de la calibración
   inicial y se guardan por escrito antes de declarar aprobado el motor.
4. Operaciones y dirección BUY/SELL deben coincidir exactamente. Las horas
   deben quedar dentro de un tick o de pocos segundos, según lo que permita el
   feed. SL/TP teóricos deben coincidir al tick del símbolo. Las desviaciones
   aceptables de fills y métricas se cuantifican en la tarea de calibración; no
   se inventan antes de medir.
5. Una prueba que no dispone de datos, muestra suficiente o acceso a MT5 queda
   **bloqueada/inconclusa**, nunca aprobada por defecto.
6. La rentabilidad futura no es un criterio que el software pueda garantizar.
   Demo comprueba ejecución y comportamiento observado; no certifica resultados
   futuros.
7. Ninguna estrategia supera las 3 condiciones de entrada (D5), en el
   generador, en el editor ni en el exportador. SL/TP y trailing no cuentan
   en ese máximo. Una regla que lo supere se rechaza con un error legible,
   nunca se recorta en silencio.
8. Los ticks de referencia se guardan tal como se exportaron, con hash. Se
   validan y se reportan duplicados, desorden, huecos y spreads imposibles;
   cualquier limpieza produce una copia derivada y reproducible con registro
   de cambios, nunca altera el original (D2).

## Hitos H0–H8: orden de trabajo

Las fases 0–7 siguen definiendo el alcance y los IDs R*. Los hitos dicen en
qué orden se trabaja. Regla de ordenación: primero lo que desbloquea y lo que
de-riesga; dentro de cada fase, primero contratos y tests, después
funcionalidad; ningún hito se cierra contando un bloqueado como aprobado.

**Regla de siguiente tarea:** se trabaja en el hito abierto de menor número;
dentro del hito, primero lo que desbloquea a otro carril; no se abre un hito
nuevo con un bug S1/S2 sin retest del hito anterior.

| Hito | Objetivo | Salida medible | Depende de / decisión |
|---|---|---|---|
| H0 | Integrar la rama de fixes y estrenar el CI | Rama integrada o PR con CI verde; README sin cifras contradictorias | Revisión de Jesús; D1 pendiente |
| H1 | Retest nativo en Windows y deuda S2 | Cero casos manuales aplicables sin estado; ningún S2 «arreglado sin retest» | Equipo Windows y perfil QA |
| H2 | Cerrar la línea base (Fase 0A) y avanzar R0.6 en paralelo (0B) | Gate 0A aprobado; entrega R0.6 concretada; ensayos MetaEditor y backup/restore registrados | D2 aprobada, entrega pendiente; D8 tras benchmark |
| H3 | Motor long/short y modelo de órdenes (Fase 1) | Gate de Fase 1; contratos long/short verdes | R0.4 completo; D5 aprobada |
| H4 | Ticks y paridad con MT5 (Fase 2), camino crítico | Gate de Fase 2: coincidencia trade a trade dentro de tolerancia | R0.6 entregado y R1.1–R1.3; D9 y D10 |
| H5 | Lenguaje de reglas y búsqueda (Fase 3) | Gate de Fase 3; máximo 3 condiciones de entrada aplicado en todas partes | Fases 1 y 2; D5 aprobada |
| H6 | Robustez sin falsos PASS (Fase 4) | Gate de Fase 4 | R2.5–R2.7 y Fase 3 para el cierre |
| H7 | Exportación MT5 equivalente (Fase 5) | Gate de Fase 5: `.mq5` compila limpio y replica las reglas | Fases 1 y 3, R2.6–R2.7; D4 aprobada y ejecutada (R5.3 hecho) |
| H8 | Demo y cierre 1.0 en Windows (Fases 6 y 7) | Gate de salida 1.0 | Fases 4 y 5; D6 y D7 aprobadas |

### Orden interno por hito

- **H0:** revisión del parche por Jesús (la comparación con su
  `src/data/parity.json` local quedó sin objeto el 2026-12-27, al
  retirarse la cifra); decisión D1 de push/PR; primera
  ejecución del CI; actualización del README (cifras 94/116 y alcance
  Windows/MT5). MT4 ya retirado por D4.
- **H1:** repetir C5, C6 y C7 en Tauri/Windows con perfil QA (R0.3); retest
  de BUG-016, BUG-018 y BUG-020; clasificar el resto de casos de
  `PRUEBAS_MANUALES.md` como pasa/falla/bloqueado/no aplica.
- **H2:** gate de Fase 0 partido en dos. **0A, línea base** (R0.1 matriz con
  estado real; R0.2 entorno Windows reproducible y política de
  backup/restore; R0.3 cerrado en H1; R0.4 inventario completo; R0.5
  benchmark en Windows con 43.000 barras H1 y presupuesto de recursos
  acordado, decisión D8). **0B, datos MT5** (R0.6, carril de Jesús según D2).
  La Fase 1 puede empezar con 0A cerrado aunque R0.6 siga en curso.
  Adelantos de de-riesgo en este hito: compilar el EA actual en MetaEditor y
  anotar errores/warnings (ensayo de R5.4) y probar backup/restore de SQLite
  en una instalación limpia (ensayo de R7.3). El ensayo de instalador Linux
  de la propuesta anterior desaparece por D3.
- **H3:** diseño mínimo de la representación común de regla (adelanto de
  R3.1, sin UI todavía); R1.1 modelo BUY/SELL; R1.3 SL/TP simétricos y
  prioridad; R1.2 ciclo de vida con costes visibles; R1.4 lote fijo/riesgo
  porcentual; R1.5 trailing persistido; R1.6 hedging/netting.
  Avance 2026-12-23: motor long/short en barras hecho (dirección en
  estrategia/trade/genoma, costes y SL/TP/trailing espejo, exportación MQL5
  en venta, banco/ficha con Compra/Venta; estrategias antiguas = compra).
  Quedan de H3: R1.4 tamaño/riesgo y límites, R1.6 netting/hedging, el
  desglose de costes por trade de R1.2 y la representación común R3.1.
- **H4:** R2.1 importador de ticks con validación sin alterar el original;
  R2.2 almacenamiento y roundtrip; R2.4 configuración MT5 persistida; R2.3
  ejecución tick a tick; R2.5 comparador trade a trade; R2.7 fórmulas y
  métricas; R2.6 calibración de tolerancias y aprobación por escrito (D9).
  Sin la entrega R0.6 solo cabe preparar formato e importador contra un
  fixture sintético pequeño; no se declara paridad hasta tener la muestra
  real.
  Avance 2026-12-23: importador MT5 con validación e informe (R2.1),
  almacenamiento local .sqt en streaming con roundtrip e integridad
  (R2.2) y motor de backtest sobre ticks (R2.3: señales con velas
  cerradas, ejecución en el primer tick posterior al bid/ask real sin
  sumar el spread modelado, stop/objetivo/trailing al precio del tick que
  los toca, comparación barras vs ticks y corrida registrada con
  mode='ticks'). La búsqueda sigue en barras; ticks para validar.
  Pendiente de H4: paridad trade a trade contra el reporte de Strategy
  Tester (R2.5, bloqueada por la entrega R0.6), tolerancias D9,
  zona horaria D10 y la configuración MT5 completa de R2.4.
  Avance 2026-12-30: paridad contrastada en el Windows de Jesús con
  muchas operaciones y D9 aprobada (mismas operaciones, diferencia de
  beneficio hasta 2 USD por operación; ver tabla de decisiones).
- **H5:** R3.1 representación completa sobre el diseño de H3, con el máximo
  de 3 condiciones de entrada como regla del modelo; R3.3 MACD y CCI con
  fixtures (validar también SMA/EMA/RSI/ATR); R3.4 los 11 patrones con
  fixtures y no-lookahead; R3.2 bloques AND/OR rechazando reglas que superen
  el máximo; R3.5 conexión con SL/TP/trailing; R3.7 edición con recálculo e
  invalidación; R3.6 matriz método × dirección × timeframe; R3.8
  semilla/presupuesto/diagnóstico; R3.9 escalado en Windows contra el
  presupuesto de R0.5. Indicadores y patrones pueden adelantarse en paralelo
  a H4 si hay capacidad, porque sus fixtures no necesitan ticks; la
  integración con búsqueda, no.
  Avance 2026-12-23: regla común implementada (dirección + 1..3 condiciones
  + salida fuera del conteo) compartida por generador, editor, backtest en
  barras y ticks, robustez y exportador MQL5, con validación única que
  rechaza más de 3 condiciones, repetidas y parámetros fuera de rango.
  Catálogo: 8 indicadores (cruce de medias, precio frente a EMA/SMA, RSI,
  MACD, CCI, ruptura, volatilidad ATR) y los 11 patrones; por dirección 14
  tipos utilizables y 469 formas de regla (938 entre compra y venta) antes
  de variar parámetros. Combinación con estado: se entra cuando todas las
  condiciones están activas y alguna da su evento en la vela cerrada; no
  hay bloques OR anidados. Las 3 plantillas históricas se convierten sin
  cambiar señales ni resultados (test de equivalencia) y las estrategias
  guardadas antiguas siguen abriendo. El generador explora el catálogo
  completo en ambas direcciones (la plantilla elegida es semilla, no
  encierro), muta añadiendo/quitando/cambiando condiciones sin salir de
  1..3, mantiene el mínimo de operaciones configurable y prefiere menos
  condiciones a igualdad de resultado. Ficha con contador «N de 3» y editor
  que bloquea la cuarta.
  Avance 2026-12-26 (detalles menores de H5, sin reordenar el plan):
  R3.6, cobertura equilibrada por defecto en la exploración (celdas método
  elegido/libre × compra/venta, 6 por celda en la población inicial y 3
  por celda en cada tanda de exploración; desactivable para reproducir la
  asignación histórica) y matriz automatizada 3 métodos × compra/venta ×
  7 timeframes × 2 especificaciones de símbolo sin ramas por par.
  R3.8, semilla de búsqueda visible y editable tras «Opciones avanzadas»
  (de serie 1000, la histórica; misma semilla + mismos datos/configuración
  = mismas candidatas, testeado), presupuesto que manda (la última tanda
  se recorta; total evaluado = presupuesto) y diagnóstico en sencillo al
  terminar: probadas/pasaron/guardadas, cobertura y descartes por
  categoría, explicando que cero guardadas no es un fallo.
  R3.9, benchmark reproducible con datos sintéticos
  (`cargo test --release benchmark_escalado_r39 -- --ignored --nocapture`,
  Linux, CPU compartida): 43.000 velas y presupuesto 480 en ~1,5–1,7 s
  (~300 candidatas/s), presupuesto 1920 en ~6,4 s, robustez estricta
  sobre 43.000 velas en ~1,8–1,9 s y RSS máximo ~35 MB en todo el
  benchmark; el coste crece de forma aproximadamente lineal con
  velas × candidatas. Optimización segura: ATR compartido por tanda y
  conteo de descartes sin JSON, con test de resultados idénticos
  (~10–25 % más rápido en las mediciones). Pendiente de H5: escalado y
  prueba manual en Windows/MetaEditor y el presupuesto D8 con mediciones
  en su máquina; sin prometer rendimiento nativo desde Linux.
- **H6:** R4.1 separación IS/OOS/holdout; R4.6 invalidación; R4.3 Monte
  Carlo no tautológico; R4.2 fórmulas reproducibles sobre ticks; R4.4 gates
  explicables; R4.5 ranking transparente que no bloquea la exportación.
  R4.1 y R4.6 pueden avanzar durante H4/H5; la calibración final espera a
  los ticks.
- **H7:** R5.1 generador MQL5 desde la representación común, respetando el
  máximo de 3 condiciones de entrada; R5.2 lotaje/riesgo/límites/SL/TP/
  trailing; R5.6 hash, supuestos y checklist por export; R5.4 compilación
  de cada fixture en MetaEditor y Tester con ticks reales; R5.5 hedging y
  netting. R5.3, retirar MT4, ya está hecho por D4 (2026-12-23) y no es
  trabajo de este hito. Avance 2026-12-24: número mágico estable por
  estrategia y gestión solo de posiciones propias (con guarda netting),
  lotaje fijo del backtest por defecto y riesgo porcentual opcional con
  límites min/max/step del broker (bajo el mínimo no opera), rechazos del
  broker registrados con motivo, distancia mínima de stop respetada e
  identidad del EA (símbolo/timeframe esperados con guarda, huella de
  estrategia+configuración y versiones). Pendiente de H7: R5.4, compilar
  en MetaEditor y contrastar en Strategy Tester con ticks reales, que
  necesita el Windows de Jesús; sin eso no hay paridad demostrada.
- **Punto aislado 2026-12-26 (sin reordenar el plan):** reorganización
  visual aprobada por Jesús tras la comprobación de sencillez: menú en dos
  niveles (camino normal visible, resto tras «Avanzado», sin perder
  pantallas), apartado de Documentación en sencillo con glosario buscable,
  ayuda contextual discreta («?» pequeño con explicación en el sitio y
  «ver más» en letra pequeña) y Constructor/ficha en modo simple con lo
  avanzado a un clic. Solo presentación: sin cambios de motor ni de valores
  por defecto. La sencillez se testea de verdad durante la Demo (H8).
- **Punto aislado 2026-12-27 (sin reordenar el plan):** decisión de Jesús:
  la paridad con StrategyQuant no le interesa ni como referencia ni como
  número; quería copiar la funcionalidad y, teniéndola, la app se hace a
  su gusto. La pantalla «Paridad» pasa a «Ideas futuras» (tras
  «Avanzado»): solo las funcionalidades que el original tiene y
  SophieQuant aún no, o en parte, con para qué sirven y si encajan con
  una app sencilla. Fuera la cifra, `src/data/parity.json` y su
  generador; la fuente es `src/data/ideas-futuras.json`, editada a mano.
  La paridad con MT5 (backtest vs Strategy Tester) es otra cosa y sigue
  en H4/H7.
- **Punto aislado 2026-12-27 (sin reordenar el plan):** botón «Guardar
  .mq5» en Exportar a MT5, aprobado por Jesús: el EA generado se guarda
  directamente como fichero (diálogo nativo en escritorio, descarga en
  navegador) con nombre seguro de estrategia, símbolo, timeframe y
  compra/venta, sin copiar/pegar; copiar código queda como alternativa
  discreta. El guardado nativo en Windows queda por verificar en su
  máquina, como el resto de H7.
- **H8:** R6.1 checklist manual completo; R6.2–R6.5 Demo de validación,
  solo en este hito y sin Demo exploratoria previa (D6): 8 semanas para comprobar si diseñar y seguir varias estrategias distintas resulta sencillo; las 50 operaciones por estrategia quedan como evidencia estadística aparte y no bloquean el cierre de esas 8 semanas; R7.1 instalador
  Windows de uso personal; R7.3 backup/restore cerrado (ensayado en H2);
  R7.4 artefactos versionados con hashes para uso personal (D7: sin
  licencia de distribución, publicación, soporte ni firma como requisitos);
  R7.5 cero S1/S2 abiertos y gates completos o excepción firmada. R7.2
  queda diferida por D3 y no bloquea el cierre.

### Camino crítico y carriles paralelos

```text
H0 integrar rama/CI ── H1 retest Windows ── H2 línea base 0A ── H3 motor long/short ──┐
                                                                                      ├─ H4 ticks/paridad MT5 ── H5 reglas ── H6 robustez ── H7 export MT5 ── H8 Demo + cierre Windows
Carril de Jesús:  entrega R0.6 (ticks, velas y reporte MT5, D2) ──────────────────────┘        (observación Demo al final)
```

- **Camino crítico:** H0 → H1 → H2(0A) → H3 → H4 → H5 → H6/H7 → H8. Los dos
  tramos que no se comprimen con más código son la entrega de datos R0.6 y
  la observación en Demo.
- **Carril plataforma/QA (paralelo):** CI, benchmark Windows, backup/restore,
  documentación y matriz de aceptación.
- **Carril MT5 (paralelo, de Jesús):** export de ticks y velas, reporte de
  Tester, compilaciones en MetaEditor, zona horaria y sesiones del broker
  (D10, a registrar junto a la entrega D2).
- **Carril diseño (paralelo):** representación común de regla antes de H3,
  holdout e invalidación (H6) e indicadores/patrones con fixtures (parte de
  H5).


## Fases y tareas

Tamaños relativos: **S** pequeña, **M** mediana, **L** grande, **XL** muy
grande. No son fechas ni compromisos de duración; se revisarán tras inspeccionar
el código al iniciar cada fase. No se empieza una fase mientras no se cumplan
sus dependencias, con la única precisión de la Fase 0: su gate se parte en
0A (línea base) y 0B (R0.6), y la Fase 1 puede empezar con 0A cerrado y
R0.6 en curso.

### Fase 0 — Congelar alcance y establecer una línea base

**Dependencias:** ninguna.
**Tamaño estimado:** M.

| ID | Tarea | Criterio medible de salida |
|---|---|---|
| R0.1 | Convertir `PRUEBAS_MANUALES.md`, la matriz de funcionalidades y esta hoja de ruta en una matriz única con ID, prioridad, estado, prueba y responsable. | Cada requisito de 1.0 tiene al menos un test automatizado o un caso manual; todo lo fuera de alcance está etiquetado y no bloquea la versión. |
| R0.2 | Registrar el commit, versiones de Rust/Node/Tauri/MT5, versión de Windows, configuración del símbolo y copias aisladas de DB/datasets de QA. | Otra persona puede reconstruir el entorno de QA en Windows sin usar la base habitual ni credenciales del usuario. |
| R0.3 | Ejecutar la suite existente y los recorridos manuales aplicables en Windows; clasificar cada caso como pasa/falla/bloqueado/no aplica. | Cero estados ambiguos; cada fallo tiene pasos, evidencia y bug ID. No se cuenta ningún bloqueado como aprobado. |
| R0.4 | Auditar los huecos actuales de motor, UI, exportación y persistencia contra el alcance acordado. | Inventario con archivo/módulo, cambio necesario, dependencias y tests; ningún requisito se declara terminado solo por aparecer en la UI. |
| R0.5 | Medir el uso actual de CPU, RAM y tiempo para 43.000 barras H1 y búsquedas repetibles en Windows. | Benchmark reproducible con dataset/configuración y hardware documentados; acordar presupuesto de recursos y tiempos antes de optimizar (decisión D8). |
| R0.6 | Recibir y reproducir los ticks bid/ask y las velas de GBPUSD H1 2018–2026 exportados del MT5 de Jesús (D2), junto con el reporte del Strategy Tester de la estrategia de referencia. | Dataset, intervalo, especificación del símbolo, zona horaria del servidor y ajustes de tester están disponibles, anonimizados y con hash/identificador reproducible; si no, se detiene R2 y se elige otro conjunto de referencia. |

**Gate 0A (línea base):** alcance y línea base aprobados sin R0.6; no hay
requisitos sin prueba asignada. Habilita el inicio de la Fase 1.

**Gate 0B (datos MT5):** R0.6 entregado y reproducible. Habilita la Fase 2;
no bloquea la Fase 1.

**Seguimiento inicial (2026-11-20):** matriz de aceptación en
[`replica/acceptance-matrix.md`](replica/acceptance-matrix.md) y evidencia/
pendientes en [`replica/phase0-baseline.md`](replica/phase0-baseline.md).
Automatización Windows inicial: Rust 94/94, Playwright 115/115 y build frontend
correctos. R0.1, R0.2, R0.3, R0.4 y R0.5 siguen parciales; R0.6 está bloqueado
hasta disponer del tick export y del reporte reproducible de MT5. La Fase 0 no
está cerrada.

**Actualización Fase 0 (2026-11-20):** se ejecutó Tauri con el perfil aislado
`com.sophiequant.qa`. En fixtures sintéticas pasaron B1/B2/B6/C1; la exportación
CSV fue verificada en disco y se importaron 43.000 barras H1 sin filas
descartadas ni alertas de calidad. Dos búsquedas de 10 objetivos con robustez
estricta guardaron 10/10 y dieron el mismo resumen; la segunda incluyó muestreo
de recursos aproximadamente cada segundo. En el Banco, C4/C6 pasaron sus
criterios; C5 falló por dirección inicial de orden (BUG-021) y C7 completó
20/20 con resultados FAILED, aunque la ficha no cargó los veredictos previos
(BUG-022).
La línea base y los pendientes están en
[`replica/phase0-baseline.md`](replica/phase0-baseline.md); la matriz refleja el
avance. R0.5 aún requiere acordar el presupuesto con mediciones comparables en
Windows (el benchmark Linux de la versión 1.0 queda diferido por D3). R0.6
sigue pendiente de la entrega de ticks, velas y reporte de MT5 en ubicación
de QA.

**Actualización (2026-12-21/22):** suites verificadas en entorno de
compilación y tests: Rust 94/94, Playwright + accesibilidad 116/116 y
contraste AA 18/18. Clon limpio y BUG-021/BUG-022 corregidos en la rama local
`fix/clon-limpio-bugs-021-022`, sin push y con el CI aún sin ejecutar en
GitHub; falta el retest manual C5–C7 en Tauri/Windows. Decisiones D2, D3 y
D5 aprobadas el 2026-12-22 (ver tabla de decisiones). La Fase 0 sigue sin
cerrar.

### Fase 1 — Modelo de órdenes y motor long/short

**Dependencias:** R0.4 y gate 0A. No depende de R0.6.
**Tamaño estimado:** XL.

Antes de esta fase se adelanta el diseño mínimo de la representación común
de regla (R3.1): documento de diseño y tipos compartidos, sin UI todavía,
incluido el máximo de 3 condiciones de entrada de D5 como regla del modelo.

| ID | Tarea | Criterio medible de salida |
|---|---|---|
| R1.1 | Representar explícitamente BUY/SELL, apertura/cierre, tamaño, precio, tiempo, SL/TP y motivo de salida en el modelo de operación. | Tests unitarios cubren apertura, cierre, reversión y datos inválidos para ambos sentidos; no hay operaciones short registradas como long. |
| R1.2 | Implementar el ciclo de vida de órdenes en barras y ticks, con fill, spread bid/ask, slippage, comisión, swap y restricciones del símbolo. | Fixtures conocidos producen fills reproducibles; cada coste aparece en el detalle del trade y en el P&L. |
| R1.3 | Implementar SL/TP simétricos para long/short y la prioridad de ejecución cuando una barra/tick toca más de un nivel. | Casos de stop, target, gap y señal de salida tienen resultado esperado explícito y tests para ambas direcciones. |
| R1.4 | Añadir lote fijo y riesgo porcentual, normalizando volumen a min/max/step del símbolo; admitir una posición por defecto y límite configurable. | Tests para tamaño mínimo, máximo, step, balance insuficiente, riesgo cero/negativo y límites de posiciones; no se emite una orden fuera de los límites del instrumento. |
| R1.5 | Implementar trailing stop configurable y persistir la configuración usada en cada corrida. | Tests de movimiento del trailing en long/short; resultados históricos conservan los parámetros de ejecución que los produjeron. |
| R1.6 | Definir el comportamiento netting/hedging en el modelo de posiciones y mantener una capa común de reglas. | Tests de contrato de órdenes pasan en ambos modos; las diferencias deliberadas quedan documentadas. Hedging se valida primero. |

**Gate de fase:** los tests de contrato del motor pasan para long y short; costes,
tamaño y modo de cuenta no tienen valores silenciosos por defecto.

### Fase 2 — Datos tick y fidelidad del backtest

**Dependencias:** R0.6 (gate 0B) y R1.1–R1.3.
**Tamaño estimado:** XL.

| ID | Tarea | Criterio medible de salida |
|---|---|---|
| R2.1 | Diseñar/importar ticks bid/ask de MT5 con timestamp, orden, símbolo y metadatos de broker, guardando el export original con hash. | Importar un archivo de referencia reproduce cantidad, primer/último timestamp y precios; duplicados, orden inválido, huecos y spreads imposibles se reportan y no se ocultan; ninguna limpieza altera el original. |
| R2.2 | Añadir validación y almacenamiento eficiente de ticks, sin reemplazar el flujo CSV/QFD de barras. | Roundtrip de importación/exportación preserva los datos; prueba del dataset de referencia no supera el presupuesto RAM acordado en R0.5. |
| R2.3 | Implementar ejecución tick-a-tick en bid/ask con spreads variables, stops, gaps, slippage y swaps. | Un conjunto pequeño de escenarios manualmente calculados coincide con cada trade y su P&L; no se usa el cierre de barra como sustituto silencioso del tick. |
| R2.4 | Replicar y guardar los ajustes relevantes de MT5: símbolo, divisa de cuenta, balance, apalancamiento, volumen, comisión, swap, spread y tipo de fill. | Una corrida se puede repetir desde la configuración persistida; faltantes o discrepancias de configuración detienen la comparación con mensaje explícito. |
| R2.5 | Comparar trade por trade con Strategy Tester para GBPUSD H1 de referencia y generar informe de diferencias. | 100% de coincidencia en número de operaciones y dirección; timestamps dentro de la tolerancia acordada; SL/TP teóricos al tick; diferencias de fills y métricas informadas por trade/métrica. |
| R2.6 | Calibrar tolerancias numéricas de precios de ejecución y métricas y aprobarlas con el usuario antes de fijarlas como gates de release. | Documento de calibración con error absoluto/relativo, percentiles y máximo para cada campo; las tolerancias aprobadas se convierten en tests de regresión. |
| R2.7 | Documentar fórmulas y convenciones para PF, net/gross, DD, win rate, recovery, Sharpe/Sortino y operaciones. | Para el informe MT5 de referencia, cada métrica queda dentro de su tolerancia aprobada; cada diferencia tiene causa conocida o mantiene la fase bloqueada. |

**Gate de fase:** informe de paridad aprobado en la muestra congelada; no se declara
tick-accurate mientras existan trades omitidos/fantasma o una métrica fuera de
tolerancia.

### Fase 3 — Lenguaje de reglas, métodos y búsqueda

**Dependencias:** R1 y R2. Los fixtures de R3.3/R3.4 pueden adelantarse en
paralelo a la Fase 2; la integración con búsqueda espera a ambas.
**Tamaño estimado:** XL.

| ID | Tarea | Criterio medible de salida |
|---|---|---|
| R3.1 | Diseñar una representación de regla compartida por generador, editor, backtest y exportador, con el máximo de 3 condiciones de entrada (D5) como regla del modelo. | Una regla serializada se carga, edita, recalcula y exporta sin traducirla a una lógica distinta; test de contrato cubre cada nodo soportado; una regla con más de 3 condiciones de entrada se rechaza en todas las vías. |
| R3.2 | Añadir bloques AND/OR con condiciones de entrada/salida y reglas de dirección, sin superar el máximo de 3 condiciones de entrada. | UI crea, valida, guarda y vuelve a abrir reglas; condiciones incompletas o que superen el máximo se rechazan con error legible; tests cubren combinaciones anidadas permitidas; el número de condiciones de entrada es visible. |
| R3.3 | Implementar SMA, EMA, RSI, ATR, MACD y CCI con contratos de valores, warm-up y señales. | Para cada indicador hay fixtures numéricos de referencia y pruebas de índices iniciales, NaN, datos insuficientes y uso long/short. |
| R3.4 | Implementar el catálogo inicial de patrones de velas acordado. | Cada uno de los 11 casos enumerados en alcance tiene fixtures positivos y negativos, criterios explícitos de OHLC y pruebas de no-lookahead. |
| R3.5 | Conectar entradas y salidas por señal con SL/TP/trailing y los parámetros que controla el usuario. | Toda combinación visible se puede ejecutar; combinación no soportada se deshabilita o explica, nunca se ignora en silencio. SL/TP/trailing no cuentan en el máximo de condiciones de entrada. |
| R3.6 | Mantener la selección del método por búsqueda, pero hacer común el motor para todos los símbolos/timeframes Forex admitidos. | Matriz automatizada método × dirección × timeframe valida que no hay ramas codificadas a un par específico; cambiar par no requiere editar código. |
| R3.7 | Permitir edición individual de parámetros y creación de una copia de prueba recalculada. | El cambio persiste, muestra métricas nuevas y marca como obsoletas las métricas/veredictos anteriores; la edición no puede superar el máximo de condiciones de entrada. |
| R3.8 | Añadir diagnóstico de diversidad, presupuesto, semilla, progreso, pausa/cancelación y razones de descarte. | Una búsqueda determinista se reproduce con la misma semilla; el total evaluado coincide con el presupuesto/lotes reportados; no se guardan estrategias que incumplen filtros de creación ni el máximo de condiciones de entrada. |
| R3.9 | Validar escalado en los límites acordados en R0.5, incluyendo el dataset de barras de referencia y el tick dataset, en Windows. | No hay OOM ni bloqueo de UI; CPU/RAM/tiempo medidos y comparados con el presupuesto publicado. Si no alcanza, optimización queda como tarea antes de pasar. |

**Gate de fase:** todos los bloques, métodos, parámetros y métricas de búsqueda
tienen un único significado entre edición, cálculo y exportación, y ninguna
estrategia supera las 3 condiciones de entrada.

### Fase 4 — Robustez, overfitting y selección informada

**Dependencias:** R2.5–R2.7 y R3 para el cierre. R4.1 y R4.6 pueden avanzar
durante las Fases 2 y 3.
**Tamaño estimado:** L.

| ID | Tarea | Criterio medible de salida |
|---|---|---|
| R4.1 | Separar IS, OOS y holdout final no utilizado para escoger parámetros. | Tests demuestran que búsqueda/optimización no lee el holdout; interfaz identifica cada segmento y su tamaño. |
| R4.2 | Revisar WFE, walk-forward, Monte Carlo, SPP y perfil con datos/ticks y cálculos reproducibles. | Cada prueba tiene fórmula, muestra, semilla/configuración y resultado persistido; errores o muestra insuficiente quedan como pendientes, no PASS. |
| R4.3 | Revisar las pruebas MC para que cada perturbación mida una hipótesis definida y no sea tautológica. | Tests con secuencias conocidas detectan el fallo esperado; cada resultado identifica test, iteraciones, métrica y percentiles. |
| R4.4 | Mantener gates independientes y explicar los fallos por candidato. | Cada estrategia muestra pass/warn/fail/pending por gate y evidencia; el agregado coincide con el detalle y sus conteos pueden solaparse. |
| R4.5 | Implementar recomendación/ranking transparente por evidencias de robustez, sin bloquear exportación a quien supera filtros de creación. | Test prueba que un candidato con filtro base aprobado pero gate de robustez fallido se puede exportar, pero no se etiqueta como robusto ni se recomienda por encima de uno mejor validado sin explicación. |
| R4.6 | Invalidar resultados al cambiar estrategia, dataset, configuración del motor o versión de fórmula. | Un cambio en cada uno de esos campos invalida score/veredicto; no se reutiliza evidencia perteneciente a otra corrida. |

**Avance H6 (2026-12-23, local, pendiente de CI y de calibración con datos
reales):** segmentos entrenamiento 50 % / validación OOS 30 % / holdout
final 20 % sin solape; la búsqueda, Monte Carlo, SPP y perfil solo leen
entrenamiento, la calificación usa validación y el holdout es lectura final
en la ficha. Señal de vela cerrada ejecutada en la apertura siguiente y
cierre forzado al final de cada tramo. WFE solo vale si entrenamiento y
validación ganan, con mínimo de operaciones y drawdown ≤ 30 %. Sin
evidencia suficiente o con NaN nunca hay PASS. SPP aprueba por perturbar
parámetros (incluida la salida, 20 intentos); revertir señales es
diagnóstico, no puerta. Perfil en meseta contigua sobre entrenamiento,
también SL/TP. Veredictos con huella de regla/datos/configuración/versión
e invalidación al editar la regla; aviso de comparaciones múltiples con el
número de candidatos probados. Queda pendiente la calibración final con
ticks/paridad MT5 (R2.5–R2.7) y la revisión en Windows.

**Calibración con datos reales (2026-12-29):** dos generaciones en release
en el Windows de Jesús (GBPUSD H1 semilla 1000 y H4 cruce de medias semilla
555, PF ≥ 1,15, DD ≤ 35 %, robustez estricta) dieron 0/100 calificadas,
con perfil puntual en 99–100/100 y SPP frágil en 96–98/100: los umbrales
eran inalcanzables, no exigentes. Se calibró sin falsos PASS: perfil con
barrido local 0,6×–1,7× y meseta alcanzable (zona contigua ≥ 30 % del
rango al ≥ 70 % del mejor; puerta: sin puntuales y mayoría en meseta),
SPP por retención de la ventaja (mediana ≥ mitad del beneficio y ≥ 60 %
de perturbaciones rentables), límite Monte Carlo de drawdown 1,5× + 3
con tope absoluto del 30 %, y búsqueda que acumula un pool triple y
elige finalistas premiando evidencia y drawdown bajo con PF capado (un
PF 999 con pocas operaciones ya no gana). WFE ≥ 50 %, mínimo de 30
operaciones OOS, validación rentable y «sin evidencia nunca es PASS» no
se tocaron. Versión del método de robustez: 4. Pendiente repetir la
generación H4 semilla 555 en su Windows y comparar el diagnóstico.

**Gate de fase:** overfitting, falta de datos y gates fallidos no producen falsos
PASS; la recomendación no se confunde con garantía de rentabilidad.

### Fase 5 — MT5: exportación y ejecución equivalente

**Dependencias:** R1, R2.6–R2.7 y R3.
**Tamaño estimado:** XL.

| ID | Tarea | Criterio medible de salida |
|---|---|---|
| R5.1 | Generar MQL5 desde la representación común para todos los indicadores, patrones, long/short y salidas del alcance, respetando el máximo de 3 condiciones de entrada. | Test de contrato comprueba que cada nodo de regla tiene traducción; funciones no traducibles impiden exportar e identifican el nodo. |
| R5.2 | Implementar lotaje fijo/riesgo porcentual, límites de volumen, SL/TP, trailing y gestión de órdenes. | EA y motor producen la misma decisión para escenarios de referencia; se incluyen hedging y netting, priorizando hedging. |
| R5.3 | ~~Quitar MT4 del flujo de usuario y de los claims/documentación de 1.0~~ **Hecho el 2026-12-23 por D4**, sin esperar a esta fase: generador MQL4 eliminado, sin opción MT4 en UI ni en documentación de usuario. | No hay selección MT4 en UI ni instrucciones que prometan soporte MT4; la regresión (Rust y e2e F08-E2) confirma que exportar produce solo MQL5/`.mq5` y que `mql4`/`mt4` se rechazan. |
| R5.4 | Compilar cada fixture exportado con MetaEditor y ejecutar el EA en Strategy Tester con ticks reales. | Cero errores y warnings en el código generado; dirección/operaciones y comportamiento de órdenes comparados con los resultados de SophieQuant. Cualquier warning de herramienta/dependencia se documenta y justifica. |
| R5.5 | Probar hedge y netting en MT5 Tester y Demo con el mismo conjunto de órdenes. | Casos de entrada, cierre, reversión, SL, TP, trailing, rechazo por volumen y reinicio del EA cumplen los resultados esperados en ambos modos. |
| R5.6 | Incorporar una verificación del EA y una checklist de supuestos antes de exportar. | Cada export incluye hash de estrategia/configuración, versión del motor, símbolo, timeframe y advertencias; no afirma que el bot vaya a ser rentable. |

**Gate de fase:** todo `.mq5` del alcance compila y replica las reglas soportadas;
no hay diferencias críticas de dirección, tamaño ni gestión de órdenes.

### Fase 6 — Validación pre-puesta en Demo

**Dependencias:** Fases 4 y 5.
**Tamaño estimado:** L de ingeniería + mínimo 8 semanas de observación
(mínimo confirmado por D6 el 2026-12-23). Esta fase es el único sitio de la
Demo: no hay Demo exploratoria temprana en fases o hitos anteriores.

| ID | Tarea | Criterio medible de salida |
|---|---|---|
| R6.1 | Ejecutar el checklist manual de escritorio y registrar versión, configuración, evidencia y estado de cada caso. | Todos los casos aplicables pasan; los no aplicables tienen motivo; cero casos bloqueados se contabilizan como aprobados. |
| R6.2 | Correr varias estrategias distintas en Demo MT5 durante 8 semanas, registrando si diseñar y seguirlas resulta sencillo y dónde se duda. | Las 8 semanas están acreditadas con el registro semanal de sencillez. Las 50 operaciones cerradas por estrategia se cuentan como evidencia estadística aparte: si faltan, esa evidencia queda inconclusa y continúa contando, pero no bloquea el cierre de las 8 semanas ni se extrapola. |
| R6.3 | Comparar señales, órdenes, lote, SL/TP, cierres y errores entre EA y logs de MT5 Demo. | Cero errores críticos y cero discrepancias de regla/gestión no explicadas; cualquier desviación de fill se evalúa con las tolerancias aprobadas en R2.6. |
| R6.4 | Guardar los informes completos del Tester y Demo sin credenciales ni datos de cuenta sensibles. | Evidencia reproducible asociada a la versión exacta del EA, hash de estrategia, broker/símbolo y configuración anonimizada. |
| R6.5 | Revisar resultados desfavorables sin cambiar umbrales a posteriori para hacerlos pasar. | Todo cambio de regla crea una nueva versión de estrategia y reinicia sus validaciones afectadas. |

**Gate de fase:** las 8 semanas cierran con cero errores críticos,
discrepancias dentro de la tolerancia D9 y el registro de sencillez
completo. Marcar una estrategia como «con evidencia en Demo» exige además
sus 50 operaciones cerradas, contadas aparte sin bloquear ese cierre.
Un resultado negativo es un resultado válido de QA, no un fallo del test.
No hay Demo exploratoria temprana (D6): la observación en Demo empieza en
esta fase, al final, y su reloj de 8 semanas no se adelanta.

### Fase 7 — Instalador Windows y cierre 1.0

**Dependencias:** Fases 0–6.
**Tamaño estimado:** L.

| ID | Tarea | Criterio medible de salida |
|---|---|---|
| R7.1 | Crear build instalable local para Windows; SophieQuant no depende de una API o servidor remoto propio. | Instalar, iniciar, importar un dataset, ejecutar una búsqueda y recuperar resultados en Windows sin entorno de desarrollo. |
| R7.2 | **Diferida por D3:** app nativa Linux y MT5 bajo Wine. No forma parte de la 1.0 ni bloquea su cierre; se reabriría solo con una decisión explícita de dar salida a Linux. | Sin criterio de salida en la 1.0. Si se reabre, se definirá entonces el equipo, la distribución y el smoke test. |
| R7.3 | Verificar migración/backup/restore de SQLite y datasets. | Restaurar una copia en una instalación limpia reproduce banco, datos y resultados; migraciones preservan datos de la versión anterior. |
| R7.4 | Preparar artefactos versionados para Windows con hashes, requisitos, guía y limitaciones conocidas, para uso personal (D7). Sin licencia de distribución, publicación, soporte a terceros ni instalador firmado como requisitos de 1.0. | Artefacto Windows instalable en el equipo de Jesús; hash verificable; guía explica importar ticks, configurar MT5 y ejecutar Demo con seguridad, con el aviso de no garantía de rentabilidad. |
| R7.5 | Cerrar defectos de la 1.0 personal (sin compromiso de soporte a terceros, D7). | Suite automatizada completa verde, cero bugs S1/S2 abiertos, checklist manual aplicable cerrada y matriz de funcionalidades de 1.0 completa o con excepción firmada. |

**Gate de salida 1.0:** se cumplen las reglas de aceptación, el instalador
Windows de uso personal pasa smoke tests, MT5 compile/test/demo tiene
evidencia y las limitaciones quedan escritas en la guía. Publicar el
producto, licenciarlo o dar soporte no forman parte del gate (D7).

## Dependencias principales

```text
Fase 0A (línea base)
  └─ Fase 1 (órdenes long/short y costes)
Fase 0B (R0.6: ticks, velas y reporte MT5, D2)
  └─ con Fase 1 → Fase 2 (ticks y paridad MT5)
       ├─ Fase 3 (reglas y búsqueda, máx. 3 condiciones de entrada)
       └─ Fase 4 (robustez y overfitting) ← también necesita Fase 3
Fases 1 + 2.6/2.7 + 3
  └─ Fase 5 (EA MQL5)
Fases 4 + 5
  └─ Fase 6 (Tester/Demo)
Fases 0–6
  └─ Fase 7 (instalador Windows y cierre 1.0; R7.2 Linux diferida por D3)
```

## Criterios globales de cierre

- `cargo test`, build frontend, suite Playwright/accesibilidad y build Tauri
  Windows pasan en el commit de release. El CI en Ubuntu es entorno de
  compilación/tests, no una plataforma de producto (D3).
- Cero bugs S1/S2 abiertos; todo bug restante tiene workaround, prioridad y
  decisión de incluir/excluir registrada.
- Cada caso manual aplicable de `PRUEBAS_MANUALES.md` tiene evidencia y estado;
  ningún caso bloqueado se declara aprobado.
- El motor no da falsos PASS en filtros, resultados OOS, Monte Carlo, SPP,
  perfiles, métricas o ejecución de órdenes.
- Ninguna estrategia generada, editada o exportada supera las 3 condiciones
  de entrada (D5).
- La comparación con MT5 satisface los umbrales aprobados en calibración; los
  umbrales son reproducibles y versionados.
- El EA solo se marca «validado en Demo» al completar su gate temporal y de
  muestra.
- La matriz de funcionalidades identifica explícitamente lo implementado,
  excluido o aplazado, incluido Linux diferido. «Versión final» significa
  alcance 1.0 cerrado, no paridad ilimitada con otros productos ni
  rentabilidad garantizada.

## Decisiones

| ID | Decisión | Estado | Bloquea |
|---|---|---|---|
| D1 | Subir la rama de fixes y abrir PR, o seguir en local | **Pendiente.** Jesús decidió el 2026-12-21 revisar en local antes de cualquier push | H0 |
| D2 | Origen de ticks, velas y reporte MT5 de R0.6 | **Aprobada el 2026-12-22:** salen del MT5 de Jesús, que puede pasar el reporte. Entrega pendiente; broker, símbolo, periodo, zona horaria y estrategia de referencia por concretar; reporte anonimizado | H4 (gate 0B) |
| D3 | Plataformas de la 1.0 | **Aprobada el 2026-12-22:** solo Windows de momento; Linux diferido fuera del alcance actual | Alcance, H2 y H8 |
| D4 | Momento de retirar MT4 de documentación, UI y código | **Aprobada el 2026-12-23:** fuera ya, también el código, sin esperar a H7. Ejecutada: R5.3 hecho, exportar solo MQL5/`.mq5` | — (cerrada) |
| D5 | Catálogo de reglas y complejidad por estrategia | **Aprobada el 2026-12-22:** 11 patrones actuales e indicadores previstos; máximo 3 condiciones de entrada por estrategia, sin contar SL/TP/trailing | H3 (diseño de regla) y H5 |
| D6 | Demo exploratoria temprana y alcance de la Demo | **Aprobada el 2026-12-23 y ajustada el 2026-12-30:** sin Demo exploratoria temprana; la Demo va al final (H8) con 8 semanas para comprobar si diseñar y seguir varias estrategias distintas resulta sencillo; las 50 operaciones por estrategia quedan como evidencia estadística aparte y no bloquean el cierre de esas 8 semanas | H8 |
| D7 | Herramienta personal o producto publicable | **Aprobada el 2026-12-23:** herramienta personal, no producto publicable en 1.0; fuera licencia/publicación/soporte/instalador firmado como requisitos, con aviso de no garantía por honestidad | H8/R7.4 |
| D8 | Presupuesto de CPU/RAM/tiempo en Windows y tamaño máximo operativo de datasets tick | **Medido en la práctica el 2026-12-29** en el Windows de Jesús (equipo de 8 GB) en versión release: generar GBPUSD H1 sobre barras 2020–2026 tardó unos 10 s, CPU al 100 % (89 % la app), memoria estable y Banco sin tirones (el tirón era el modo desarrollo). No hay problema de recursos para el uso actual; presupuesto formal pendiente de confirmación de Jesús si se quiere fijar un número | Cierre de H2/R0.5 |
| D9 | Tolerancias numéricas de paridad MT5 | **Aprobada por Jesús el 2026-12-30:** mismas operaciones y diferencia de beneficio de hasta 2 USD por operación. Contrastes en el año de ticks GBPUSD 2026-01-02 a 2026-12-24: (1) 2026-12-29, SophieQuant 2 operaciones −33,90 USD frente a Strategy Tester 2 operaciones −32,10 USD, diferencia 1,80 USD; (2) 2026-12-30, «Volatilidad ATR 17 sobre su media de 81 + MACD 10/26/8 · Venta» GBPUSD H4, SophieQuant con calentamiento 24 operaciones +208 USD frente a Tester con ticks reales y Retrasos a 0 ms 24 operaciones, todas cortas, +241,33 USD, diferencia 33 USD (aprox. 1,4 USD/operación), atribuible a costes supuestos. Dentro del margen aprobado | H4/R2.6 |
| D10 | Zona horaria del servidor y sesiones del broker para la muestra de referencia | **Resuelta el 2026-12-29:** el servidor de MT5 de Jesús va GMT+2 en invierno (01:58 en MT5 frente a 00:58 en Madrid) y previsiblemente GMT+3 en verano, el horario habitual de cierre de Nueva York; sesiones GBPUSD 00:00–23:59 hora servidor. SophieQuant trabaja en hora del servidor de MT5, la de los ticks importados: la hora de MT5 no se cambia, se adapta SophieQuant, para que las velas coincidan con MT5 | — (cerrada) |

Esta tabla sustituye a la lista de «decisiones que se congelan en Fase 0» de
la versión 1.0. La antigua decisión sobre distribución Linux queda cerrada
por D3: no hay Linux que distribuir en la 1.0.
