// Editor de la regla común (H5): 1..3 condiciones de entrada del catálogo,
// cuarta bloqueada, y vista previa web distinguida de la persistencia real.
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

test.describe('Editor de condiciones', () => {
  test('E-H1 la ficha muestra las condiciones con contador N de 3', async ({ page }) => {
    await page.goto('/#/strategy/3')
    await expect(page.getByRole('heading', { name: /condiciones de entrada: \d de 3/i })).toBeVisible()
    await expect(page.getByText(/el máximo es 3 a propósito/i)).toBeVisible()
    await expect(page.getByText(/el objetivo y el trailing no cuentan/i)).toBeVisible()
  })

  test('E-H2 el editor añade hasta 3 condiciones y bloquea la cuarta', async ({ page }) => {
    await page.goto('/#/strategy/3/edit')
    await expect(page.getByRole('heading', { name: /condiciones de entrada: \d de 3/i })).toBeVisible()

    for (let i = 0; i < 3; i++) {
      const titulo = await page.getByRole('heading', { name: /condiciones de entrada:/i }).textContent()
      if (/3 de 3/.test(titulo ?? '')) break
      const select = page.locator('#nueva-condicion')
      const valor = await select.locator('option').nth(1).getAttribute('value')
      await select.selectOption(valor ?? '')
      await page.getByRole('button', { name: /añadir condición/i }).click()
    }
    await expect(page.getByRole('heading', { name: /condiciones de entrada: 3 de 3/i })).toBeVisible()
    await expect(page.getByText(/ya tienes 3 condiciones, el máximo/i)).toBeVisible()
    await expect(page.getByRole('button', { name: /añadir condición/i })).toBeDisabled()

    const a11y = await new AxeConstructor({ page }).analyze()
    expect(a11y.violations).toEqual([])
  })

  test('E-H3 el navegador identifica la vista previa y no afirma que guardó', async ({ page }) => {
    await page.goto('/#/strategy/3/edit')
    await expect(page.getByRole('heading', { name: /condiciones de entrada:/i })).toBeVisible()
    await page.getByRole('button', { name: /guardar y recalcular/i }).click()
    await expect(page.getByText(/vista previa.*no se guarda la regla ni se ejecuta el motor rust/i)).toBeVisible({ timeout: 15_000 })
    await expect(page.getByText(/beneficio neto/i).first()).toBeVisible()
    await expect(page.getByText(/antes:/i)).toHaveCount(0)
  })

  test('E-H4 el detalle ofrece el acceso al editor', async ({ page }) => {
    await page.goto('/#/strategy/3')
    await page.getByRole('button', { name: /editar regla/i }).click()
    await expect(page).toHaveURL(/\/strategy\/3\/edit/)
    await expect(page.getByRole('heading', { name: /condiciones de entrada:/i })).toBeVisible()
  })
})
