# Guía de usuario de SophieQuant

Manual práctico para utilizar SophieQuant sin experiencia técnica. Está pensado
para la **aplicación de escritorio de Windows** y describe las funciones que hay
en esta versión.

> **Importante:** SophieQuant sirve para investigar y probar ideas, no para
> recomendar inversiones. Un resultado positivo en un histórico no garantiza
> que una estrategia vaya a ganar dinero en el futuro. No conectes una estrategia
> nueva a una cuenta real sin revisarla y probarla primero en una cuenta demo.

## Contenido

1. [Antes de empezar](#1-antes-de-empezar)
2. [El recorrido recomendado](#2-el-recorrido-recomendado)
3. [Preparar e importar los datos](#3-preparar-e-importar-los-datos)
4. [Generar estrategias](#4-generar-estrategias)
5. [Entender el Banco y los resultados](#5-entender-el-banco-y-los-resultados)
6. [Probar si una estrategia es resistente](#6-probar-si-una-estrategia-es-resistente)
7. [Editar y mejorar una estrategia](#7-editar-y-mejorar-una-estrategia)
8. [Carteras y Laboratorio](#8-carteras-y-laboratorio)
9. [Exportar a MetaTrader](#9-exportar-a-metatrader)
10. [Seguimiento demo automático](#10-seguimiento-demo-automático)
11. [Qué hace cada módulo](#11-qué-hace-cada-módulo)
12. [Problemas frecuentes](#12-problemas-frecuentes)
13. [Glosario sencillo](#13-glosario-sencillo)
14. [Privacidad y copia de seguridad](#14-privacidad-y-copia-de-seguridad)

Para validar la aplicación paso a paso, consulta también la
[Guía de pruebas manuales](./PRUEBAS_MANUALES.md).

## 1. Antes de empezar

### Comprueba que has abierto la aplicación correcta

En la parte inferior de la ventana debe aparecer **«aplicación de escritorio»**.
Eso indica que estás usando la aplicación de escritorio con el motor de cálculo.
Si aparece **«núcleo simulado (navegador)»**, estás en una vista de demostración:
sus datos y resultados pueden ser ficticios y no debes usarlos para sacar
conclusiones ni para exportar una estrategia.

Si estás trabajando en el código del proyecto, abre **«SophieQuant (cambios del
proyecto)»** desde el Escritorio. Ese acceso inicia la aplicación desde la
carpeta del proyecto y refleja los cambios de interfaz al guardarlos. Los
cambios del motor Rust pueden recompilar y reiniciar la ventana; deja abierta la
consola que acompaña a esa versión. El acceso **«SophieQuant»** abre la versión
instalada y no incorpora automáticamente los cambios del código.

### Qué necesitas

- SophieQuant abierto en el ordenador.
- Un archivo histórico en formato CSV con precios de mercado.
- Saber a qué símbolo pertenece el archivo (por ejemplo, EURUSD) y qué
  temporalidad contiene (por ejemplo, m1 para barras de un minuto).
- Algo de tiempo para revisar los resultados: el programa no decide por ti si
  una estrategia es adecuada.

El programa no se conecta a tu bróker ni ejecuta operaciones. No incluye una
descarga directa de históricos: para trabajar con precios reales, importa un CSV
que hayas obtenido de tu plataforma o de una fuente de datos de confianza.

### Cómo moverte por la aplicación

El menú lateral contiene los módulos. En una pantalla estrecha, pulsa el botón
de menú (☰) para abrirlo. Para el trabajo habitual, el recorrido principal es:

**Gestor de datos → Constructor → Banco de estrategias → pruebas de robustez →
Exportar código**.

## 2. El recorrido recomendado

Si es la primera vez, sigue este orden:

1. Importa un CSV desde **Gestor de datos**.
2. Comprueba el símbolo, la temporalidad y el informe de calidad.
3. Abre **Constructor** y genera una tanda con los valores iniciales.
4. Abre el **Banco de estrategias** y entra en las estrategias generadas.
5. Calcula y revisa los veredictos de robustez. Repite pruebas fuera de la
   muestra original cuando tengas datos adecuados.
6. Solo si entiendes los resultados, genera código para MT5.
7. Compara el código en MetaTrader usando el probador y, después, una cuenta
   demo. No lo pongas directamente en una cuenta real.

No pasa nada si el Constructor no encuentra estrategias que superen los filtros.
Es preferible obtener cero resultados a aceptar resultados que no cumplen los
criterios elegidos.

## 3. Preparar e importar los datos

### Importar un archivo

1. En el menú, abre **Importar datos** (en «Avanzado»). Arriba solo hay dos
   botones: **Importar barras** e **Importar ticks**.
2. Pulsa el que corresponda y selecciona el archivo en la ventana de Windows.
   No tienes que elegir símbolo ni temporalidad: el programa detecta el
   símbolo del nombre del fichero (MT5 lo pone, por ejemplo
   `GBPUSD_20260102...csv`, también con sufijo de broker tipo `GBPUSD.r`) y
   la temporalidad del intervalo entre velas (`m1`, `m5`, `m15`, `m30`, `h1`,
   `h4`, `d1` o `w1`), para que no puedas etiquetarlos mal. Solo si el nombre
   no deja claro el símbolo, o ese símbolo aún no existe en la app, te
   pedirá que elijas. Las velas mensuales no se detectan, porque los meses
   no duran lo mismo, y la importación lo dirá en vez de inventarla.
3. Espera el mensaje de confirmación y revisa **Calidad del fichero importado**,
   donde verás el símbolo y la temporalidad detectados.
4. En la tabla, confirma que aparece el símbolo, la temporalidad, un número de
   barras y el estado **LISTO**.

Las horas de tus datos son **hora del servidor de MT5**, la misma que ves en
MetaTrader: SophieQuant se adapta a esa hora, no al revés, para que las
velas coincidan con las de MT5.

Para los ticks de MT5 usa **Importar ticks**: verás el progreso en
porcentaje, ticks procesados y tiempo, porque un año de ticks puede tardar
minutos. Si el porcentaje avanza, está trabajando, no colgado.

Cada dataset tiene un botón **Eliminar** en su fila. Pide confirmación y
borra solo la copia guardada dentro de SophieQuant: tu fichero original no
se toca. Si hay estrategias probadas con esos datos, la eliminación se
bloquea y te dice cuántas, para no dejar sus métricas sin origen.

El archivo debe tener una fila por barra y valores de **fecha/hora, apertura,
máximo, mínimo y cierre**. El volumen es opcional. Se admiten separadores por
coma, punto y coma o tabulador; también son habituales la fecha y la hora en
columnas separadas. Si los decimales se escriben con coma, utiliza punto y coma
para separar las columnas. Ejemplos:

```text
time,open,high,low,close,volume
2024-01-02 09:00:00,1.1000,1.1020,1.0990,1.1010,100
```

```text
Date;Time;Open;High;Low;Close;Tickvol
02.01.2024;09:00:00;1,1000;1,1020;1,0990;1,1015;100
```

Este segundo formato usa punto y coma y coma decimal. Los CSV con cabecera
`<DATE>`, `<TIME>` y columnas separadas por tabuladores también son compatibles.

### Revisar la calidad

- **Barras**: cantidad de observaciones que se pudieron leer.
- **Filas descartadas**: líneas vacías, incompletas, con fecha ilegible o precios
  inválidos. Si se descartan casi todas, revisa el separador, los encabezados y
  el formato de fecha del archivo.
- **Huecos**: intervalos sin barras dentro del histórico. Pueden ser normales
  durante cierres del mercado, pero comprueba que no sean cortes inesperados.
- **Sin volumen**: barras sin dato de volumen; el programa puede seguir, pero
  ciertas lecturas serán menos completas.
- **Precios incoherentes**: valores donde apertura o cierre no encajan entre el
  máximo y el mínimo. Investiga el archivo antes de continuar.

Un CSV con formato válido no garantiza que sus precios sean correctos ni que el
horario coincida con el de tu bróker. Comprueba el símbolo, las fechas y la
temporalidad antes de generar.

### Temporalidades

No hay acción manual de «resamplear»: la app construye las velas de cada
temporalidad desde los ticks importados. Si importas barras, importa las de
la temporalidad que quieras usar.

Pulsa **Exportar** en la fila del dataset, elige dónde guardar el fichero en la
ventana de Windows y espera la confirmación con la ruta completa. Si cancelas el
diálogo, no se crea ningún archivo. Puedes elegir CSV para un formato legible o
QFD para conservar el formato binario del dataset.

## 4. Generar estrategias

1. Abre **Constructor**.
2. En **Símbolo**, elige el mismo mercado que importaste.
3. En **Timeframe**, elige la temporalidad que aparece como lista para ese
   símbolo.
4. En **Opciones avanzadas → Método de búsqueda**, deja uno de los métodos
   disponibles. Es la idea de partida que orienta parte de la búsqueda; no
   es la **semilla de búsqueda**, que es solo el número del azar (misma
   semilla y mismos datos = mismas candidatas). En esta versión los métodos
   son:
   - **Cruce de medias**: compara una media rápida y otra lenta.
   - **Reversión osciladora**: usa niveles del RSI para buscar rebotes.
   - **Ruptura con filtro de tendencia**: busca superar un rango de precios.
5. Deja inicialmente **Estrategias objetivo**, **Operaciones mínimas** y los
   filtros en sus valores predeterminados. Los filtros iniciales son un factor
   de beneficio mínimo de 1,15 y un drawdown máximo del 35 %.
6. Deja activado **Exigir robustez estricta** para que el Constructor solo
   guarde estrategias que superen todas las comprobaciones; el score solo las
   ordena después.
7. Pulsa **Generar estrategias**.

La pantalla de generación muestra el estado, el número de estrategias pasadas y
el registro de actividad. Puedes:

- **Pausar** para detener temporalmente el trabajo.
- **Reanudar** para continuarlo.
- **Detener** para cancelar esa generación.
- **Ver Banco de estrategias** para abrir los resultados guardados.

El progreso se guarda localmente y puede recuperarse si refrescas la ventana. Si
la robustez estricta está activada, solo se guardan candidatas con al menos 30
operaciones OOS, WFE ≥ 50 %, Monte Carlo 6/6, SPP aprobado (al mover todos
los parámetros ±10 % la mediana conserva al menos la mitad del beneficio) y
perfil sin picos puntuales con mayoría de parámetros en meseta. La búsqueda
acumula un pool de candidatas que pasan filtros y elige finalistas premiando
muchas operaciones y drawdown bajo, no solo el profit factor más alto. Si no hay candidatas que cumplan todo, el
banco puede quedar vacío; el registro indica cuántas se excluyeron. Desactivar
el filtro permite guardar candidatas que no han demostrado esos criterios, y no
deben interpretarse como robustas.

Con el modo estricto, la búsqueda de parámetros se limita al 50 % inicial de
las barras (entrenamiento), la validación walk-forward usa el siguiente 30 %
y el 20 % final es holdout intocable. El perfil se calcula sobre el tramo de búsqueda y examina
cada parámetro activo. Los veredictos antiguos se invalidan. En estrategias
generadas con métodos anteriores, recalcular no convierte el histórico de
validación en independiente: el WFE queda pendiente y hay que generar de nuevo
con el modo estricto. El navegador no produce resultados SPP ni veredictos
sintéticos; esas comprobaciones requieren la aplicación de escritorio.

## 5. Entender el Banco y los resultados

### Banco de estrategias

El **Banco de estrategias** reúne las estrategias que superaron los filtros.
La columna **Construida** muestra la fecha de cada estrategia y ordena por
antigüedad (primer clic, más antiguas primero; segundo clic, al revés, como
el resto de columnas). Las guardadas con robustez estricta muestran su
veredicto real (las cuatro puertas de la generación más el holdout leído al
guardarlas) y lo conserva al entrar y salir de su ficha, sin tener que
pulsar nada; si una pone «SIN EVIDENCIA», en su ficha el detalle dice por
qué —se guardó sin robustez estricta, el método cambió o cambiaron regla,
datos o configuración— y **Calcular veredictos** corre las cinco pruebas
de nuevo.
Selecciona una fila para abrir su ficha.

Cada estrategia tiene un botón **Eliminar** en su fila, y también en su
ficha. Pide confirmación en el sitio antes de borrar: se eliminan la
estrategia, sus corridas, veredictos y resultados guardados. Tus datos
importados y el `.mq5` que ya hubieras guardado fuera no se tocan. Para
borrar varias de una vez, marca sus casillas en la primera columna (o la
casilla de la cabecera para seleccionar todas las visibles) y pulsa
**Eliminar seleccionadas (N)**: pide la misma confirmación diciendo cuántas
se borran, y cancelar no borra nada.

En la ficha, las cifras de arriba son las **métricas de generación** y van
etiquetadas con símbolo, temporalidad, fecha de construcción y dataset y
periodo de origen. La sección **Probar sobre ticks** es otra prueba distinta,
sobre tus ticks importados, y también dice su periodo y su fichero: no
compares unas cifras con otras sin mirar esas etiquetas.

### Métricas principales

- **Beneficio neto**: resultado acumulado del backtest bajo los supuestos
  indicados.
- **PF (Profit Factor o factor de beneficio)**: beneficio bruto dividido por
  pérdidas brutas. Un número superior a 1 indica que, en ese histórico, el
  beneficio bruto superó las pérdidas brutas; no mide por sí solo el riesgo.
- **Tasa de acierto**: porcentaje de operaciones que cerraron con beneficio.
  Una tasa alta no garantiza que el resultado total sea bueno: las pérdidas
  pueden ser mayores que las ganancias.
- **Max DD (drawdown máximo)**: mayor caída de la curva desde un máximo previo.
  Cuanto mayor sea, mayor habría sido la caída histórica.
- **Trades**: cantidad de operaciones del backtest. Pocas operaciones ofrecen
  poca evidencia.
- **Sharpe**: compara resultado y variación; el detalle distingue el Sharpe por
  operación del anualizado.
- **Robustez**: estado de las comprobaciones; solo «PASS» en todas califica
  bajo el filtro estricto. La puntuación ordena candidatas, no es una
  probabilidad ni una garantía de resultados futuros.

La ficha de una estrategia muestra **Operaciones sobre el gráfico**: las
velas del periodo probado con flechas de compra y venta, los patrones
marcados con su nombre y los indicadores de precio de la propia regla
dibujados encima. Pulsa una flecha para ver la explicación de esa orden:
cada condición con el valor del indicador en la vela de señal, cuál dio la
señal, el stop, el objetivo y el resultado. Con **Anterior/Siguiente**
recorres las operaciones. El zoom tiene varios grados (**Todo, Mitad,
Cuarto, Octavo y Detalle**) con **+ Acercar** y **− Alejar**; al acercar
puedes desplazar el gráfico horizontalmente con la barra **Desplazar** o
arrastrándolo, y el nombre del patrón se lee más grande. **Ver todo** vuelve
al periodo completo. La zona sombreada es validación +
holdout, que no se usó para elegir parámetros. Debajo sigue la curva de
capital (**equity**).
La zona **fuera de muestra** (OOS) representa datos que el motor reserva para
comprobar la regla fuera del tramo principal. Si una estrategia aparece como
**«marcada para revisión»** o **dirty**, no la exportes sin volver a comprobarla.

En la ficha puedes pulsar **Calcular perfil de riesgo** para ver métricas
adicionales como MAE y MFE. En general, compara siempre la curva y el número de
operaciones, no solo el beneficio final.

## 6. Probar si una estrategia es resistente

Estas pruebas responden preguntas diferentes. El Constructor exige las cinco
condiciones estrictas descritas arriba cuando el filtro está activado. Aun así,
un resultado **PASS** solo describe esos datos y esas perturbaciones; no prueba
que la estrategia vaya a funcionar en el futuro.

### Retesteo

1. Abre **Retesteo**.
2. Marca una o varias estrategias del banco.
3. Elige una temporalidad.
4. Marca los mercados para los que tienes datos y ejecuta el retesteo.

La misma regla se evalúa en los mercados seleccionados. **«Sin datos»** significa
que no se pudo probar en ese mercado; no significa que la estrategia haya
fallado allí.

### Matriz WF (Walk-Forward)

Selecciona una estrategia y pulsa **Correr matriz**. El mapa de calor muestra
cómo cambia la eficiencia fuera de muestra al variar combinaciones de
parámetros. Busca grupos de resultados estables, no una única casilla muy
buena. Si aparece el aviso de muestra insuficiente, los datos no alcanzan para
confiar en esa conclusión.

### Monte Carlo

Elige una estrategia, deja seleccionadas las pruebas que quieres realizar y
pulsa **Correr simulaciones**. Las simulaciones alteran el orden o la composición
de las operaciones para ver cuánto depende el resultado de una secuencia
concreta. Un porcentaje de aprobado es una medida de esas simulaciones, no la
probabilidad de ganar dinero mañana. Mientras se calcula, la aplicación indica
que sigue disponible. Si una simulación falla, verás el motivo y podrás volver
a intentarlo cuando el botón se habilite de nuevo.

Esta función requiere la aplicación de escritorio: el navegador no ejecuta el
motor financiero ni muestra resultados inventados. La lista contiene solo
pruebas implementadas. «Reordenar trades» y «Simulación de drawdown» informan
drawdown porcentual; las demás informan beneficio neto en dinero. En esas
pruebas, «% pasó» es el porcentaje de iteraciones con beneficio neto positivo.
«PASS» requiere que al menos el 75 % de las iteraciones de beneficio sean
positivas; en drawdown, el percentil 95 debe quedar por debajo de 1,5 veces
el drawdown observado más 3 puntos, y nunca por encima del 30 %. Un 100 %
describe esa muestra y no garantiza resultados futuros.

### Robustez (SPP/Perf) y Perfil de optimización

- **SPP** perturba todos los parámetros a la vez ±10 % en 20 intentos. La
  puerta es que la ventaja aguante: «PASS» si la mediana conserva al menos la
  mitad del beneficio y el 60 % de los intentos sigue ganando. Revertir
  señales o usar la opuesta son controles de diagnóstico, no puerta.
- **Perfil de optimización** barre cada parámetro activo entre 0,6× y 1,7×
  de su valor. «Meseta» es una zona contigua ancha de valores vecinos que
  ganan parecido (al menos el 70 % del mejor); «puntual» es que solo un pico
  estrecho gana. Para calificar no puede haber picos puntuales y la mayoría
  de parámetros debe estar en meseta. Es una comprobación unidimensional, no
  una prueba conjunta de todas las combinaciones.

### Optimizador

Selecciona una estrategia y compara **Simple** o **Walk-Forward**. El resultado
es una tabla de calor: las columnas son el primer parámetro y las filas el
segundo; cada casilla muestra una combinación. El borde resalta la combinación
seleccionada por el criterio del modo.

- **Simple** muestra el factor de beneficio (PF) y el drawdown de cada
  combinación. PF menor que 1 indica que la pérdida bruta supera al beneficio
  bruto; los colores ayudan a localizar las zonas con mejor resultado.
- **Walk-Forward** muestra WFE en porcentaje: cuánto profit factor conserva el
  tramo fuera de muestra respecto al tramo de entrenamiento, además del
  drawdown y el veredicto. La combinación resaltada maximiza
  `WFE − 0,3 × drawdown`. La leyenda indica los umbrales de alerta y aprobado.

Los ejes recorren aproximadamente del 40% al 220% del valor actual de cada
parámetro. El mejor punto no es automáticamente la mejor elección: escoger el
máximo absoluto puede ajustarse demasiado al histórico. Prioriza zonas
consistentes y vuelve a probar fuera de muestra.

## 7. Editar y mejorar una estrategia

### Editor de regla

Desde la ficha de una estrategia, pulsa **Editar regla**. La aplicación permite
editar las tres plantillas disponibles y sus parámetros. Si pulsas **Guardar y
recalcular** en la aplicación de escritorio, la regla se guarda y el motor
vuelve a ejecutar el backtest sobre su dataset. Comprueba las métricas nuevas y
los veredictos; no des por hecho que editarla la mejora.

Si ves **«Vista previa»**, estás en el navegador y no en la aplicación de
escritorio: la regla no se guarda ni se ejecuta en el motor real.

### Refinador

Selecciona una estrategia del banco y pulsa **Mejorar**. El Refinador compara
variantes de su regla con la original. Si ninguna variante la supera, conserva
el original. Revisa siempre si la mejora también aguanta las pruebas de
robustez; una mejora solo en el mismo histórico puede ser sobreajuste.

## 8. Carteras y Laboratorio

### Cartera

1. Abre **Cartera** y selecciona entre 2 y 8 estrategias.
2. Puedes pulsar **Sugerir cartera** para obtener una propuesta y revisar qué
   estrategias se incluyen o descartan.
3. Elige un modelo:
   - **Inverso a volatilidad**: asigna menos peso a las estrategias que más
     fluctúan.
   - **Paridad de riesgo**: intenta repartir de forma más uniforme la
     contribución al riesgo.
   - **Equiponderado**: asigna pesos iguales.
   - **Personalizado**: escribes los pesos que quieres comparar.
4. Pulsa **Analizar cartera** y revisa correlaciones, pesos, drawdown y curva
   combinada.

La cartera combina resultados históricos; no sincroniza órdenes con un bróker ni
gestiona dinero real.

### Laboratorio

El Laboratorio ofrece resumen, veredictos, historial, simulación Monte Carlo de
cartera y una vista orientativa de gestión de capital. Para el resumen de
estrategias, utiliza el banco local. El botón **Importar resultados o CSV** no
convierte automáticamente cualquier fichero externo en estrategias del banco
en esta versión; no lo uses como importador general de datos de mercado.

## 9. Exportar a MetaTrader

1. Abre **Exportar código fuente**.
2. Selecciona una estrategia del banco.
3. La plataforma de destino es **MetaTrader 5** (es la única que se exporta).
4. Pulsa **Generar código**.
5. Lee la sección **Verificación antes de fiarte del EA**. Revisa sus supuestos,
   parámetros y checklist.
6. Pulsa **Guardar .mq5**: la app guarda el EA directamente como archivo
   `.mq5`, sin copiar y pegar. Elige la carpeta `MQL5\Experts` de tu MT5.
   Como alternativa discreta queda **Copiar código**, por si prefieres
   guardarlo a mano.
7. Abre MetaTrader 5 y su MetaEditor, compila el archivo y pruébalo con el
   probador de estrategias: ticks reales, mismo periodo y balance, y
   **Retrasos a 0 ms** para comparar con «Probar sobre ticks» (con 500 ms
   MT5 ejecuta medio segundo tarde y los precios ya no son los mismos).
8. Compara las operaciones y resultados con el backtest. Ojo al leer el
   informe: «posiciones largas/cortas» de MT5 puede contar tratos de compra
   y venta, incluidos los cierres de una estrategia que solo compra; cuenta
   aperturas, no tratos. Si no coinciden, detente e investiga la
   diferencia. Prueba después en demo.

«Probar sobre ticks» calienta los indicadores con las velas anteriores al
periodo de ticks del dataset de barras del mismo símbolo y temporalidad, sin
operar en ese tramo, como MT5 usa su historial previo al periodo del
Tester. El resultado dice cuántas velas de calentamiento usó; si no hay
velas anteriores, avisa de que las primeras velas pueden no operar mientras
MT5 sí puede.

SophieQuant guarda el archivo donde tú le digas; no lo instala en MetaTrader
ni lo activa en tu cuenta.

El motor tiene tres plantillas disponibles y genera estrategias solo de compra
(largas) en esta versión. Los costes, el tamaño de posición y otros supuestos
del backtest pueden diferir de los de tu bróker. Comprueba la lista que aparece
al generar el EA antes de comparar resultados o plantearte usarlo.

## 10. Seguimiento demo automático

Cuando pongas EA en una cuenta demo, no tienes que apuntar nada: todos
escriben sus aperturas, cierres y rechazos en un único fichero común,
`MQL5/Files/SophieQuant/demo.csv`, cada línea con su magic. Si MT5 corre
en un VPS, descarga ese único fichero a tu ordenador (Archivo → Abrir
carpeta de datos → MQL5 → Files → SophieQuant en el MT5 del VPS). En
**Seguimiento demo** pulsa **Importar registro de MT5**, elige ese fichero
y verás por estrategia, filtrando por magic,
operaciones cerradas, beneficio neto, ganadoras, drawdown de la curva ya
cerrada, rechazos y avisos, junto a lo que hizo en el backtest para comparar
sin prometer que la demo repita el pasado. Reimportar el mismo fichero cada
semana solo añade lo nuevo. El fichero solo lleva operaciones de los EA de SophieQuant:
ningún dato de cuenta ni credenciales. Si el EA ya estaba en demo antes de
esta versión, vuelve a exportarlo, compílalo y sustitúyelo en el gráfico
para que empiece a escribir su registro.

## 11. Qué hace cada módulo

| Módulo | Para qué sirve | ¿Cuándo usarlo? |
| --- | --- | --- |
| **Proyecto** | Inicio: generaciones recientes y resumen del banco. | Al abrir la aplicación. |
| **Constructor** | Buscar estrategias que cumplan filtros. | Primer paso del recorrido. |
| **Banco de estrategias** | Consultar las estrategias generadas. | Después de cada generación. |
| **Retesteo** | Volver a probar estrategias en mercados/temporalidades con datos. | Para comprobar si la regla se generaliza. |
| **Refinador** | Comparar variantes de una regla con la original. | Después de entender una estrategia. |
| **Optimizador** | Comparar parámetros en una cuadrícula. | Como análisis adicional, con cautela ante el sobreajuste. |
| **Matriz WF** | Ver estabilidad al reoptimizar en tramos fuera de muestra. | Para estudiar consistencia. |
| **Monte Carlo** | Alterar operaciones y observar la sensibilidad del resultado. | Para comprobar dependencia de la secuencia histórica. |
| **Robustez (SPP/Perf)** | Ejecutar pruebas de estabilidad de parámetros y perfil. | Después de encontrar una candidata. |
| **Proyectos** | Encadenar pasos de análisis en un workflow sencillo. | Uso avanzado; revisa cada paso y resultado. |
| **Cartera** | Comparar varias estrategias como conjunto. | Cuando ya tengas varias candidatas evaluadas. |
| **Laboratorio** | Ver análisis agregados, historial y simulaciones. | Para consultar las estrategias del banco. |
| **Datos** | Ver símbolos e históricos registrados. | Para consultar los datos cargados; usa «Importar histórico» para añadir un CSV. |
| **Gestor de datos** | Importar barras y ticks, crear temporalidades mayores y exportar datasets. | Para preparar históricos. |
| **Exportar a MT5** | Generar código MetaTrader 5. | Solo después de validar la estrategia y revisar supuestos. |
| **Seguimiento demo** | Importar el registro automático del EA y ver la demo por estrategia. | Una vez por semana mientras corra la demo. |
| **Ajustes** | Modificar los metadatos de mercado que usa el motor. | Solo si sabes los valores de tu bróker. |
| **Paridad / Sistema de diseño** | Pantallas de información y diseño del propio producto. | No son necesarias para el uso de trading. |

## 12. Problemas frecuentes

### «CSV con solo 0 barras útiles» o muchas filas descartadas

El archivo puede tener un formato distinto al esperado. Esta versión reconoce
coma, punto y coma y tabulador, así como encabezados OHLC habituales y fecha/hora
separadas. Comprueba:

1. Que elegiste el archivo de barras históricas, no un informe de operaciones.
2. Que la primera fila contiene columnas para fecha/hora, apertura, máximo,
   mínimo y cierre.
3. Que el símbolo y la temporalidad seleccionados coinciden con el archivo.
4. Que no se han exportado precios con un formato numérico que mezcla miles y
   decimales de forma ambigua.

Si sigue fallando, anota el texto exacto del aviso y consulta el formato de
exportación de tu plataforma. Para pedir ayuda, comparte solo la cabecera y una
línea de ejemplo con valores sustituidos; no envíes el histórico completo ni
datos personales.

### «No hay datos históricos para este símbolo/TF»

Importa primero el CSV en **Gestor de datos**, usando ese mismo símbolo y
temporalidad. Vuelve al Constructor y selecciona la temporalidad que figura como
**LISTO**.

### El banco está vacío

Abre el registro de esa generación. Puede que los filtros sean demasiado
exigentes para el dataset, que haya pocas barras o que las reglas no hayan
encontrado operaciones suficientes. No reduzcas todos los filtros a la vez:
cambia uno y compara el resultado.

### Un análisis muestra «sin datos» o no produce resultado

Algunos análisis necesitan que la estrategia tenga una corrida y un dataset
válidos. Para Retesteo, además, necesitas importar datos para cada mercado que
quieras probar.

### El código exportado no coincide con MetaTrader

Comprueba símbolo, temporalidad, spread, comisión, swaps, tamaño de posición y
las diferencias entre barras y ticks. Consulta el checklist que acompaña al
código. Si hay errores al compilar o resultados distintos, no lo uses en una
cuenta real.

## 13. Glosario sencillo

- **Dataset**: archivo de precios que el programa puede usar para probar reglas.
- **Barra**: resumen del precio durante un intervalo; incluye apertura, máximo,
  mínimo y cierre.
- **Temporalidad**: duración de cada barra, como un minuto (`m1`) o una hora
  (`h1`).
- **Backtest**: simulación de una regla sobre precios pasados.
- **Estrategia**: conjunto de reglas que decide cuándo entrar y salir.
- **Equity**: evolución simulada del capital en el tiempo.
- **OOS / fuera de muestra**: tramo reservado para probar la estrategia con
  datos distintos del tramo principal.
- **Sobreajuste**: cuando una regla parece buena porque se adaptó demasiado al
  histórico concreto, pero no se comporta igual con datos nuevos.
- **Robustez**: capacidad de mantener resultados razonables al cambiar datos,
  parámetros o el orden de las operaciones.
- **EA**: asesor experto; programa de MetaTrader que puede automatizar una
  estrategia.
- **Drawdown**: caída del capital desde un máximo anterior hasta un mínimo
  posterior.
- **MAE / MFE**: excursión adversa máxima (lo peor que fue una operación antes
  de cerrar) y excursión favorable máxima (lo mejor que llegó a estar).

## 14. Privacidad y copia de seguridad

SophieQuant guarda estrategias, ajustes y datos en el ordenador. En Windows, la
carpeta local habitual es:

```text
%APPDATA%\com.sophiequant.app
```

Para hacer una copia de seguridad, cierra SophieQuant, pulsa `Windows + R`,
escribe la ruta anterior y pulsa Intro. Copia la carpeta completa a un disco
externo u otra ubicación segura. **Copia**, no muevas ni borres la carpeta
original. Mantén la copia privada: puede contener tus estrategias y tus
históricos.

No compartas archivos de datos completos para pedir soporte. Los resultados son
locales; esta aplicación no es un servicio de asesoramiento ni un intermediario
de inversión.
