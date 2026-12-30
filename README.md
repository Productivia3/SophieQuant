# SophieQuant

**Herramienta personal de escritorio para generar y validar estrategias de trading algorítmico.**
Motor propio en Rust, interfaz en español, todo local: tus datos no salen de tu equipo.
De momento solo Windows (decisión D3) y exportación solo a MetaTrader 5.

[**Guía de usuario en español**](./GUIA_DE_USUARIO.md) — instrucciones paso a paso
para importar datos, generar y revisar estrategias y exportar a MetaTrader, sin
conocimientos técnicos.

SophieQuant nace de una pregunta incómoda: si una estrategia funciona porque el
motor la encontró con mil intentos y no porque tenga lógica, ¿qué valor tiene?
La respuesta de este producto es **enseñarte las pruebas**, no darte un botón
mágico.

---

## Qué hace

| Módulo | Qué resuelve |
| --- | --- |
| **Constructor** | Genera estrategias de compra y de venta con un algoritmo genético determinista. Explora un catálogo amplio (8 indicadores y 11 patrones de velas), pero cada estrategia combina **como máximo 3 condiciones de entrada** para controlar el overfitting. Filtra por **cualquier métrica** del motor y ordena por **score de robustez**, no por beneficio. |
| **Banco de estrategias** | Todas las estrategias que pasan los filtros, con sus métricas y su score de robustez. |
| **Retesteo** | Comprueba una estrategia en otro símbolo o temporalidad, y en 1, 3 o 5 ventanas out-of-sample: la primera prueba de si sobrevive fuera de donde nació. |
| **Refinador** | Genera variantes de la regla (stop, objetivo, parámetros) y conserva la mejor. |
| **Optimizador** | Búsqueda en rejilla simple y walk-forward, con descuento out-of-sample. |
| **Matriz walk-forward** | Mapa de calor de eficiencia out-of-sample por combinación de parámetros. |
| **Monte Carlo** | Seis pruebas con semilla fija sobre el tramo de entrenamiento; sin operaciones suficientes no hay PASS, hay «sin evidencia suficiente». |
| **SPP** | Perturba los parámetros de la regla (incluidos stop, objetivo y trailing) y mide si el resultado aguanta o dependía de un ajuste exacto. |
| **Perfil de optimización** | Curva net–parámetro: meseta (robusta) o pico (frágil). |
| **Cartera** | Agrupa estrategias, mide correlación, pondera por cuatro modelos y **sugiere qué meter** (explicando cada descarte). |
| **Laboratorio** | Métricas avanzadas, Monte Carlo de cartera y simulación de gestión de capital. |
| **Editor sin código** | Edita las condiciones de entrada (máximo 3, con contador visible) y la gestión de salida, y **recalcula la corrida** invalidando los veredictos anteriores. |
| **Análisis personalizado** | Ejecuta **tu** script de Python sobre la estrategia y sus barras, con un contrato versionado y salida validada. |
| **Datos y ticks MT5** | Importa velas CSV y ticks exportados de MT5. Los ticks se guardan localmente en un formato compacto propio, con informe de calidad (huecos, duplicados, spreads) sin tocar el fichero original. |
| **Probar sobre ticks** | Repite el backtest viendo el precio tick a tick con bid/ask reales, y compara el resultado con el de velas. Cada operación lleva su desglose de costes: spread, slippage, comisión y swap. |
| **Exportar código** | Genera un EA para MetaTrader 5 (MQL5) con número mágico propio, lotaje fijo o por riesgo con límites del broker y rechazos visibles. La equivalencia con el motor aún debe contrastarse con el reporte de Strategy Tester. |

### Las tres ideas que la diferencian

1. **El score de robustez es explicable.** Gana la estrategia que aguanta, no la
   que más gana. Los pesos están a la vista: 35 % eficiencia walk-forward, 30 %
   supervivencia Monte Carlo, 20 % estabilidad SPP, 15 % forma del perfil.
2. **Los veredictos se ven con su número.** Cinco puertas explicables
   (walk-forward, Monte Carlo, SPP, perfil y tramo final) con sus cifras y
   motivos en español llano. Sin evidencia suficiente no hay PASS.
