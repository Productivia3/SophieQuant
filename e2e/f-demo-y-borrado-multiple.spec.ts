// Paquete pedido por Jesús el 2026-12-30: «método de búsqueda» en vez de
// «condición semilla», borrar varias estrategias a la vez en el Banco y
// registro demo automático importado desde el fichero que escribe el EA.
import { test, expect } from '@playwright/test'
import AxeBuilder from '@axe-core/playwright'

test.describe('Método de búsqueda, borrado múltiple y seguimiento demo', () => {
  test('el Constructor dice «Método de búsqueda» y lo distingue de la semilla', async ({ page }) => {
    await page.goto('/#/build/new')
    await page.getByText('Opciones avanzadas').click()
    await expect(page.getByLabel('Método de búsqueda', { exact: true })).toBeVisible()
    await expect(page.getByLabel('Semilla de búsqueda', { exact: true })).toBeVisible()
    await expect(page.getByText(/El método de búsqueda solo orienta/i)).toBeVisible()
    await expect(page.getByText(/condición semilla/i)).toHaveCount(0)
  })

  test('seleccionar varias y eliminarlas de una vez, con confirmación', async ({ page }) => {
    await page.goto('/#/bank')
    const filas = page.locator('tbody tr')
    await expect(filas.first()).toBeVisible()
    const antes = await filas.count()
    expect(antes).toBeGreaterThan(2)

    const casillas = page.getByRole('checkbox', { name: /^Seleccionar (?!todas)/ })
    await casillas.nth(0).check()
    await casillas.nth(1).check()
    await expect(page.getByText('2 estrategias seleccionadas')).toBeVisible()

    await page.getByRole('button', { name: 'Eliminar seleccionadas (2)' }).click()
    await expect(page.getByText(/¿Eliminar 2 estrategias\?/i)).toBeVisible()
    await expect(page.getByText(/Tus datos importados y los \.mq5 ya guardados fuera no se tocan/i)).toBeVisible()
    // cancelar no borra
    await page.getByRole('button', { name: 'Cancelar' }).click()
    await expect(filas).toHaveCount(antes)

    await page.getByRole('button', { name: 'Eliminar seleccionadas (2)' }).click()
    await page.getByRole('button', { name: 'Confirmar eliminar 2 estrategias seleccionadas' }).click()
    await expect(filas).toHaveCount(antes - 2)
    await expect(page.getByText(/2 estrategias eliminadas del Banco/i)).toBeVisible()

    const axe = await new AxeBuilder({ page }).analyze()
    expect(axe.violations).toEqual([])
  })

  test('seguimiento demo importa el registro del EA y resume por estrategia', async ({ page }) => {
    await page.goto('/#/demo')
    await expect(page.getByRole('heading', { name: 'Seguimiento demo' })).toBeVisible()
    await expect(page.getByText(/Sin registro manual/i)).toBeVisible()
    await expect(page.getByText(/MQL5\/Files\/SophieQuant\/demo\.csv/i)).toBeVisible()

    const csv = [
      'version;evento;epoch;magic;simbolo;timeframe;deal;posicion;direccion;lotes;precio;beneficio;swap;comision;motivo;comentario',
      '1;inicio;1767225600;910000001;GBPUSD;H4;0;0;;0;0;0;0;0;arranque;huella abc',
      '1;apertura;1767312000;910000001;GBPUSD;H4;1001;501;venta;0.10;1.27000;0;0;0;experto;',
      '1;cierre;1767398400;910000001;GBPUSD;H4;1002;501;compra;0.10;1.26000;100.00;-1.50;0;objetivo;',
      '1;apertura;1767484800;910000001;GBPUSD;H4;1003;502;venta;0.10;1.26500;0;0;0;experto;',
      '1;cierre;1767571200;910000001;GBPUSD;H4;1004;502;compra;0.10;1.27500;-100.00;0;0;stop;',
      '1;rechazo;1767657600;910000001;GBPUSD;H4;0;0;venta;0.10;0;0;0;0;10018;mercado cerrado',
      '1;inicio;1767225601;910000002;GBPUSD;H4;0;0;;0;0;0;0;0;arranque;huella xyz',
      '1;apertura;1767315600;910000002;GBPUSD;H4;2001;601;venta;0.10;1.27100;0;0;0;experto;',
      '1;cierre;1767402000;910000002;GBPUSD;H4;2002;601;compra;0.10;1.28100;-100.00;0;0;stop;',
    ].join('\n')

    await page.locator('input[type="file"]').setInputFiles({
      name: 'demo.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(csv),
    })
    await expect(page.getByText(/9 eventos nuevos/i)).toBeVisible()
    await expect(page.getByText('Operaciones cerradas')).toHaveCount(2)
    await expect(page.getByText(/1 de 2/)).toBeVisible()
    await expect(page.getByText(/1 rechazo del broker registrado/i)).toBeVisible()
    await expect(page.getByText(/En el backtest hizo/i)).toHaveCount(2)

    // Reimportar el mismo fichero no duplica.
    await page.locator('input[type="file"]').setInputFiles({
      name: 'demo.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(csv),
    })
    await expect(page.getByText(/0 eventos nuevos, 9 ya conocidos/i)).toBeVisible()

    const axe = await new AxeBuilder({ page }).analyze()
    expect(axe.violations).toEqual([])
  })
})
