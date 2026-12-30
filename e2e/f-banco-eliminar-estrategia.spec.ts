// Eliminar estrategias del Banco (pedido por Jesús el 2026-12-30):
// botón discreto por fila, confirmación en el sitio que dice qué se borra
// y qué no se toca, cancelar no borra y confirmar la hace desaparecer.
import { test, expect } from '@playwright/test'
import AxeBuilder from '@axe-core/playwright'

test.describe('Eliminar estrategias del Banco', () => {
  test('cancelar no borra y confirmar elimina la estrategia del Banco', async ({ page }) => {
    await page.goto('/#/bank')
    const filas = page.locator('tbody tr')
    await expect(filas.first()).toBeVisible()
    const antes = await filas.count()
    expect(antes).toBeGreaterThan(1)
    const nombre = (await filas.first().locator('td').first().textContent()) ?? ''

    await page.getByRole('button', { name: /^Eliminar / }).first().click()
    // sigue en el Banco: un clic nunca borra, y la confirmación es clara
    await expect(page).toHaveURL(/\/#\/bank/)
    await expect(page.getByText(/Se borran la estrategia, sus corridas, veredictos/i)).toBeVisible()
    await expect(page.getByText(/Tus datos importados y el \.mq5 ya guardado fuera no se tocan/i)).toBeVisible()
    await expect(filas).toHaveCount(antes)

    await page.getByRole('button', { name: 'Cancelar' }).click()
    await expect(filas).toHaveCount(antes)
    await expect(page.getByText(/Se borran la estrategia/i)).toHaveCount(0)

    await page.getByRole('button', { name: /^Eliminar / }).first().click()
    await page.getByRole('button', { name: /^Confirmar eliminar / }).click()
    await expect(filas).toHaveCount(antes - 1)
    await expect(page.getByText(/eliminada del Banco/i)).toBeVisible()
    expect(nombre.length).toBeGreaterThan(0)

    const axe = await new AxeBuilder({ page }).analyze()
    expect(axe.violations).toEqual([])
  })

  test('eliminar desde la ficha vuelve al Banco con aviso', async ({ page }) => {
    await page.goto('/#/bank')
    const filas = page.locator('tbody tr')
    await expect(filas.first()).toBeVisible()
    const antes = await filas.count()
    await filas.first().click()
    await expect(page).toHaveURL(/\/#\/strategy\//)

    await page.getByRole('button', { name: /^Eliminar / }).click()
    await page.getByRole('button', { name: /^Confirmar eliminar / }).click()
    await expect(page).toHaveURL(/\/#\/bank/)
    await expect(page.getByText(/eliminada del Banco/i)).toBeVisible()
    await expect(filas).toHaveCount(antes - 1)
  })
})
