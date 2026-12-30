# Matriz de aceptación SophieQuant 1.0

Fuente normativa: [ROADMAP_FINAL.md](../ROADMAP_FINAL.md), versión 1.1 del
plan (2026-12-22): solo Windows de momento, Linux diferido fuera de la 1.0
(D3), y máximo de 3 condiciones de entrada por estrategia (D5). Los estados
de esta matriz son el estado inicial de Fase 0 salvo donde se indica lo
contrario. La guía manual
[PRUEBAS_MANUALES.md](../PRUEBAS_MANUALES.md) conserva los recorridos de UI;
`replica/test-plan.md` conserva los casos automatizados existentes. Esta matriz
une cada tarea de roadmap con la evidencia necesaria y evita marcar como
aprobado un test que aún no se ejecutó en su entorno real.

## Estados

- **Pendiente:** aún no ejecutado o no implementado.
- **Parcial:** hay evidencia, pero falta al menos un criterio o entorno.
- **Bloqueado:** requiere datos, plataforma o decisión aún no disponible.
- **Aprobado:** criterio completo en el entorno indicado y evidencia registrada.
- **Excluido:** fuera del alcance 1.0 aprobado.

El propietario del producto debe aprobar cambios del alcance, umbrales de MT5,
criterios de Demo y excepciones al gate final. Desarrollo/QA prepara y registra
la evidencia.

Nota 2026-12-27: la paridad con StrategyQuant deja de medirse (decisión de
Jesús: funcionalidad sí, número no). La pantalla «Paridad» es ahora «Ideas
futuras», una lista sin cifra de funcionalidades que el original tiene y
SophieQuant aún no. Ningún requisito de esta matriz depende de aquella
cifra; la paridad con MT5 (R2.5–R2.7) sigue como estaba.

