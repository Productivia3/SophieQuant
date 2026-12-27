// Nombre de fichero seguro para el EA exportado (.mq5).
//
// El nombre de la estrategia puede traer espacios, acentos, paréntesis o
// símbolos que Windows no acepta en un nombre de fichero; aquí se deja
// solo lo seguro y se añade símbolo, timeframe y dirección para que el
// fichero se reconozca de un vistazo en la carpeta de expertos de MT5.

function trozoSeguro(texto: string, maximo: number): string {
  const limpio = texto
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '') // fuera acentos
    .replace(/[^A-Za-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, maximo)
    .replace(/-+$/g, '')
  return limpio
}

export function nombreFicheroMq5(datos: {
  nombre: string
  simbolo?: string
  timeframe?: string
  direccion?: 'long' | 'short'
}): string {
  const partes = [
    trozoSeguro(datos.nombre, 48) || 'estrategia',
    datos.simbolo ? trozoSeguro(datos.simbolo, 16) : '',
    datos.timeframe ? trozoSeguro(datos.timeframe.toUpperCase(), 8) : '',
    datos.direccion === 'short' ? 'Venta' : 'Compra',
  ].filter(Boolean)
  return `${partes.join('_')}.mq5`
}
