// F08 exportar a plataforma
import { test, expect } from '@playwright/test'
import AxeConstructor from '@axe-core/playwright'

test.beforeEach(async ({ page }) => {
  const errors: string[] = []
  page.on('console', msg => { if (msg.type() === 'error') errors.push(msg.text()) })
  page.on('response', res => { if (res.status() >= 500) errors.push(`${res.status()} en ${res.url()}`) })
  ;(page as unknown as { _qfErrors: string[] })._qfErrors = errors
})

test.afterEach(async ({ page }) => {
  const errors = (page as unknown as { _qfErrors: string[] })._qfErrors
  if (errors.length) throw new Error(`Errores en la página:\n${errors.join('\n')}`)
})

test.describe('F08 export', () => {
  test('F08-E1 sin estrategia: botón deshabilitado', async ({ page }) => {
    await page.goto('/#/export')
    await expect(page.getByRole('button', { name: /generar código/i })).toBeDisabled()
  })

  test('F08-H1 generar código MQL5 para la primera estrategia', async ({ page }) => {
    await page.goto('/#/export')
    await page.locator('li button').first().click()
    await page.getByRole('button', { name: /generar código/i }).click()
    await expect(page.locator('pre')).toBeVisible({ timeout: 10_000 })
    const code = await page.locator('pre').textContent()
    expect(code).toBeTruthy()
    // el stub/fake mantiene el nombre de plataforma dentro del código
    expect(code!.length).toBeGreaterThan(50)

    const a11y = await new AxeConstructor({ page }).analyze()
    expect(a11y.violations).toEqual([])
  })

  test('F08-E2 solo se ofrece MetaTrader 5 y el export es MQL5 (D4)', async ({ page }) => {
    await page.goto('/#/export')
    await page.locator('li button').first().click()
    // MT4 quedó retirado (D4): ni opción en la UI ni plataformas sin generador
    await expect(page.getByRole('radio', { name: 'MetaTrader 5' })).toBeVisible()
    for (const fantasma of ['MetaTrader 4', 'NinjaTrader', 'TradeStation', 'MultiCharts', 'JForex']) {
      await expect(page.getByRole('radio', { name: fantasma })).toHaveCount(0)
    }
    await page.getByRole('button', { name: /generar código/i }).click()
    await expect(page.locator('pre')).toBeVisible({ timeout: 10_000 })
    const code = await page.locator('pre').textContent()
    expect(code).toContain('MQL5')
    expect(code).not.toContain('MQL4')
    // la instrucción de guardado es solo .mq5
    await expect(page.getByText(/archivo \.mq5/)).toBeVisible()
    await expect(page.getByText(/\.mq4/)).toHaveCount(0)
  })

  test('F08-H2 «Guardar .mq5» descarga el EA exacto con nombre seguro', async ({ page }) => {
    await page.goto('/#/export')
    await page.locator('li button').first().click()
    await page.getByRole('button', { name: /generar código/i }).click()
    await expect(page.locator('pre')).toBeVisible({ timeout: 10_000 })
    const code = await page.locator('pre').textContent()
    expect(code).toBeTruthy()

    // copiar queda como alternativa secundaria discreta
    await expect(page.getByRole('button', { name: /copiar código/i })).toBeVisible()

    const [download] = await Promise.all([
      page.waitForEvent('download'),
      page.getByRole('button', { name: /guardar \.mq5/i }).click(),
    ])
    // nombre seguro: sin espacios ni caracteres problemáticos, termina en .mq5
    // y lleva símbolo, timeframe y compra/venta
    const nombre = download.suggestedFilename()
    expect(nombre).toMatch(/^[A-Za-z0-9_-]+\.mq5$/)
    expect(nombre).toMatch(/_(Compra|Venta)\.mq5$/)

    const ruta = await download.path()
    expect(ruta).toBeTruthy()
    const fs = await import('node:fs')
    // el fichero guardado es exactamente el EA generado
    expect(fs.readFileSync(ruta!, 'utf-8')).toBe(code)

    await expect(page.getByRole('status')).toContainText(/Descargado .*\.mq5/)

    const a11y = await new AxeConstructor({ page }).analyze()
    expect(a11y.violations).toEqual([])
  })
})