| ID | Requisito de aceptación | Evidencia automatizada | Evidencia manual / plataforma | Estado inicial Fase 0 |
|---|---|---|---|---|
| R0.1 | Matriz única de alcance, estado y pruebas | Esta matriz + `replica/test-plan.md` | `PRUEBAS_MANUALES.md` | Parcial: matriz creada; falta auditoría funcional completa |
| R0.2 | Entorno y revisión reproducibles, sin usar datos/cuenta personal | Versiones y commit en `replica/phase0-baseline.md` | Perfil Tauri QA aislado y DB sintética verificados; backup pendiente | Parcial |
| R0.3 | Línea base automatizada y manual, con estados inequívocos | Rust, build, Playwright en `replica/phase0-baseline.md` | Tauri QA: B1/B2/B6/C1/C4/C6; C2/C7 parciales; C5 falló (BUG-021); C7 además reveló BUG-022. Resto de Tauri/MT5 pendiente | Parcial |
| R0.4 | Auditoría de gaps de motor, UI, exportación y persistencia | Matriz contra funcionalidades y contratos actuales | Auditoría central y C1 en Tauri; revisión completa de UI pendiente | Parcial |
| R0.5 | Benchmark repetible en Windows con carga acordada | Dos runs Windows de 10 objetivos/robustez estricta dieron el mismo resumen; el segundo tuvo muestreo de recursos en `replica/phase0-baseline.md` | Importadas 43k barras H1; dos búsquedas completadas en Windows; presupuesto acordado pendiente | Parcial |
| R0.6 | Dataset GBPUSD H1 2018–2026 y reporte MT5 reproducibles | Import/roundtrip/validación tick pendientes | Export ticks bid/ask y Strategy Tester | Bloqueado: exportación real aún no proporcionada |
| R1.1 | Modelo de operación BUY/SELL completo | Tests de contrato de Trade/order long/short | Ver operación y dirección en detalle/EA | Hecho en barras (2026-12-23): Direction en estrategia/trade, SL/TP y motivo de salida; una posición cada vez, sin reversión automática; banco/ficha muestran Compra/Venta |
| R1.2 | Ejecución con costes y bid/ask | Tests de fill/spread/slippage/commission/swap | Comparación de fills | Parcial: costes espejo en barras y ejecución tick a tick con bid/ask real; desglose por operación hecho (2026-12-24: bruto - spread - slippage - comisión - swap = neto, en compra y venta, barras y ticks, con total de costes de la corrida en la ficha; operaciones antiguas sin desglose = no disponible). Faltan restricciones del símbolo dentro del motor y comparación de fills con Tester |
| R1.3 | SL/TP simétricos, gaps y prioridad de ejecución | Fixtures stop/target/gap para long y short | Casos equivalentes en MT5 Tester | Hecho en barras: SL/TP espejo, stop primero si la barra toca ambos; gap se ejecuta al nivel con slippage (a contrastar con ticks en H4) |
| R1.4 | Lote fijo/riesgo porcentual, límites de volumen y posiciones | Tests min/max/step/riesgo/posiciones | Configurar y revisar órdenes en Tester | Parcial H7: criterio en el EA con espejo testeado en Rust; el motor sigue con lote fijo, diferencia documentada |
| R1.5 | Trailing configurable y persistido | Tests de trailing para ambas direcciones | EA Demo/Tester | Hecho en motor/export: trailing_atr_mult (0 = desactivado, histórico) en engine_cfg persistido por corrida e input InpTrailAtr en el EA; falta UI de configuración |
| R1.6 | Modo hedging/netting explícito | Tests de contrato por modo | MT5 Tester hedge y netting | Parcial H7: EA detecta netting y no mezcla posiciones; prueba en Tester pendiente |
| R2.1 | Importación de ticks bid/ask con metadatos | Tests de parseo, orden y duplicados | Export de referencia de MT5 | Hecho (2026-12-23): parser en streaming con arrastre bid/ask, informe de validación sin alterar el original y botón de importar; muestra real de un día validada, histórico completo pendiente de importar en Windows |
| R2.2 | Almacenamiento y roundtrip eficiente de ticks | Tests de integridad/roundtrip | Memoria medida en dataset de referencia | Hecho: formato .sqt versionado en streaming (~7 bytes/tick, checksum por bloque), roundtrip y corrupción testeados; memoria con el histórico real pendiente de medir en Windows |
| R2.3 | Backtest tick a tick con costes y órdenes | Escenarios con P&L esperado | Comparación trade a trade en Tester | Hecho el motor (2026-12-23): señales con velas cerradas, ejecución en el primer tick posterior al bid/ask real, stop/objetivo/trailing tras el hueco, comparación barras vs ticks y corrida mode='ticks'; paridad con Tester pendiente de R0.6 |
| R2.4 | Configuración MT5 completa y persistida | Test de repetición de corrida/config | Comprobar ajustes de símbolo/broker | Parcial: engine_cfg de la corrida sobre ticks persistido y metadatos de símbolo; faltan divisa de cuenta, apalancamiento, tipo de fill y ajustes del reporte MT5 |
| R2.5 | Coincidencia de operaciones/dirección/timestamps/SL/TP | Tests de regresión contra fixture de referencia | Strategy Tester «ticks reales» | Bloqueado por R0.6 |
| R2.6 | Tolerancias cuantificadas y aprobadas | Tests de tolerancias calibradas | Revisar informe y aprobar límites | Bloqueado por R2.5 |
| R2.7 | Fórmulas y métricas alineadas con MT5 | Fixtures por métrica | Informe de referencia de MT5 | Bloqueado por R0.6 |
| R3.1 | Representación común de reglas | Tests de serialización/roundtrip | Crear, guardar, editar y exportar regla | Parcial: regla común en generador/editor/barras/ticks/robustez/export, validación única >3 y equivalencia de plantillas con tests (2026-12-23); falta prueba manual en Windows |
| R3.2 | Bloques AND/OR de entrada/salida/dirección | Tests de reglas válidas e inválidas | Constructor visual en Tauri | Parcial: combinación AND con estado y editor de lista con contador N de 3; sin bloques OR anidados ni constructor visual |
| R3.3 | SMA, EMA, RSI, ATR, MACD y CCI | Fixtures numéricos/warm-up/no-lookahead por indicador | Selección y resultados en UI | Parcial: MACD y CCI nuevos con fixtures de calentamiento/valores; SMA/EMA/RSI/ATR ya existían |
| R3.4 | Catálogo de 11 patrones de velas acordados | Fixtures positivos/negativos por patrón | Ver señal/parámetros en UI | Parcial: los 11 con criterios OHLC, fixtures positivos/negativos y no-lookahead; falta revisión visual en Windows |
| R3.5 | Señales, SL/TP y trailing seleccionables | Contratos de cada combinación soportada | Flujo completo de creación | Parcial: salida en la regla y editor, fuera del conteo de 3; export MQL5 con las 3 condiciones |
| R3.6 | Motor independiente de símbolo/TF y método elegido | Matriz de integración método × dirección × TF | Runs representativos en Tauri | Parcial (2026-12-26): matriz automatizada 3 métodos × compra/venta × 7 TF × 2 especificaciones de símbolo (84 casos, sin ramas por par) y cobertura equilibrada método elegido/libre × compra/venta por defecto en la exploración, desactivable; falta run representativo en Tauri/Windows |
| R3.7 | Edición individual con recálculo e invalidación | Test de persistencia y caché/veredicto | Editar y reabrir estrategia | Parcial: editor de condiciones con recálculo e invalidación de robustez; sin copia de prueba |
| R3.8 | Búsqueda reproducible con semilla, progreso y descarte | Tests deterministas, presupuesto y filtros | Pausa/cancelación/resumen Tauri | Parcial (2026-12-26): semilla visible/editable tras Opciones avanzadas (de serie 1000, la histórica), misma semilla = mismas candidatas (test), presupuesto exacto con última tanda recortada, diagnóstico probadas/pasaron/guardadas con descartes por categoría y cero guardadas explicado en sencillo; pausa/cancelación ya existían; falta resumen en Tauri/Windows |
| R3.9 | Rendimiento y límites para dataset objetivo | Benchmark reproducible y umbral publicado | Windows, 43k barras y ticks | Parcial (2026-12-26): benchmark sintético reproducible en Linux (CPU compartida): 43k velas, presupuesto 480 en ~1,5–1,7 s (~300 candidatas/s), 1920 en ~6,4 s, robustez estricta 43k en ~1,8–1,9 s, RSS máx. ~35 MB; crecimiento ~lineal velas × candidatas; ATR compartido por tanda con resultados idénticos (test). Falta medición en Windows, dataset tick y presupuesto D8 acordado; sin prometer rendimiento nativo |
| R4.1 | IS/OOS/holdout aislados de selección | Tests anti-leakage | Revisar segmentos en informes | Parcial H6: 50/30/20, búsqueda sin holdout (test), ficha identifica segmentos; calibración pendiente |
| R4.2 | WFE, MC, SPP y perfil con evidencia reproducible | Tests de fórmula/semilla/errores | Revisión Tauri con trades reales | Parcial H6: semillas fijas, muestra mínima y sin evidencia = pendiente; calibración con ticks pendiente |
| R4.3 | Monte Carlo no tautológico | Casos conocidos que deben fallar/pasar | Revisar resultados/percentiles | Parcial H6: hipótesis por prueba, perturba salida, ruido no aprueba y ventaja sintética sí; calibración pendiente |
| R4.4 | Gates individuales y explicables | Contratos pass/warn/fail/pending | Revisar ficha y resumen | Parcial H6: cinco puertas con cifras en español llano y aviso de comparaciones; revisión Windows pendiente |
| R4.5 | Recomendación robusta sin bloquear exportación por gates | Test exportable vs ranking/etiqueta | Flujo de Banco a exportación | Parcial H6: ranking por score solo calificados y exportación sin puerta de robustez; flujo Windows pendiente |
| R4.6 | Invalidar resultados al cambiar estrategia/dataset/motor/fórmula | Tests de hash y caché | Cambiar config y verificar UI | Parcial H6: huella regla/datos/config/versión y borrado al editar regla; verificación UI Windows pendiente |
| R5.1 | Export MQL5 para cada regla soportada | Test de traducción por nodo | Compilar cada fixture en MetaEditor | Parcial H7: todo el catálogo con traducción y fixtures 1/3 condiciones compra/venta; compilación MetaEditor pendiente (R5.4) |
| R5.2 | Lotaje, riesgo, límites, SL/TP/trailing y órdenes | Comparación de decisiones motor/EA | MT5 Tester en ambos modos | Parcial H7: magic propio, solo posiciones propias, guarda netting, lotaje fijo/riesgo con min/max/step y bajo mínimo no opera, rechazos registrados, stops level; falta Tester en ambos modos |
| R5.3 | Retirar MT4 del alcance, UI, documentación y código (D4, 2026-12-23) | Regresión Rust (`exportar_produce_solo_mql5`, `mql4`/`mt4` rechazados) y e2e F08-E2 (sin opción MT4, guardado solo `.mq5`) | Verificar navegación/guía | Hecho |
| R5.4 | Compilación limpia y Strategy Tester ticks reales | Fixtures y artefactos `.mq5` | MetaEditor + Tester | Pendiente de Jesús: checklist en la verificación de exportación; sin compilar aún, no dar por hecho |
| R5.5 | Hedging y netting en Tester y Demo | Tests de modelo/order management | MT5 Tester/Demo | Parcial H7: código generado distingue por magic y en netting no abre sobre posición ajena; prueba en Tester/Demo pendiente |
| R5.6 | Checklist, hash y supuestos del EA exportado | Test de metadatos/checklist | Revisar export real | Parcial H7: identidad, magic, huella, versiones, supuestos y checklist MetaEditor/Tester en verificación y cabecera del EA; revisión de export real pendiente |
| R6.1 | Checklist manual de escritorio completa | Suites automatizadas verdes | Todos los casos aplicables de `PRUEBAS_MANUALES.md` | Parcial |
| R6.2 | Demo de 8 semanas siguiendo varias estrategias distintas para comprobar sencillez, solo al final en H8 y sin Demo exploratoria temprana (D6 ajustada el 2026-12-30); 50 operaciones por estrategia como evidencia estadística aparte que no bloquea el cierre | Validación de evidencia/registro | Monitorización manual en MT5 Demo | Pendiente |
| R6.3 | Cero errores críticos/discrepancias no explicadas en Demo | Test de logs/diff | Revisar Experts/Journal y trades | Pendiente |
| R6.4 | Evidencia Demo anonimizada y reproducible | Test de manifiesto/hash | Informes sin credenciales | Pendiente |
| R6.5 | Cambios de estrategia reinician validaciones | Test de versionado | Repetir flujo después de editar | Pendiente |
| R7.1 | Instalador local Windows sin servidor SophieQuant | Smoke test Windows | Instalar en entorno limpio | Pendiente |
| R7.2 | App Linux nativa + MT5 Wine | — | — | Excluido de la 1.0: Linux diferido por D3 (2026-12-22) |
| R7.3 | Backup/restore y migración de SQLite/datasets | Tests de migración/restore | Instalación limpia y recuperación | Pendiente |
| R7.4 | Artefactos Windows versionados para uso personal, hashes y documentación (D7: sin publicación/licencia/soporte/firma como requisitos) | CI verifica artefactos/hashes | Instalar artefactos en el equipo de Jesús | Pendiente |
| R7.5 | Sin S1/S2 abiertos y gates completos | CI completa | Checklist, bugs y excepciones aprobadas | Pendiente |

