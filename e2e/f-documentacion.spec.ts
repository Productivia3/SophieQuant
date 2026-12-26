// Reorganización visual (2026-12-26): menú en dos niveles, Documentación
// en sencillo y ayuda contextual discreta («?» pequeño, ver más en letra
// pequeña). Sin recortar funcionalidad: ninguna pantalla desaparece.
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

test.describe('Menú en dos niveles', () => {
  test('el camino normal está visible y el resto tras Avanzado', async ({ page }) => {
    await page.goto('/#/')
    const nav = page.getByRole('navigation', { name: 'Módulos' })
    for (const label of ['Inicio', 'Constructor', 'Banco de estrategias', 'Datos', 'Exportar a MT5', 'Documentación']) {
      await expect(nav.getByRole('link', { name: label })).toBeVisible()
    }
    // lo avanzado no se ve hasta desplegar, pero no ha desaparecido
    await expect(nav.getByRole('link', { name: 'Paridad' })).toHaveCount(0)
    await expect(nav.getByRole('link', { name: 'Sistema de diseño' })).toHaveCount(0)
    const avanzado = nav.getByRole('button', { name: /avanzado/i })
    await expect(avanzado).toHaveAttribute('aria-expanded', 'false')
    await avanzado.click()
    await expect(avanzado).toHaveAttribute('aria-expanded', 'true')
    for (const label of ['Retesteo', 'Refinador', 'Optimizador', 'Matriz WF', 'Monte Carlo',
      'Robustez (SPP/Perf)', 'Proyectos guardados', 'Cartera', 'Laboratorio',
      'Importar datos', 'Paridad', 'Sistema de diseño', 'Ajustes']) {
      await expect(nav.getByRole('link', { name: label })).toBeVisible()
    }
  })

  test('entrar en una pantalla avanzada despliega el menú solo', async ({ page }) => {
    await page.goto('/#/diff')
    const nav = page.getByRole('navigation', { name: 'Módulos' })
    await expect(nav.getByRole('link', { name: 'Paridad' })).toBeVisible()
  })
})

test.describe('Documentación', () => {
  test('flujo, métricas, veredicto, exportar y glosario buscable', async ({ page }) => {
    await page.goto('/#/docs')
    await expect(page.getByRole('heading', { name: 'Documentación' })).toBeVisible()
    await expect(page.getByRole('heading', { name: 'El flujo completo' })).toBeVisible()
    await expect(page.getByText(/por qué a veces no se guarda ninguna estrategia/i)).toBeVisible()
    await expect(page.getByRole('heading', { name: /exportar a mt5 y compilar/i })).toBeVisible()
    await expect(page.getByText(/nada de lo que sigue promete rentabilidad/i)).toBeVisible()

    const buscador = page.getByLabel('Buscar en el glosario')
    await buscador.fill('holdout')
    await expect(page.locator('#doc-holdout')).toBeVisible()
    await expect(page.locator('#doc-sharpe')).toHaveCount(0)
    await buscador.fill('término que no existe')
    await expect(page.getByText(/ningún término coincide/i)).toBeVisible()

    const a11y = await new AxeConstructor({ page }).analyze()
    expect(a11y.violations).toEqual([])
  })
})

test.describe('Ayuda contextual discreta', () => {
  test('el «?» del Banco explica en el sitio y «ver más» aterriza en el término', async ({ page }) => {
    await page.goto('/#/bank')
    await expect(page.getByRole('table')).toBeVisible()
    await page.getByRole('button', { name: /qué es profit factor/i }).click()
    const nota = page.getByRole('note')
    await expect(nota).toBeVisible()
    await expect(nota).toContainText(/por cada euro que pierdes/i)
    // sigue en el Banco: la explicación no saca de la pantalla
    await expect(page).toHaveURL(/\/#\/bank/)
    await nota.getByRole('link', { name: 'ver más' }).click()
    await expect(page).toHaveURL(/\/#\/docs\?termino=profit-factor/)
    await expect(page.locator('#doc-profit-factor')).toBeVisible()
  })

  test('la ayuda se cierra con Escape y con clic fuera', async ({ page }) => {
    await page.goto('/#/bank')
    await expect(page.getByRole('table')).toBeVisible()
    await page.getByRole('button', { name: /qué es max dd/i }).click()
    await expect(page.getByRole('note')).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('note')).toHaveCount(0)
    await page.getByRole('button', { name: /qué es sharpe/i }).click()
    await expect(page.getByRole('note')).toBeVisible()
    await page.getByRole('heading', { name: /banco de estrategias/i }).click()
    await expect(page.getByRole('note')).toHaveCount(0)
  })
})

test.describe('Simple por defecto', () => {
  test('Constructor: símbolo, timeframe y botón; lo demás tras Opciones avanzadas', async ({ page }) => {
    await page.goto('/#/build/new')
    await expect(page.getByLabel('Símbolo')).toBeVisible()
    await expect(page.getByRole('button', { name: /generar estrategias/i })).toBeEnabled()
    await expect(page.getByLabel('Condición semilla', { exact: true })).toBeHidden()
    await expect(page.getByLabel(/exigir robustez estricta/i)).toBeHidden()
    await page.getByText('Opciones avanzadas').click()
    // valores por defecto intactos tras el desplegable
    await expect(page.getByLabel(/exigir robustez estricta/i)).toBeChecked()
    await expect(page.getByLabel('Estrategias objetivo')).toHaveValue('100')
  })

  test('Ficha: un solo Sharpe a primera vista y lo avanzado tras Avanzado', async ({ page }) => {
    await page.goto('/#/strategy/3')
    await expect(page.getByText('Sharpe anualizado')).toBeVisible()
    await expect(page.getByText('Sharpe por operacion')).toBeHidden()
    await expect(page.getByText(/analisis personalizado \(python\)/i)).toBeHidden()
    await page.locator('summary', { hasText: 'Avanzado' }).first().click()
    await expect(page.getByText('Sharpe por operacion')).toBeVisible()
    await expect(page.getByText(/analisis personalizado \(python\)/i)).toBeVisible()
  })
})
