// Glosario en español sencillo: una frase llana por término y un ejemplo
// con números cuando ayuda. Lo usan la ayuda contextual «?» y la página de
// Documentación, para que la explicación sea la misma en los dos sitios.
export interface GlossaryTerm {
  id: string
  term: string
  short: string
  example?: string
  good?: string
}

export const glossary: GlossaryTerm[] = [
  {
    id: 'profit-factor', term: 'Profit factor (PF)',
    short: 'Cuánto ganas por cada euro que pierdes. Por debajo de 1, la estrategia pierde dinero en conjunto.',
    example: 'PF 1,5 significa que por cada 100 € perdidos en operaciones malas, las buenas ganaron 150 €.',
    good: 'Menos de 1: pierde. Entre 1 y 1,3: justo. Más de 1,3: empieza a ser interesante. Más de 2 en el pasado suele ser sospechoso de ajuste al pasado.',
  },
  {
    id: 'max-dd', term: 'Max DD (drawdown máximo)',
    short: 'La peor racha: cuánto bajó la cuenta desde su punto más alto hasta el más bajo antes de recuperarse.',
    example: 'Un Max DD del 20 % en una cuenta de 10.000 € significa que en el peor momento ibas perdiendo 2.000 € desde el máximo.',
    good: 'Cuanto menor, mejor. Más del 30 % es difícil de aguantar en la práctica, aunque al final gane.',
  },
  {
    id: 'sharpe', term: 'Sharpe',
    short: 'Cuánto ganas en relación con los sustos que da la cuenta. A igual beneficio, gana el que lo consigue con menos altibajos.',
    example: 'Dos estrategias ganan 1.000 €: la que lo hizo subiendo poco a poco tiene mejor Sharpe que la que subió y bajó como una montaña rusa.',
    good: 'Menos de 0,5: flojo. Entre 0,5 y 1: aceptable. Más de 1: bueno. Más de 2 en datos pasados: desconfía.',
  },
  {
    id: 'score', term: 'Score',
    short: 'Una nota única que ordena las estrategias ya calificadas. Solo sirve para ordenar, no aprueba ni suspende a nadie.',
    example: 'Si dos estrategias pasan todos los criterios de robustez, la de mayor score va primero en la lista.',
    good: 'No hay un score «bueno» en sí: compáralo solo entre estrategias de la misma generación.',
  },
  {
    id: 'tasa-acierto', term: 'Tasa de acierto',
    short: 'Qué porcentaje de operaciones acabó en beneficio. Acertar mucho no basta si cuando pierdes, pierdes mucho.',
    example: 'Acertar el 80 % de las veces ganando 10 € y perder el 20 % perdiendo 100 € es perder dinero.',
    good: 'Mírala siempre junto al PF. Una tasa del 40 % puede ser rentable si las ganancias son grandes.',
  },
  {
    id: 'beneficio-neto', term: 'Beneficio neto',
    short: 'Lo ganado o perdido en total, ya descontados spread, slippage, comisión y swap.',
    example: 'Si el bruto fue 1.200 € y los costes sumaron 200 €, el neto es 1.000 €.',
    good: 'Positivo es necesario pero no suficiente: importa también con cuántas operaciones y con qué Max DD se consiguió.',
  },
  {
    id: 'costes', term: 'Costes: spread, slippage, comisión y swap',
    short: 'Lo que se queda el camino: el spread es la diferencia entre precio de compra y venta, el slippage es que la orden se ejecuta a un precio algo peor, la comisión es lo que cobra el broker por operar y el swap es el coste (o ingreso) por mantener la posición de un día para otro.',
    example: 'Operar mucho con objetivos pequeños hace que los costes se coman el beneficio: 100 operaciones a 2 € de coste son 200 €.',
    good: 'Si los costes son una parte grande del beneficio bruto, la estrategia es frágil: un broker algo más caro la hunde.',
  },
  {
    id: 'timeframe', term: 'Timeframe (TF)',
    short: 'El tamaño de cada vela: m1 es un minuto por vela, h1 una hora, d1 un día. La estrategia mira velas de ese tamaño.',
    example: 'En h1, una señal solo puede aparecer una vez por hora, cuando cierra la vela.',
    good: 'Timeframes pequeños dan más operaciones y más costes; grandes, menos operaciones y señales más lentas.',
  },
  {
    id: 'metodo-busqueda', term: 'Método de búsqueda',
    short: 'La idea de partida que orienta parte de la búsqueda, por ejemplo cruce de medias o ruptura con filtro de tendencia. No es la semilla: la semilla es solo el número del azar. Y no encierra la búsqueda: el resto explora todo el catálogo.',
    example: 'Con método «cruce de medias», parte de las candidatas parten de ahí y el resto prueba otras combinaciones. Cambiar el método cambia la idea; cambiar la semilla solo cambia la tanda.',
  },
  {
    id: 'semilla-busqueda', term: 'Semilla de búsqueda',
    short: 'El número del que parte el azar de la generación. Con la misma semilla, los mismos datos y la misma configuración, la búsqueda prueba exactamente las mismas candidatas.',
    example: 'Si una generación con semilla 1000 no guarda ninguna, repetirla tal cual dará lo mismo; cambiar la semilla a 1001 explora candidatas distintas.',
    good: 'No hay semilla buena ni mala: sirve para repetir una búsqueda o para explorar otra tanda sin cambiar nada más.',
  },
  {
    id: 'cobertura-equilibrada', term: 'Cobertura equilibrada',
    short: 'La exploración reparte las candidatas por igual entre el método de búsqueda elegido y la exploración libre, y entre compra y venta, en vez de dejarlo al azar.',
    example: 'De cada 24 candidatas nuevas, 6 parten del método de búsqueda elegido en compra, 6 en venta, 6 exploran libre en compra y 6 en venta.',
    good: 'Déjala activada salvo que quieras reproducir una búsqueda antigua tal cual.',
  },
  {
    id: 'oos', term: 'OOS (fuera de muestra)',
    short: 'Datos que la estrategia no vio mientras se buscaba. Sirven para comprobar si funciona también fuera del examen que estudió.',
    example: 'Se busca con 2020–2023 y se comprueba en 2024: ese tramo es OOS.',
    good: 'Si gana en entrenamiento y pierde en OOS, probablemente estaba memorizando el pasado.',
  },
  {
    id: 'holdout', term: 'Holdout',
    short: 'El tramo final de datos que no se usa ni para buscar ni para elegir. Es el examen sorpresa de verdad.',
    example: 'SophieQuant reserva el último 20 % como holdout y no lo toca hasta el veredicto.',
    good: 'Si una estrategia solo se mira en el holdout una vez, el resultado es honesto. Mirarlo muchas veces lo convierte en entrenamiento.',
  },
  {
    id: 'wfe', term: 'WFE (eficiencia walk-forward)',
    short: 'Compara lo que gana fuera de muestra con lo que ganaba dentro. Cerca del 100 % significa que conserva su rendimiento.',
    example: 'WFE del 50 %: fuera de muestra gana la mitad que dentro. Es el mínimo que pide el modo estricto.',
    good: 'Menos del 50 %: flojo. Entre 50 % y 100 %: razonable. Más del 100 % puede ser suerte en ese tramo.',
  },
  {
    id: 'spp', term: 'SPP (prueba de parámetros)',
    short: 'Comprueba que la estrategia no dependa de un número exacto: se mueven un poco sus parámetros y debe seguir funcionando.',
    example: 'Si con una media de 20 gana y con 19 o 21 pierde, el 20 era casualidad, no una ventaja real.',
    good: 'Debe aprobar: una estrategia que solo funciona con el ajuste exacto es frágil.',
  },
  {
    id: 'monte-carlo', term: 'Monte Carlo',
    short: 'Se repite la historia muchas veces con pequeñas variaciones (orden de operaciones, costes, saltos) para ver si el resultado aguanta o era suerte.',
    example: 'Si en 1.000 repeticiones casi siempre gana algo parecido, hay margen. Si la mitad pierde, el resultado original era frágil.',
    good: 'En modo estricto debe pasar las 6 comprobaciones (6/6). Sin operaciones no hay evidencia: nunca es un aprobado.',
  },
  {
    id: 'atr', term: 'ATR',
    short: 'Mide cuánto se mueve el precio normalmente. Sirve para poner el stop y el objetivo a una distancia proporcional a ese movimiento.',
    example: 'Stop a 2 ATR: si el precio se mueve 10 puntos al día, el stop va a 20 puntos.',
    good: 'No es bueno ni malo: es una regla de medir. Stops muy cortos saltan por ruido; muy largos arriesgan mucho por operación.',
  },
  {
    id: 'mae-mfe', term: 'MAE y MFE',
    short: 'MAE es lo peor que se puso cada operación antes de cerrar; MFE, lo mejor que llegó a ir. Compararlos dice si la salida aprovecha el recorrido.',
    example: 'Si el MFE medio es +3 % y el resultado medio +0,5 %, la salida está dejando escapar gran parte de la ganancia.',
  },
  {
    id: 'robustez', term: 'Robustez',
    short: 'Que la estrategia siga funcionando cuando cambian un poco los datos, los parámetros o los costes. Es lo contrario de estar ajustada al pasado.',
    example: 'Una estrategia robusta gana algo parecido en entrenamiento, validación y holdout, no solo en un tramo.',
    good: 'El veredicto lo resume en puertas explicables: sin evidencia nunca hay aprobado.',
  },
  {
    id: 'numero-magico', term: 'Número mágico',
    short: 'Un número que lleva el EA exportado para reconocer sus propias posiciones en MT5 y no tocar las tuyas ni las de otro EA.',
    example: 'Si abres una operación manual en el mismo símbolo, el EA la ignora porque no lleva su número.',
  },
  {
    id: 'huella', term: 'Huella de la estrategia',
    short: 'Un código corto que cambia si cambia la regla o la configuración. Sirve para saber exactamente qué versión exportaste.',
    example: 'Si la huella del EA en MT5 no coincide con la de la ficha, no es la misma estrategia.',
  },
  {
    id: 'hedging-netting', term: 'Hedging y netting',
    short: 'Dos formas de cuenta en MT5. En hedging puedes tener varias posiciones del mismo símbolo a la vez; en netting solo una posición neta por símbolo.',
    example: 'En netting, si ya tienes una posición manual en GBPUSD, el EA no abre otra para no mezclarla con la tuya.',
  },
  {
    id: 'overfitting', term: 'Overfitting (sobreajuste)',
    short: 'Cuando la estrategia memoriza el pasado en vez de aprender una ventaja real. En el pasado gana mucho y en el futuro se cae.',
    example: 'Por eso SophieQuant limita a 3 condiciones de entrada: con más, es fácil memorizar y operar poquísimo.',
  },
]

export const glossaryById = new Map(glossary.map(t => [t.id, t]))