## Nota de presentación (2026-12-26)

Reorganización visual como punto aislado, aprobada por Jesús sin reordenar
el plan: menú en dos niveles (Inicio, Constructor, Banco, Datos, Exportar a
MT5 y Documentación visibles; el resto tras «Avanzado», sin perder
pantallas), Documentación en sencillo con glosario buscable, ayuda
contextual discreta («?» pequeño, explicación en el sitio y «ver más» en
letra pequeña al término exacto) y Constructor/ficha en modo simple.
Renombres: «Proyecto» → «Inicio», «Proyectos» → «Proyectos guardados»,
«Gestor de datos» → «Importar datos», «Exportar código» → «Exportar a MT5».
Solo presentación; la sencillez se testea durante la Demo (H8).

Botón «Guardar .mq5» (2026-12-27, punto aislado aprobado por Jesús sin
reordenar el plan): el EA generado se guarda directamente como fichero
`.mq5` con nombre seguro (estrategia, símbolo, timeframe, compra/venta),
con diálogo nativo en escritorio y descarga en navegador; copiar código
queda como alternativa discreta. Evidencia: test Playwright de descarga
con contenido exacto y test Rust de escritura exacta; el guardado nativo
en Windows queda por verificar en su máquina.

## Funcionalidades fuera de alcance 1.0

La matriz de comparación completa permanece en `replica/features.csv`; esta
lista es el resumen de alcance aprobado, no un registro de bugs:

- Linux (diferido por D3), MT4 (retirado por D4), macOS, ejecución real/broker, acciones/futuros y proveedores integrados.
- Publicación como producto, licencia de distribución, soporte a terceros e instalador firmado (D7: herramienta personal).
- Búsqueda batch de todos los símbolos/métodos, datos descargados por la app y
  ejecución de estrategias desde SophieQuant.
- Indicadores y patrones que no aparecen en `ROADMAP_FINAL.md`.

No añadir fuera de alcance como criterio de fallo de 1.0. Reabrirlo requiere una
decisión explícita del propietario del producto.
