// Veredictos de robustez consolidados + marca out-of-sample en el grafico.
// Bloque 1 y 2 de la lista final de replica-diff.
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

test.describe('Veredictos de robustez', () => {
  test('V-H1 el navegador no presenta ni calcula veredictos simulados', async ({ page }) => {
    await page.goto('/#/strategy/3')
    await expect(page.getByRole('heading', { name: /veredictos de robustez/i })).toBeVisible()
    await expect(page.getByRole('status')).toContainText(/requiere la aplicación de escritorio/i)
    await expect(page.getByRole('button', { name: /calcular veredictos/i })).toHaveCount(0)
    await expect(page.getByText(/sin dependencias frágiles detectadas/i)).toHaveCount(0)

    const a11y = await new AxeConstructor({ page }).analyze()
    expect(a11y.violations).toEqual([])
  })

  test('V-H2 el banco no permite calcular robustez simulada en el navegador', async ({ page }) => {
    await page.goto('/#/bank')
    await expect(page.getByRole('columnheader', { name: /robustez/i })).toBeVisible()
    await expect(page.getByRole('button', { name: /calcular veredictos/i })).toBeDisabled()
    await expect(page.getByRole('status')).toContainText(/no calcula ni inventa resultados de robustez/i)
  })

  test('V-H4 BUG-022 la ficha carga los veredictos ya calculados sin recalcular', async ({ page }) => {
    // Escritorio simulado: la estrategia ya tiene veredicto guardado (como
    // tras «Calcular veredictos» en el Banco). Abrir la ficha debe mostrarlo
    // sin pulsar nada y sin llamar al cálculo del motor.
    await page.addInitScript(() => {
      const llamadas = { listar: 0, calcular: 0 }
      ;(window as unknown as { __llamadasVeredictos: typeof llamadas }).__llamadasVeredictos = llamadas
      const guardado = {
        strategyId: 7, nombre: 'Guardada', overall: 'fail', calculadoEn: 1_700_000_000,
        avisoComparaciones: 'Se probaron 4000 estrategias para encontrar esta. Cuantas más se prueban, más fácil es que alguna parezca buena solo por suerte.',
        checks: {
          walkForward: { estado: 'pass', detalle: 'WFE 100 % · 94 trades OOS', valor: 100 },
          monteCarlo: { estado: 'pass', detalle: '6/6 pruebas superadas', valor: 6 },
          spp: { estado: 'fail', detalle: 'impacto máximo 171,8 %', valor: 171.8 },
          perfil: { estado: 'pass', detalle: '2/2 parámetros en meseta', valor: 2 },
          holdout: { estado: 'pending', detalle: 'sin evidencia suficiente en holdout final: 3 de 20 operaciones', valor: null },
        },
      }
      Object.defineProperty(window, '__TAURI__', {
        configurable: true,
        value: {
          core: {
            invoke: async (command: string) => {
              if (command === 'get_strategy') return {
                id: 7, name: 'Guardada', symbol: 'USDJPY', timeframe: 'h1', robustScore: 40,
                netProfit: 384, profitFactor: 1.8, winRate: 0.55, maxDD: 12, nTrades: 200, sharpe: 1.1,
                equity: [100, 130], oosFrac: 0.5,
              }
              if (command === 'list_custom_analyses') return { rows: [] }
              if (command === 'get_strategy_verdicts') { llamadas.listar += 1; return { rows: [guardado] } }
              if (command === 'compute_strategy_verdicts') {
                llamadas.calcular += 1
                return { rows: [{ ...guardado, overall: 'pass',
                  checks: { ...guardado.checks,
                    spp: { estado: 'pass', detalle: 'recalculado sin dependencias frágiles', valor: 0 } } }] }
              }
              throw new Error(`Comando inesperado en prueba: ${command}`)
            },
          },
        },
      })
    })
    await page.goto('/#/strategy/7')

    // El veredicto guardado se ve al abrir, sin estado vacío y sin calcular.
    await expect(page.getByText('impacto máximo 171,8 %')).toBeVisible()
    await expect(page.getByText(/holdout final \(no usado para buscar\)/i)).toBeVisible()
    await expect(page.getByText(/sin evidencia suficiente en holdout/i)).toBeVisible()
    await expect(page.getByText(/se probaron 4000 estrategias/i)).toBeVisible()
    await expect(page.getByText(/nunca hay un verde sin motivo/i)).toBeVisible()
    const a11y = await new AxeConstructor({ page }).analyze()
    expect(a11y.violations).toEqual([])
    await expect(page.getByText(/todavía no hay veredictos calculados/i)).toHaveCount(0)
    await expect(page.getByRole('button', { name: /^recalcular$/i })).toBeVisible()
    const llamadas = await page.evaluate(() =>
      (window as unknown as { __llamadasVeredictos: { listar: number; calcular: number } }).__llamadasVeredictos)
    expect(llamadas.listar).toBeGreaterThan(0)
    expect(llamadas.calcular).toBe(0)

    // Recalcular sigue funcionando y sustituye el resultado mostrado.
    await page.getByRole('button', { name: /^recalcular$/i }).click()
    await expect(page.getByText('recalculado sin dependencias frágiles')).toBeVisible()
    const trasRecalcular = await page.evaluate(() =>
      (window as unknown as { __llamadasVeredictos: { listar: number; calcular: number } }).__llamadasVeredictos)
    expect(trasRecalcular.calcular).toBe(1)
  })

  test('V-H5 el veredicto guardado no se pierde al entrar en la ficha y volver al Banco', async ({ page }) => {
    // Regresión 2026-12-30 en el Windows de Jesús: el Banco enseñaba
    // veredictos al iniciar, pero tras abrir una ficha volvía a «SIN
    // EVIDENCIA» hasta pulsar «Calcular evidencias». El veredicto guardado
    // debe leerse igual en Banco y ficha, sin recalcular nunca.
    await page.addInitScript(() => {
      const llamadas = { listar: 0, calcular: 0 }
      ;(window as unknown as { __llamadasVeredictos: typeof llamadas }).__llamadasVeredictos = llamadas
      const estrategia = {
        id: 7, name: 'Calificada', symbol: 'GBPUSD', timeframe: 'h4', direction: 'short',
        robustScore: 85, netProfit: 1823, profitFactor: 1.37, winRate: 0.48,
        maxDD: 6.8, nTrades: 173, sharpe: 1.73, createdAt: 1_700_000_000,
        lastRun: { equity: [100, 130], oosFrac: 0.5, status: 'done' },
      }
      const guardado = {
        strategyId: 7, nombre: 'Calificada', overall: 'pass', calculadoEn: 1_700_000_000,
        checks: {
          walkForward: { estado: 'pass', detalle: 'superó la puerta al generarse con robustez estricta', valor: 72 },
          monteCarlo: { estado: 'pass', detalle: '6/6 pruebas superadas', valor: 6 },
          spp: { estado: 'pass', detalle: 'la ventaja aguantó', valor: 100 },
          perfil: { estado: 'pass', detalle: 'sin picos puntuales', valor: 100 },
          holdout: { estado: 'pass', detalle: 'holdout final: 25 operaciones', valor: 1.4 },
        },
      }
      Object.defineProperty(window, '__TAURI__', {
        configurable: true,
        value: {
          core: {
            invoke: async (command: string) => {
              if (command === 'list_bank') return [estrategia]
              if (command === 'get_strategy') return { ...estrategia, equity: [100, 130], oosFrac: 0.5 }
              if (command === 'list_custom_analyses') return { rows: [] }
              if (command === 'get_strategy_verdicts') { llamadas.listar += 1; return { rows: [guardado] } }
              if (command === 'compute_strategy_verdicts') {
                llamadas.calcular += 1
                return { rows: [guardado] }
              }
              throw new Error(`Comando inesperado en prueba: ${command}`)
            },
          },
        },
      })
    })
    await page.goto('/#/bank')
    await expect(page.getByText('Calificada')).toBeVisible()
    await expect(page.getByText('APROBADA')).toBeVisible()
    await expect(page.getByText('SIN EVIDENCIA')).toHaveCount(0)

    // Entrar en la ficha: mismo veredicto guardado, sin recalcular.
    await page.getByText('Calificada').click()
    await expect(page.getByText(/superó la puerta al generarse con robustez estricta/i)).toBeVisible()

    // Volver al Banco: sigue APROBADA sin pulsar «Calcular veredictos».
    await page.goBack()
    await expect(page.getByText('Calificada')).toBeVisible()
    await expect(page.getByText('APROBADA')).toBeVisible()
    await expect(page.getByText('SIN EVIDENCIA')).toHaveCount(0)
    const llamadas = await page.evaluate(() =>
      (window as unknown as { __llamadasVeredictos: { listar: number; calcular: number } }).__llamadasVeredictos)
    expect(llamadas.listar).toBeGreaterThan(0)
    expect(llamadas.calcular).toBe(0)
    const a11y = await new AxeConstructor({ page }).analyze()
    expect(a11y.violations).toEqual([])
  })

  test('V-H3 el Laboratorio tiene la pestaña de veredictos', async ({ page }) => {
    await page.goto('/#/analyzer')
    await page.getByRole('tab', { name: /veredictos/i }).click()
    await expect(page.getByRole('heading', { name: /veredictos de robustez por estrategia/i })).toBeVisible()
  })
})

test.describe('Zona out-of-sample', () => {
  test('Z-H1 la curva de equity marca la zona fuera de muestra', async ({ page }) => {
    await page.goto('/#/strategy/3')
    await expect(page.getByText(/fuera de entrenamiento/i).first()).toBeVisible()
    await expect(page.getByText(/los parámetros no se eligieron/i).first()).toBeVisible()
  })

  test('Z-H2 el gráfico de velas también la marca', async ({ page }) => {
    await page.goto('/#/strategy/3/chart')
    await expect(page.locator('svg[role="group"]').first()).toBeVisible({ timeout: 10_000 })
    await expect(page.getByText(/validación \+ holdout/i).first()).toBeVisible()
  })

  test('Z-H3 la matriz no afirma una muestra suficiente con datos fake', async ({ page }) => {
    await page.goto('/#/wfmatrix')
    await page.getByRole('button', { name: /correr matriz/i }).click()
    await expect(page.getByText(/poca data OOS: <30 trades o <1 año/i)).toBeVisible({ timeout: 10_000 })
  })
})
