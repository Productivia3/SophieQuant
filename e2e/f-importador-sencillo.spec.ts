// Importador sencillo (conclusión de Jesús, 2026-12-29): arriba solo
// «Importar barras» e «Importar ticks»; el símbolo se detecta del nombre
// del fichero y solo se pide elegir si el nombre no lo deja claro.
import { test, expect } from '@playwright/test'

const CSV = Buffer.from(
  'time,open,high,low,close,volume\n1697040000,1.09,1.10,1.08,1.095,100')

test.describe('Importador sencillo', () => {
  test('arriba solo Importar barras e Importar ticks, sin selector de símbolo', async ({ page }) => {
    await page.goto('/#/data-manager')
    await expect(page.getByRole('button', { name: /^Importar barras$/ })).toBeVisible()
    await expect(page.getByRole('button', { name: /^Importar ticks$/ })).toBeVisible()
    await expect(page.getByRole('button', { name: /Importar CSV|Importar ticks MT5/ })).toHaveCount(0)
    await expect(page.getByLabel(/Símbolo de destino de la importación/)).toHaveCount(0)
    await expect(page.getByText(/El símbolo y la temporalidad se detectan del fichero/)).toBeVisible()
    await expect(page.getByText(/hora del servidor de MT5/)).toBeVisible()
    // Sin «Resamplear» (conclusión de Jesús, 2026-12-29) y tamaño legible
    // en KB/MB, nunca «0,0 MB» con datos dentro.
    await expect(page.getByRole('button', { name: /Resamplear/ })).toHaveCount(0)
    await expect(page.getByText(/0[.,]0 MB/)).toHaveCount(0)
    await expect(page.getByText(/\d+ (KB|MB|GB)/).first()).toBeVisible()
  })

  test('detecta el símbolo del nombre MT5 y no pregunta nada', async ({ page }) => {
    await page.goto('/#/data-manager')
    await page.setInputFiles('[data-testid="qdm-file"]', {
      name: 'GBPUSD_202601020001_202612242159.csv',
      mimeType: 'text/csv',
      buffer: CSV,
    })
    await expect(page.getByText(/como GBPUSD/)).toBeVisible({ timeout: 15_000 })
    await expect(page.getByText(/símbolo detectado del fichero/)).toBeVisible()
    await expect(page.getByLabel('Símbolo de estos datos')).toHaveCount(0)
  })

  test('detecta el símbolo con sufijo de broker y temporalidad en el nombre', async ({ page }) => {
    await page.goto('/#/data-manager')
    await page.setInputFiles('[data-testid="qdm-file"]', {
      name: 'GBPUSD.r_H1_202601020000_202601022300.csv',
      mimeType: 'text/csv',
      buffer: CSV,
    })
    await expect(page.getByText(/como GBPUSD/)).toBeVisible({ timeout: 15_000 })
    await expect(page.getByLabel('Símbolo de estos datos')).toHaveCount(0)
  })

  test('nombre ambiguo: pide elegir y explica por qué', async ({ page }) => {
    await page.goto('/#/data-manager')
    await page.setInputFiles('[data-testid="qdm-file"]', {
      name: 'datos.csv',
      mimeType: 'text/csv',
      buffer: CSV,
    })
    await expect(page.getByText(/No he podido detectar el símbolo/)).toBeVisible()
    await page.getByLabel('Símbolo de estos datos').selectOption({ label: 'USDJPY' })
    await page.getByRole('button', { name: /Importar como USDJPY/ }).click()
    await expect(page.getByText(/como USDJPY/)).toBeVisible({ timeout: 15_000 })
  })

  test('símbolo que no existe en la app: lo nombra y pide elegir', async ({ page }) => {
    await page.goto('/#/data-manager')
    await page.setInputFiles('[data-testid="qdm-file"]', {
      name: 'XAUUSD_20260102.csv',
      mimeType: 'text/csv',
      buffer: CSV,
    })
    await expect(page.getByText(/parece de XAUUSD, pero ese símbolo aún no existe/)).toBeVisible()
    await expect(page.getByLabel('Símbolo de estos datos')).toBeVisible()
    await page.getByRole('button', { name: /^Cancelar$/ }).click()
    await expect(page.getByLabel('Símbolo de estos datos')).toHaveCount(0)
  })

  test('la detección cubre los nombres típicos de MT5', async ({ page }) => {
    await page.goto('/#/data-manager')
    const casos = await page.evaluate(async () => {
      // @ts-expect-error módulo servido por Vite en desarrollo
      const m = await import('/src/lib/importDetect.ts')
      const known = ['EURUSD', 'GBPUSD', 'USDJPY', 'AAPL', 'ES']
      const nombres = [
        'GBPUSD_202601020001_202612242159.csv',
        'GBPUSD_H1_202601020000_202601022300.csv',
        'GBPUSD.r_20260102.csv',
        'GBPUSDm_H1_20260102.csv',
        'EURUSD_M15_2024.csv',
        'datos.csv',
        'EURUSD_GBPUSD.csv',
        'XAUUSD_20260102.csv',
        'historico.csv',
      ]
      return nombres.map(n => m.detectSymbolFromFileName(n, known))
    })
    expect(casos.map(c => c.symbol)).toEqual([
      'GBPUSD', 'GBPUSD', 'GBPUSD', 'GBPUSD', 'EURUSD',
      null, null, null, null,
    ])
    expect(casos[6].ambiguous).toBe(true)
    expect(casos[7].candidate).toBe('XAUUSD')
  })
})