3. **Los datos se parten sin trampas.** Entrenamiento 50 %, validación 30 % y
   un tramo final intocable del 20 % que no se usa para elegir estrategias.
   La ficha avisa además de cuántas estrategias se probaron para encontrar
   la que estás mirando.

---

## Estado

El trabajo vive en la rama `dev`, con CI en GitHub Actions (build de interfaz,
Playwright y tests de Rust en cada subida).

| Métrica | Valor |
| --- | --- |
| Tests Rust | **166 / 166** (2026-12-26) |
| Tests end-to-end + accesibilidad (axe) | **131 / 131** (2026-12-27) |

La funcionalidad se copió del producto de referencia, pero el parecido con
él no es un objetivo ni se mide con una cifra (decisión del 2026-12-27:
funcionalidad sí, número no; la app se hace a gusto de su dueño). Lo que
aquel programa tiene y SophieQuant aún no vive como lista de «Ideas
futuras» en la propia app, tras «Avanzado», con una valoración de si
encaja con una app sencilla.

Ya están el motor compra/venta, el backtest sobre ticks, las reglas con
máximo 3 condiciones y la robustez sin falsos PASS. La paridad con MT5 se
contrastó en el Windows de Jesús (2026-12-29 y 2026-12-30): mismas
operaciones y diferencia dentro del margen aprobado D9, hasta 2 USD por
operación. Lo que **no** está todavía: la validación en cuenta Demo (al
final: 8 semanas para comprobar si diseñar y seguir varias estrategias
distintas resulta sencillo, con las 50 operaciones por estrategia como
evidencia estadística aparte que no bloquea ese cierre) y el lotaje por
riesgo dentro del motor (el EA exportado sí lo lleva). El detalle está en
`ROADMAP_FINAL.md` y `replica/acceptance-matrix.md`.

Nada de esto garantiza rentabilidad: una estrategia que pasa las pruebas solo
ha demostrado que no se cayó en las pruebas que le hicimos.

---

## Requisitos

- **Node.js 18+** y **npm**
- **Rust estable** (para el motor y el empaquetado)
- **Windows 10/11** (única plataforma de momento, decisión D3). El CI compila
  y pasa los tests en un entorno de integración, pero eso no convierte otros
  sistemas en plataforma soportada.

## Puesta en marcha

```bash
npm install
npm run tauri dev      # app de escritorio con recarga en caliente
```

Para la interfaz web sola (sin motor Rust, con datos de ejemplo):

```bash
npm run dev            # http://localhost:1420
```

## Compilar

```bash
npm run tauri build                # recomendado: binario + instalador (.msi)
# o solo el binario:
npm run build                      # bundle web (dist/)
cargo build --release --manifest-path src-tauri/Cargo.toml
# -> src-tauri/target/release/sophiequant.exe
```

**Importante:** el binario de release **debe** compilarse con el rasgo
`custom-protocol` (viene activo por defecto en `src-tauri/Cargo.toml`). Ese rasgo
es el que hace que la app sirva la interfaz embebida en vez de esperar al
servidor de desarrollo: sin el, el ejecutable arranca y muestra «no se puede
conectar a localhost». `tauri dev` funciona porque arranca con
`--no-default-features`.

Acceso directo al Escritorio (copia portable, sobrevive a un `cargo clean`):

```bash
powershell -ExecutionPolicy Bypass -File scripts\crear-acceso-directo.ps1
# -> %LOCALAPPDATA%\Programs\SophieQuant\SophieQuant.exe
```

Tambien hay instalador MSI generado en
`src-tauri/target/release/bundle/msi/SophieQuant_0.1.0_x64_en-US.msi`
(3,9 MB) y el script lo puede instalar: `-Instalador <ruta.msi>`.

## Tests

```bash
cargo test --manifest-path src-tauri/Cargo.toml     # motor Rust
npx playwright test                                 # interfaz + accesibilidad
python .claude/skills/replica-design/contrast.py replica/design/tokens.json   # contraste AA
```

## Seguridad y privacidad

- **Los datos no salen del equipo.** Sin telemetría, sin cuentas, sin licencias,
  sin red: la app funciona sin conexión.
- La base de datos y los datasets viven en la carpeta de datos local de la
  aplicación (`%APPDATA%\com.sophiequant.app` en Windows; configurable en
  Ajustes).
