// Gráfico de operaciones en la ficha (aprobado por Jesús el 2026-12-29):
// velas con flechas compra/venta, patrón e indicador de la regla, y al
// pulsar una orden, explicación con los valores de cada condición.
import { test, expect } from '@playwright/test'
import AxeConstructor from '@axe-core/playwright'

test.beforeEach(async ({ page }) => {
  const errors: string[] = []
  page.on('console', msg => { if (msg.type() === 'error') errors.push(msg.text()) })
  page.on('pageerror', e => errors.push(String(e)))
  ;(page as unknown as { _qfErrors: string[] })._qfErrors = errors
})

test.afterEach(async ({ page }) => {
  const errors = (page as unknown as { _qfErrors: string[] })._qfErrors
  if (errors.length) throw new Error(`Errores en la página:\n${errors.join('\n')}`)
})

test('la ficha dibuja operaciones y explica la orden al pulsarla', async ({ page }) => {
  await page.goto('/#/strategy/1')
  await expect(page.getByRole('heading', { name: /operaciones sobre el gráfico/i }))
    .toBeVisible({ timeout: 10_000 })
  await expect(page.getByLabel(/gráfico de velas con las operaciones/i)).toBeVisible()
  // indicador de la regla, no genérico
  await expect(page.getByLabel(/mostrar ema 50/i)).toBeVisible()
  await expect(page.getByText(/validación \+ holdout/i).first()).toBeVisible()
  // explicación de la primera orden con sus condiciones
  const panel = page.getByLabel(/operación seleccionada/i)
  await expect(panel.getByText(/por qué se ejecutó esta orden/i)).toBeVisible()
  await expect(panel.getByText(/precio frente a ema 50/i)).toBeVisible()
  await expect(panel.getByText(/morning star/i).first()).toBeVisible()
  await expect(panel.getByText(/stop .*objetivo/i)).toBeVisible()
  // pulsar otra flecha cambia la operación seleccionada
  const segunda = page.getByRole('button', { name: /operación 2: compra/i })
  await segunda.click()
  await expect(panel.getByText(/2 de \d+/)).toBeVisible()
  // navegación y zoom sencillos
  await page.getByRole('button', { name: /^siguiente$/i }).click()
  await expect(panel.getByText(/3 de \d+/)).toBeVisible()
  await page.getByRole('button', { name: /^acercar$/i }).click()
  await page.getByRole('button', { name: /ver todo/i }).click()

  const a11y = await new AxeConstructor({ page }).analyze()
  expect(a11y.violations.map(v => `${v.id}: ${v.nodes.map(n => n.html).join(' | ')}`)).toEqual([])
})

test('la pantalla de gráfico reutiliza el mismo componente', async ({ page }) => {
  await page.goto('/#/strategy/3/chart')
  await expect(page.getByLabel(/gráfico de velas con las operaciones/i))
    .toBeVisible({ timeout: 10_000 })
  await expect(page.getByLabel(/mostrar ema 20/i)).toBeVisible()
  await expect(page.getByLabel(/mostrar sma 50/i)).toBeVisible()
  await expect(page.getByText(/por qué se ejecutó esta orden/i)).toBeVisible()
})
