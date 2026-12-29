// Correcciones de la noche del 2026-12-28, tras las pruebas en el Windows
// de Jesús: pantalla negra al exportar, diagnóstico legible, importar sin
// pedir temporalidad, eliminar datos, fecha en el Banco y etiquetas.
import { test, expect } from '@playwright/test'

test.describe('Correcciones 2026-12-28', () => {
  test('exportar con la forma real del motor (sin parametros) no deja la pantalla negra', async ({ page }) => {
    // Se simula el puente Tauri con la respuesta exacta que daba el motor
    // real aquella noche: verificacion SIN `parametros`. Antes la pantalla
    // se caía entera; el mock de navegador sí lo traía y por eso no se vio.
    await page.addInitScript(() => {
      const w = window as unknown as Record<string, unknown>
      w.__TAURI__ = {
        core: {
          invoke: async (cmd: string) => {
            if (cmd === 'list_bank') {
              return [{
                id: 7, name: 'Martillo + Doji', symbol: 'GBPUSD', timeframe: 'h1',
                status: 'active', direction: 'long', createdAt: 1767225600,
                netProfit: 199.74, profitFactor: 1.22, winRate: 0.375,
                maxDD: 2.26, nTrades: 56, sharpe: 0.4, robustScore: null,
                lastRun: { equity: null, oosFrac: 0.5, status: 'done' },
              }]
            }
            if (cmd === 'export_strategy') {
              return {
                code: '// EA de prueba\nvoid OnTick() {}\n',
                verificacion: {
                  regla: 'Martillo + Doji',
                  magic: 910000007,
                  simbolo: 'GBPUSD',
                  timeframe: 'h1',
                  hash: '0123456789abcdef',
                  lotaje: { modo: 'fijo', lotesFijos: 0.1, riesgoPct: 0 },
                  // sin parametros, supuestos ni checklist: la forma que
                  // rompía la pantalla
                  plataforma: 'MetaTrader 5',
                  documento: 'replica/export-verificacion.md',
                },
              }
            }
            return null
          },
        },
      }
    })
    const errores: string[] = []
    page.on('pageerror', e => errores.push(String(e)))
    await page.goto('/#/export')
    await page.getByRole('button', { name: /Martillo \+ Doji/ }).click()
    await page.getByRole('button', { name: /generar código/i }).click()
    await expect(page.locator('pre')).toContainText('EA de prueba')
    await expect(page.getByText(/Identidad del EA: número mágico 910000007/)).toBeVisible()
    await expect(page.getByRole('button', { name: /guardar \.mq5/i })).toBeVisible()
    expect(errores).toEqual([])
  })

  test('importar datos no pide temporalidad y permite eliminar un dataset', async ({ page }) => {
    await page.goto('/#/data-manager')
    await expect(page.getByText(/El símbolo y la temporalidad se detectan del fichero/i)).toBeVisible()
    await expect(page.getByLabel(/Temporalidad de destino de la importación/i)).toHaveCount(0)

    const filas = page.locator('tbody tr')
    const antes = await filas.count()
    expect(antes).toBeGreaterThan(0)
    await page.getByRole('button', { name: /^Eliminar / }).first().click()
    // confirmación clara en la propia fila, con el original a salvo
    await expect(page.getByText(/Tu fichero original no se toca/i)).toBeVisible()
    await page.getByRole('button', { name: /confirmar eliminar/i }).click()
    await expect(page.getByText(/Eliminados los datos/i)).toBeVisible()
    await expect(filas).toHaveCount(antes - 1)
  })

  test('el Banco muestra la fecha de construcción y ordena por antigüedad', async ({ page }) => {
    await page.goto('/#/bank')
    const cabecera = page.getByRole('button', { name: /Ordenar por Construida/i })
    await expect(cabecera).toBeVisible()
    // hay fechas visibles en la columna
    await expect(page.locator('tbody tr').first()).toContainText(/\d{1,2} \w{3} \d{4}/)

    await cabecera.click() // primer clic: ascendente (BUG-021)
    await expect(page.locator('th[aria-sort="ascending"]')).toContainText('Construida')
    const primeraAsc = await page.locator('tbody tr').first().textContent()
    await cabecera.click() // segundo clic: descendente
    await expect(page.locator('th[aria-sort="descending"]')).toContainText('Construida')
    const primeraDesc = await page.locator('tbody tr').first().textContent()
    expect(primeraAsc).not.toBe(primeraDesc)
  })

  test('la ficha etiqueta de qué prueba salen las métricas', async ({ page }) => {
    await page.goto('/#/bank')
    await page.locator('tbody tr').first().click()
    await expect(page.getByText(/Métricas de generación/i)).toBeVisible()
    await expect(page.getByText(/No son la misma prueba que «Probar sobre ticks»/i)).toBeVisible()
  })
})