- Los avisos informativos aceptados de dependencias están documentados en
  `src-tauri/audit.toml`.
- Exportar código genera un EA para MetaTrader 5, en MQL5, y solo esa
  plataforma (no se anuncian las que no hay generador).

---

## Cómo está montado

```
src/                    interfaz (React + TypeScript + Tailwind)
  lib/api.ts            puente: comandos reales en Tauri; datos simulados solo
                        en el navegador de desarrollo. Los errores no activan fallbacks.
  components/           piezas reutilizables (gráficos SVG propios, tabla de
                        veredictos, gráfico de equity)
  pages/                una pantalla por módulo
src-tauri/              motor en Rust
  src/engine/           backtest en barras y ticks, métricas, indicadores,
                        reglas (máximo 3 condiciones), generador genético,
                        robustez, veredictos, datastore e importador de ticks
  src/commands.rs       comandos Tauri (la API del motor)
  src/export.rs         generador de código MQL5
  schema.sql            esquema SQLite (13 tablas + migraciones)
e2e/                    tests de interfaz con Playwright + axe
replica/                documentación de trabajo: mapa de referencia, arquitectura,
                        diseño, marca, ideas futuras, registro de construcción
.claude/skills/         el kit de herramientas con el que se construyó (recon,
                        arquitectura, diseño, build, test, backend, marca,
                        entrepreneur, diff): documenta el método, no el producto
```

El motor es **determinista**: la misma semilla y la misma configuración dan
exactamente el mismo resultado. Sin lookahead, con spread, comisión y slippage
en el cálculo.

---

## Lo que no se sube al repositorio (y por qué)

`.gitignore` deja fuera tres cosas a propósito:

| Qué | Por qué |
| --- | --- |
| `replica/entrepreneur/raw-*.txt` y `reviews.csv` | Volcados literales de reseñas de terceros (Reddit, Trustpilot, un blog). Se quedan en tu disco: no es material nuestro para redistribuir. El análisis derivado sí está en el repo. |
| `replica/screens/ORIGINAL-*.png` | Capturas de marketing del producto de referencia: propiedad suya. |
| `replica/e2e-report/` | Informe generado, se regenera con los tests. |

La carpeta `replica/` **sí** se sube: es el mapa de referencia, la
arquitectura, el sistema de diseño, la guía de marca, el análisis de
referencia y
el registro de construcción. Documenta el proceso completo, incluida la
investigación de qué·echan de menos los usuarios y por qué este producto
difiere.

---

## Procedencia

Proyecto **clean-room**: construido desde documentación pública, páginas de
ayuda y el análisis de reseñas de usuarios. No hay código, texto, marcas ni
recursos gráficos del producto de referencia. Los nombres de las funcionalidades
son descriptivos del dominio; la identidad (SophieQuant, paleta «Noche Violeta»,
icono) es propia. Único trabajo derivado: los datos de mercado que tú importas.

Es una herramienta personal (decisión D7): no es un producto publicable ni
ofrece garantías de rentabilidad.

---

## Documentación

| Documento | Qué contiene |
| --- | --- |
| `replica/recon.md` | Mapa de la referencia: pantallas, flujos, modelo de datos |
| `replica/architecture.md` | Decisiones de arquitectura y contrato de comandos |
| `replica/schema.sql` | Esquema de base de datos |
| `replica/backend.md` | Checklist de backend y huecos conocidos |
| `replica/design/` | Sistema de diseño: tokens, componentes, contraste |
| `replica/brand.md` | Nombre, paleta, brief de logo, voz de marca |
| `replica/entrepreneur/` | Investigación de usuarios: qué·echan de menos y por qué |
| `replica/features.csv` | Matriz histórica de funcionalidades (foto de su día; la lista viva es «Ideas futuras» en la app) |
| `replica/parity.md` | Análisis histórico frente al original (ya no se mide una cifra) |
| `replica/export-verificacion.md` | Qué asume el export y cómo comprobar el EA en MetaTrader |
| `replica/custom-analysis.md` | Contrato de los scripts de Python (Custom Analysis) |
| `replica/build-log.md` | Registro de todo el trabajo, fase a fase |
