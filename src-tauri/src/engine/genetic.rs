//! engine/genetic.rs — generador V1: búsqueda aleatoria + evolución simple
//! (mutación gaussiana sobre los supervivientes) paralelizada con rayon.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::backtest;
use super::robust::{self, MetricFilter, Robustness};
use super::rule::{Condition, Rule, MAX_ENTRY_CONDITIONS};
use super::rules::Template;
use super::types::{BacktestOutput, Bar, Direction, EngineCfg};

pub trait BuildReporter: Send + Sync {
    /// llamado desde hilos del build; cancel = true para abortar
    fn report(&self, level: &str, msg: &str, passed: u32, total: u32, progress: f64);
    fn cancelled(&self) -> bool;
    /// pausa: el bucle espera sin gastar CPU hasta que se reanude
    fn paused(&self) -> bool { false }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BuildConfig {
    pub kind: String,
    pub symbol_id: i64,
    pub timeframe: String,
    pub template_id: i64,   // 1|2|3
    pub n_target: u32,
    /// Filtros por cualquier metrica (antes: PF minimo y DD maximo fijos).
    pub filters: Vec<MetricFilter>,
    /// Numero minimo de operaciones para considerar valida una estrategia.
    pub min_trades: u32,
    /// Exigir validaciones estrictas y ordenar por score de robustez.
    pub por_robustez: bool,
    pub monte_carlo: bool,
    pub n_iterations: u32,  // presupuesto de backtests
    /// Semilla de la búsqueda (R3.8): misma semilla + mismos datos y
    /// configuración = mismas candidatas. El valor de serie (1000) es el
    /// que usaba la búsqueda histórica antes de hacerla visible.
    pub seed: u64,
    /// Cobertura equilibrada (R3.6): la población inicial y la exploración
    /// rotan por las celdas método elegido/libre × compra/venta en vez de
    /// correlacionar método y dirección. Nuevo defecto seguro desde
    /// 2026-12-26; desactivarlo reproduce la asignación histórica.
    pub cobertura_matriz: bool,
}

impl Default for BuildConfig {
    fn default() -> Self {
        Self {
            kind: "builder".into(),
            symbol_id: 1, timeframe: "m1".into(), template_id: 1,
            n_target: 100,
            filters: vec![
                MetricFilter::new("profitFactor", ">=", 1.15),
                MetricFilter::new("maxDD", "<=", 35.0),
            ],
            min_trades: 20,
            por_robustez: true,
            monte_carlo: true, n_iterations: 4000,
            seed: 1000,
            cobertura_matriz: true,
        }
    }
}

#[derive(Clone)]
pub struct GenStrat {
    /// Regla común completa: dirección + 1..=3 condiciones + salida.
    /// La dirección no consume del máximo de 3 de D5.
    pub rule: Rule,
    pub name: String,
    pub result: BacktestOutput,
    /// Componentes del score de robustez (0-100) y su score final.
    pub robust: Robustness,
}

pub struct BuildOutcome {
    pub strategies: Vec<GenStrat>,
    pub summary: String,
    /// Para el aviso de comparaciones múltiples: cuántas se probaron.
    pub candidatos_evaluados: u32,
    pub pasaron_filtros: u32,
    /// Diagnóstico de la corrida (R3.8): semilla, presupuesto, cobertura
    /// de la matriz y descartes por categoría, en cifras.
    pub diagnostico: BuildDiagnostic,
}

/// Una categoría de descarte con su recuento. Las categorías pueden
/// solaparse: una candidata puede incumplir varios criterios a la vez.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Descarte {
    pub categoria: String,
    pub cantidad: u32,
}

/// Diagnóstico reproducible de una generación (R3.8). El total evaluado
/// nunca supera el presupuesto: la última tanda se recorta a lo que queda.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildDiagnostic {
    pub semilla: u64,
    pub cobertura_matriz: bool,
    /// Presupuesto de candidatas configurado.
    pub presupuesto: u32,
    /// Tandas (generaciones) evaluadas.
    pub tandas: u32,
    pub candidatos_evaluados: u32,
    pub pasaron_filtros: u32,
    /// Finalistas que entraron en la robustez estricta (0 si no aplica).
    pub finalistas_robustez: u32,
    pub calificadas_robustez: u32,
    /// Estrategias que quedan guardadas al final de la corrida.
    pub guardadas: u32,
    /// Celdas de la matriz en la población inicial + exploración:
    /// [método elegido compra, método elegido venta, libre compra,
    /// libre venta]. Las mutaciones heredan de su madre y no cuentan aquí.
    pub celdas_matriz: [u32; 4],
    pub descartes: Vec<Descarte>,
}


/// Categoría legible de un fallo de robustez. El detalle por candidata
/// (parámetro concreto, impacto exacto, beneficio OOS) sirve en la ficha de
/// una estrategia, pero en el diagnóstico de generación convertía el informe
/// en cientos de líneas casi iguales (2026-12-28). Aquí se agrupa por
/// criterio, que es lo que decide qué hacer después.
fn categoria_fallo(fallo: &str) -> String {
    if fallo.starts_with("WFE inferior") {
        "Eficiencia fuera de muestra baja (WFE)".into()
    } else if fallo.starts_with("sin evidencia suficiente") {
        "Pocas operaciones en validación (sin evidencia suficiente)".into()
    } else if fallo.starts_with("validación OOS no rentable") {
        "No rentable en validación".into()
    } else if fallo.starts_with("drawdown en validación OOS") {
        "Drawdown demasiado alto en validación".into()
    } else if let Some(resto) = fallo.strip_prefix("Monte Carlo: ") {
        format!("Monte Carlo: {}", resto.trim_end_matches(" sin resultado"))
    } else if fallo.starts_with("Monte Carlo") {
        "Monte Carlo".into()
    } else if fallo.starts_with("SPP") {
        "Parámetros frágiles (SPP: al moverlos un poco, el resultado se rompe)".into()
    } else if fallo.starts_with("Perfil fuera de meseta") {
        if fallo.contains("(puntual)") {
            "Perfil en pico puntual (solo funciona con ese valor exacto)".into()
        } else if fallo.contains("(unimodal)") {
            "Perfil sin meseta (unimodal)".into()
        } else {
            "Perfil fuera de meseta".into()
        }
    } else if fallo.starts_with("Perfil") {
        "Perfil de parámetros no evaluable".into()
    } else {
        // Sin detalle numérico: la categoría es el texto hasta el primer
        // paréntesis o dos puntos con cifras, acotado.
        fallo.split('(').next().unwrap_or(fallo).trim().trim_end_matches(':').to_string()
    }
}

/// Agrupa los fallos de todas las finalistas por categoría, contando
/// candidatas (una candidata con tres parámetros en pico cuenta una vez en
/// esa categoría). Orden: más candidatas primero.
fn agrupar_fallos<'a>(fallos_por_candidata: impl Iterator<Item = &'a [String]>)
    -> Vec<(String, u32)>
{
    let mut conteo = std::collections::BTreeMap::<String, u32>::new();
    for fallos in fallos_por_candidata {
        let mut vistas = std::collections::BTreeSet::new();
        for fallo in fallos {
            let categoria = categoria_fallo(fallo);
            if vistas.insert(categoria.clone()) {
                *conteo.entry(categoria).or_default() += 1;
            }
        }
    }
    let mut grupos: Vec<(String, u32)> = conteo.into_iter().collect();
    grupos.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    grupos
}

fn base_filter_rank(candidate: &GenStrat, bcfg: &BuildConfig) -> (usize, f64, f64, f64) {
    let metrics = &candidate.result.metrics;
    let min_trades = if bcfg.min_trades == 0 {
        1.0
    } else {
        (metrics.n_trades as f64 / bcfg.min_trades as f64).min(1.0)
    };
    let mut passed = usize::from(metrics.n_trades >= bcfg.min_trades);
    let mut proximity = min_trades;

    for filter in &bcfg.filters {
        let value = robust::metric_value(metrics, &filter.metric).unwrap_or(f64::NEG_INFINITY);
        let ok = match filter.op.as_str() {
            ">=" => value >= filter.value,
            "<=" => value <= filter.value,
            ">" => value > filter.value,
            "<" => value < filter.value,
            _ => false,
        };
        if ok {
            passed += 1;
            proximity += 1.0;
        } else if value.is_finite() {
            let scale = value.abs().max(filter.value.abs()).max(1.0);
            let shortfall = match filter.op.as_str() {
                ">=" | ">" => (filter.value - value).max(0.0),
                "<=" | "<" => (value - filter.value).max(0.0),
                _ => scale,
            };
            proximity += (1.0 - shortfall / scale).clamp(0.0, 0.999);
        }
    }

    // a igualdad de lo demás, preferir menos condiciones: más simple,
    // menos overfitting (D5). El PF va capado: un PF 999 (sin operaciones
    // perdedoras, típico con pocas operaciones) no debe ganar a un PF 1,5
    // con cientos de operaciones.
    (passed, proximity, candidate_score(candidate),
     -(candidate.rule.conditions.len() as f64))
}

/// Puntuación de candidata para ordenar finalistas y élites sin premiar
/// fragilidad: PF capado a 2 (un PF 999 con pocas operaciones es suerte,
/// no ventaja), factor de evidencia por número de operaciones, penalización
/// por drawdown y por complejidad. Solo ordena; las puertas de robustez
/// siguen decidiendo quién se guarda.
fn candidate_score(candidate: &GenStrat) -> f64 {
    let m = &candidate.result.metrics;
    if !m.profit_factor.is_finite() || !m.max_dd.is_finite() || m.net_profit <= 0.0 {
        return f64::NEG_INFINITY;
    }
    let pf = m.profit_factor.min(2.0);
    let evidencia = (m.n_trades as f64 / 100.0).min(1.0).sqrt();
    pf * (0.4 + 0.6 * evidencia) - m.max_dd / 100.0
        - 0.05 * candidate.rule.conditions.len() as f64
}

/// La población inicial explora compra y venta por igual (mitad y mitad).
#[cfg(test)]
fn direction_seed(i: usize) -> Direction {
    if i % 2 == 0 { Direction::Long } else { Direction::Short }
}

/// Celda de la matriz de cobertura (R3.6) para la candidata de exploración
/// número `i`: rota método elegido/libre × compra/venta, de modo que cada
/// celda recibe el mismo número de candidatas y método y dirección no
/// quedan correlacionados (antes el método elegido solo salía en compra
/// y la exploración libre solo en venta). Devuelve dirección, plantilla
/// orientativa (None = exploración libre) e índice de celda 0..4.
/// Sin método elegido, las celdas 0 y 1 también exploran libre.
fn celda_matriz(i: usize, plantilla: Option<Template>) -> (Direction, Option<Template>, usize) {
    match i % 4 {
        0 => (Direction::Long, plantilla, 0),
        1 => (Direction::Short, plantilla, 1),
        2 => (Direction::Long, None, 2),
        _ => (Direction::Short, None, 3),
    }
}

/// Asignación histórica sin matriz: método elegido en compra (pares) y
/// exploración libre en venta (impares). Se conserva para poder reproducir
/// búsquedas anteriores desactivando la cobertura equilibrada.
fn celda_historica(i: usize, plantilla: Option<Template>) -> (Direction, Option<Template>, usize) {
    if i % 2 == 0 {
        (Direction::Long, plantilla, 0)
    } else {
        (Direction::Short, None, 3)
    }
}

fn celda(i: usize, plantilla: Option<Template>, cobertura_matriz: bool)
    -> (Direction, Option<Template>, usize)
{
    if cobertura_matriz { celda_matriz(i, plantilla) } else { celda_historica(i, plantilla) }
}

/// Semilla de la candidata `i` de la población inicial. Con la semilla de
/// serie (1000) coincide con la histórica `1000 + i`.
fn semilla_inicial(base: u64, i: usize) -> u64 {
    base.wrapping_add(i as u64)
}

/// Semilla de la candidata `i` de la generación `gen` (mutación); la
/// exploración suma 1000, como hacía la búsqueda histórica. Con la
/// semilla de serie (1000) reproduce exactamente las semillas antiguas.
fn semilla_generacion(base: u64, gen: usize, i: usize) -> u64 {
    base.wrapping_sub(1000)
        .wrapping_add(gen as u64 * 97 + i as u64)
}

/// Población inicial: 24 reglas repartidas por las celdas de la matriz
/// (6 por celda con cobertura equilibrada). Determinista por semilla.
fn poblacion_inicial(bcfg: &BuildConfig) -> (Vec<Rule>, [u32; 4]) {
    let plantilla = if bcfg.template_id > 0 { Template::from_id(bcfg.template_id) } else { None };
    let mut celdas = [0u32; 4];
    let reglas = (0..24)
        .map(|i| {
            let (dir, semilla_metodo, idx) = celda(i, plantilla, bcfg.cobertura_matriz);
            celdas[idx] += 1;
            random_rule(dir, semilla_inicial(bcfg.seed, i), semilla_metodo)
        })
        .collect();
    (reglas, celdas)
}

/// Condición aleatoria del catálogo completo para esa dirección, con
/// parámetros perturbados dentro de rango. Determinista por semilla.
fn random_condition(dir: Direction, seed: u64, excluir: &[String]) -> Option<Condition> {
    let catalogo: Vec<Condition> = Rule::catalog(dir).into_iter()
        .filter(|c| !excluir.contains(&c.identity_key()))
        .collect();
    if catalogo.is_empty() { return None }
    let mut state = xorshift(seed.max(1));
    let idx = (rnd(&mut state) * catalogo.len() as f64) as usize % catalogo.len();
    let base = catalogo[idx].clone();
    let params: Vec<f64> = base.numeric_params().iter()
        .map(|v| {
            let noise = (rnd(&mut state) - 0.5) * 0.7 * v.abs().max(1.0);
            (v + noise).max(1.0)
        })
        .collect();
    let candidata = base.with_numeric_params(&params);
    // si la perturbación la deja inválida, se usa la de catálogo
    if Rule::new(dir, vec![candidata.clone()]).is_ok() {
        Some(candidata)
    } else {
        Some(base)
    }
}

/// Regla aleatoria de 1 a 3 condiciones distintas. Si hay plantilla semilla
/// elegida por el usuario, entra como primera condición y el resto explora
/// el catálogo: la plantilla orienta, no encierra la búsqueda.
fn random_rule(dir: Direction, seed: u64, plantilla: Option<Template>) -> Rule {
    let mut state = xorshift(seed.max(1));
    let cuantas = 1 + (rnd(&mut state) * MAX_ENTRY_CONDITIONS as f64) as usize
        % MAX_ENTRY_CONDITIONS;
    let mut conditions: Vec<Condition> = Vec::new();
    if let Some(tmpl) = plantilla {
        let base = Rule::from_template(tmpl, tmpl.default_params(), dir);
        conditions.push(base.conditions[0].clone());
    }
    while conditions.len() < cuantas {
        let excluir: Vec<String> = conditions.iter().map(|c| c.identity_key()).collect();
        let Some(cond) = random_condition(dir, seed.wrapping_add(conditions.len() as u64 * 131 + 7), &excluir)
        else { break };
        conditions.push(cond);
    }
    if conditions.is_empty() {
        conditions.push(Condition::MaCross { fast: 20, slow: 50 });
    }
    let mut rule = Rule { direction: dir, conditions, exit: Default::default() };
    // salida variada pero sensata: stop 1,5-3 ATR, objetivo 2-4,5 o sin objetivo
    rule.exit.sl_atr_mult = 1.5 + rnd(&mut state) * 1.5;
    rule.exit.tp_atr_mult = if rnd(&mut state) < 0.2 { 0.0 } else { 2.0 + rnd(&mut state) * 2.5 };
    if rule.validate().is_err() {
        rule.exit = Default::default();
    }
    rule
}

/// Mutación de una regla sin salir nunca de 1..=3 condiciones: perturbar
/// parámetros, añadir una condición, quitar una, cambiar una por otra del
/// catálogo o girar la dirección (1 de cada 8). Determinista por semilla.
fn mutate_rule(base: &Rule, seed: u64) -> Rule {
    let mut state = xorshift(seed.max(1));
    let mut rule = base.clone();
    if seed % 8 == 3 {
        // girar el sentido; los patrones incompatibles se sustituyen por su
        // contrario para que la regla siga siendo válida
        rule.direction = rule.direction.opposite();
        for cond in rule.conditions.iter_mut() {
            if let Condition::Pattern { pattern } = cond {
                if !pattern.compatible(rule.direction) {
                    if let Some(contrario) = pattern.opposite() {
                        *pattern = contrario;
                    }
                }
            }
        }
    }
    match seed % 4 {
        0 => {
            // perturbar parámetros de todas las condiciones
            for cond in rule.conditions.iter_mut() {
                let params: Vec<f64> = cond.numeric_params().iter()
                    .map(|v| {
                        let noise = (rnd(&mut state) - 0.5) * 0.36 * v.abs().max(1.0);
                        (v + noise).max(1.0)
                    })
                    .collect();
                if !params.is_empty() {
                    *cond = cond.with_numeric_params(&params);
                }
            }
        }
        1 if rule.conditions.len() < MAX_ENTRY_CONDITIONS => {
            let excluir: Vec<String> = rule.conditions.iter().map(|c| c.identity_key()).collect();
            if let Some(cond) = random_condition(rule.direction, seed.wrapping_add(17), &excluir) {
                rule.conditions.push(cond);
            }
        }
        2 if rule.conditions.len() > 1 => {
            let idx = (rnd(&mut state) * rule.conditions.len() as f64) as usize
                % rule.conditions.len();
            rule.conditions.remove(idx);
        }
        _ => {
            // cambiar una condición por otra del catálogo
            let idx = (rnd(&mut state) * rule.conditions.len() as f64) as usize
                % rule.conditions.len();
            let excluir: Vec<String> = rule.conditions.iter().enumerate()
                .filter(|(i, _)| *i != idx)
                .map(|(_, c)| c.identity_key())
                .collect();
            if let Some(cond) = random_condition(rule.direction, seed.wrapping_add(29), &excluir) {
                rule.conditions[idx] = cond;
            }
        }
    }
    // si la mutación la deja inválida, se conserva la original
    if rule.validate().is_ok() { rule } else { base.clone() }
}

fn next_generation(
    generation: usize,
    bcfg: &BuildConfig,
    passed: &[GenStrat],
    elites: &[GenStrat],
) -> (Vec<Rule>, [u32; 4]) {
    let plantilla = if bcfg.template_id > 0 { Template::from_id(bcfg.template_id) } else { None };
    let mut celdas = [0u32; 4];
    let reglas = (0..24)
        .map(|i| {
            let seed = semilla_generacion(bcfg.seed, generation, i);
            if !passed.is_empty() && i % 2 == 1 {
                mutate_rule(&passed[i % passed.len()].rule, seed)
            } else if passed.is_empty() && !elites.is_empty() && i % 2 == 1 {
                mutate_rule(&elites[(generation + i) % elites.len()].rule, seed)
            } else {
                // exploración amplia: reglas nuevas del catálogo completo,
                // rotando por las celdas de la matriz (método elegido/libre
                // × compra/venta) para cubrirlas por igual; sin matriz se
                // conserva la asignación histórica (método en compra)
                let (dir, semilla_metodo, idx) = if bcfg.cobertura_matriz {
                    celda_matriz(i / 2, plantilla)
                } else {
                    (Direction::Long, plantilla, 0)
                };
                celdas[idx] += 1;
                random_rule(dir, seed.wrapping_add(1000), semilla_metodo)
            }
        })
        .collect();
    (reglas, celdas)
}

/// Genera `n_target` estrategias que pasan los filtros, con un presupuesto máximo de iteraciones.
pub fn build(
    bars: &[Bar],
    cfg: &EngineCfg,
    bcfg: &BuildConfig,
    reporter: &dyn BuildReporter,
) -> BuildOutcome {
    let mut passed: Vec<GenStrat> = Vec::new();
    let n_target = bcfg.n_target.min(2000);
    // Con robustez estricta el objetivo es de CALIFICADAS, no de primeras
    // que pasan filtros: se acumula un pool triple y se sigue buscando
    // hasta llenarlo o agotar el presupuesto. Antes la búsqueda paraba
    // con las primeras 100 que pasaban filtros (432 candidatas de un
    // presupuesto de 4000) y la robustez solo veía esas (2026-12-29).
    let pool_target = if bcfg.por_robustez {
        (n_target as usize).saturating_mul(3).max(n_target as usize)
    } else {
        n_target as usize
    };
    let mut iterations_left: i64 = bcfg.n_iterations.max(200) as i64;
    // Con robustez estricta la búsqueda SOLO lee el entrenamiento (50 %):
    // validación y holdout no se usan para escoger parámetros.
    let search_bars = if bcfg.por_robustez {
        let cut = super::ops::segment_bounds(bars.len()).0;
        if cut < 300 {
            return BuildOutcome {
                strategies: passed,
                summary: "No se pudo ejecutar: la robustez estricta requiere al menos 300 barras de entrenamiento; importa un dataset más largo.".into(),
                candidatos_evaluados: 0,
                pasaron_filtros: 0,
                diagnostico: BuildDiagnostic {
                    semilla: bcfg.seed,
                    cobertura_matriz: bcfg.cobertura_matriz,
                    presupuesto: bcfg.n_iterations.max(200),
                    ..Default::default()
                },
            };
        }
        &bars[..cut]
    } else {
        bars
    };

    // población inicial: reglas del catálogo completo repartidas por las
    // celdas de la matriz (método elegido/libre × compra/venta)
    let (seeds, mut celdas_matriz) = poblacion_inicial(bcfg);
    let mut current_gen: Vec<Rule> = seeds;
    let mut tandas = 0u32;

    // contador de rechazos por filtro: al final se dice cual esta bloqueando
    let rechazos: Vec<std::sync::atomic::AtomicU32> =
        (0..bcfg.filters.len().max(1)).map(|_| std::sync::atomic::AtomicU32::new(0)).collect();
    let rechazos_min_trades = std::sync::atomic::AtomicU32::new(0);
    let mut candidatos_evaluados = 0u32;
    let mut pasaron_filtros = 0u32;
    let mut elites: Vec<GenStrat> = Vec::new();
    // R3.9: el ATR de las velas de búsqueda es el mismo para todas las
    // candidatas; se calcula una vez y se comparte (resultado idéntico)
    let atr_busqueda = super::indicators::atr(search_bars, 14);
    let mut mejor_profit_factor = 0.0f64;
    let mut mejor_recovery_factor = f64::NEG_INFINITY;
    let mut max_operaciones = 0u32;

    for gen in 0.. {
        if passed.len() >= pool_target || iterations_left <= 0 || reporter.cancelled() { break }
        // pausa: esperar sin gastar CPU hasta reanudar o cancelar
        while reporter.paused() && !reporter.cancelled() {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        // el presupuesto manda: la última tanda se recorta a lo que queda,
        // para que el total evaluado coincida con el presupuesto (R3.8)
        if current_gen.len() as i64 > iterations_left {
            current_gen.truncate(iterations_left.max(0) as usize);
        }
        if current_gen.is_empty() { break }
        tandas += 1;

        let evaluated: Vec<GenStrat> = current_gen
            .par_iter()
            .map(|rule| {
                let r = backtest::run_rule_with_atr(search_bars, rule, cfg, &atr_busqueda)
                    .unwrap_or_default();
                for (idx, filter) in bcfg.filters.iter().enumerate() {
                    if !robust::filter_ok(&r.metrics, filter) {
                        rechazos[idx].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                let enough_trades = r.metrics.n_trades >= bcfg.min_trades;
                if !enough_trades {
                    rechazos_min_trades.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                GenStrat {
                    name: rule.summary_name(),
                    rule: rule.clone(),
                    result: r,
                    robust: Robustness::default(),
                }
            })
            .collect();

        candidatos_evaluados += current_gen.len() as u32;
        for candidate in &evaluated {
            mejor_profit_factor = mejor_profit_factor.max(candidate.result.metrics.profit_factor);
            mejor_recovery_factor = mejor_recovery_factor.max(candidate.result.metrics.rdd);
            max_operaciones = max_operaciones.max(candidate.result.metrics.n_trades);
        }
        let batch: Vec<GenStrat> = evaluated.iter()
            .filter(|candidate| {
                robust::passes(&candidate.result.metrics, &bcfg.filters, bcfg.min_trades)
            })
            .cloned()
            .collect();
        pasaron_filtros += batch.len() as u32;
        elites.extend(evaluated);
        elites.sort_by(|a, b| {
            let (a_passed, a_proximity, a_pf, a_simple) = base_filter_rank(a, bcfg);
            let (b_passed, b_proximity, b_pf, b_simple) = base_filter_rank(b, bcfg);
            b_passed.cmp(&a_passed)
                .then_with(|| b_proximity.partial_cmp(&a_proximity).unwrap_or(std::cmp::Ordering::Equal))
                .then_with(|| b_pf.partial_cmp(&a_pf).unwrap_or(std::cmp::Ordering::Equal))
                .then_with(|| b_simple.partial_cmp(&a_simple).unwrap_or(std::cmp::Ordering::Equal))
        });
        elites.dedup_by(|a, b| a.rule == b.rule);
        elites.truncate(24);
        iterations_left -= current_gen.len() as i64;
        passed.extend(batch);
        if bcfg.por_robustez {
            // El pool conserva las menos frágiles según candidate_score;
            // las mutaciones de la siguiente tanda salen de ahí.
            passed.sort_by(|a, b| candidate_score(b)
                .partial_cmp(&candidate_score(a)).unwrap_or(std::cmp::Ordering::Equal));
            passed.dedup_by(|a, b| a.rule == b.rule);
            passed.truncate(pool_target);
        } else {
            passed.truncate(n_target as usize);
        }

        let p = if bcfg.n_iterations > 0 {
            (bcfg.n_iterations - iterations_left.max(0) as u32) as f64 / bcfg.n_iterations as f64
        } else { 1.0 };
        let progress = p;
        reporter.report(
            "info",
            &format!("generación {}: {} pasadas de {}", gen, passed.len(), bcfg.n_target),
            passed.len() as u32,
            bcfg.n_target,
            progress,
        );

        // nueva generación: mutación de TODOS los seeds (ya que no mutamos sobre los pasados
        // hasta tener variedad); intercalamos mutaciones de los survivors para converger
        let (siguiente, celdas) = next_generation(gen as usize, bcfg, &passed, &elites);
        for (total, n) in celdas_matriz.iter_mut().zip(celdas) { *total += n; }
        current_gen = siguiente;
    }

    // ── seleccion ──────────────────────────────────────────────────────
    // Con el modo estricto solo se conservan candidatos que pasan todas las
    // validaciones; el score ordena los que ya han quedado calificados.
    let mut robust_evaluated = 0usize;
    let mut robust_qualified = 0usize;
    let mut robust_summary = None;
    let mut robust_groups: Vec<(String, u32)> = Vec::new();
    if bcfg.por_robustez && !passed.is_empty() {
        // Finalistas: las n_target menos frágiles del pool. La robustez
        // completa es cara; el pool amplio ya hizo la selección previa
        // con candidate_score sobre entrenamiento.
        passed.sort_by(|a, b| candidate_score(b)
            .partial_cmp(&candidate_score(a)).unwrap_or(std::cmp::Ordering::Equal));
        passed.truncate(n_target as usize);
        let evaluated = passed.len();
        robust_evaluated = evaluated;
        reporter.report(
            "info",
            &format!("evaluando robustez estricta de {evaluated} candidatos..."),
            0,
            bcfg.n_target,
            0.95,
        );
        let atr_completo = super::indicators::atr(bars, 14);
        passed = passed
            .into_par_iter()
            .map(|mut s| {
                s.robust = robust::full_rule(bars, &s.rule, cfg);
                if !bcfg.monte_carlo {
                    s.robust.fallos.push("Monte Carlo integrado desactivado".into());
                    s.robust.calificado = false;
                }
                if s.robust.calificado {
                    s.result = backtest::run_rule_with_atr(bars, &s.rule, cfg, &atr_completo)
                        .unwrap_or_default();
                }
                s
            })
            .collect();
        let qualified = passed.iter().filter(|s| s.robust.calificado).count();
        // Agrupado por criterio: el detalle por parámetro de cada candidata
        // hacía el informe ilegible (cientos de líneas casi iguales).
        let grupos = agrupar_fallos(passed.iter().map(|s| s.robust.fallos.as_slice()));
        robust_groups = grupos.clone();
        passed.retain(|s| s.robust.calificado);
        if qualified < evaluated {
            reporter.report(
                "warn",
                &format!("robustez estricta: {qualified}/{evaluated} candidatos calificados"),
                qualified as u32, bcfg.n_target, 1.0,
            );
        }
        robust_qualified = qualified;
        let mut texto = format!(
            "Robustez estricta: {qualified} de {evaluated} finalistas superaron todas las pruebas (finalistas elegidos entre {pasaron_filtros} que pasaron filtros, premiando muchas operaciones y drawdown bajo, no solo profit factor)."
        );
        if !grupos.is_empty() {
            texto.push_str("\nQué bloqueó a las demás (una candidata puede fallar en varias cosas a la vez):");
            for (categoria, cantidad) in &grupos {
                texto.push_str(&format!("\n· {categoria}: {cantidad} de {evaluated} candidatas"));
            }
        }
        robust_summary = Some(texto);
        passed.sort_by(|a, b| {
            b.robust.score.partial_cmp(&a.robust.score).unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.rule.conditions.len().cmp(&b.rule.conditions.len()))
        });
    } else {
        // orden: mejor PF primero
        passed.sort_by(|a, b| b.result.metrics.profit_factor
            .partial_cmp(&a.result.metrics.profit_factor).unwrap_or(std::cmp::Ordering::Equal));
    }
    // diagnóstico en cifras (R3.8): semilla, presupuesto, cobertura y
    // descartes por categoría; el resumen lo cuenta en sencillo para que
    // «no se guardó ninguna» no parezca un fallo de la app
    let mut descartes: Vec<Descarte> = Vec::new();
    let min_trades_rejected = rechazos_min_trades.load(std::sync::atomic::Ordering::Relaxed);
    if min_trades_rejected > 0 {
        descartes.push(Descarte {
            categoria: format!("Pocas operaciones (< {})", bcfg.min_trades),
            cantidad: min_trades_rejected,
        });
    }
    for (idx, filter) in bcfg.filters.iter().enumerate() {
        let rejected = rechazos[idx].load(std::sync::atomic::Ordering::Relaxed);
        if rejected > 0 {
            let label = robust::METRICAS.iter()
                .find(|(key, _, _)| *key == filter.metric)
                .map(|(_, label, _)| *label)
                .unwrap_or(&filter.metric);
            descartes.push(Descarte {
                categoria: format!("Filtro {label} {} {}", filter.op, filter.value),
                cantidad: rejected,
            });
        }
    }
    if bcfg.por_robustez && robust_evaluated > robust_qualified {
        descartes.push(Descarte {
            categoria: "Robustez estricta".into(),
            cantidad: (robust_evaluated - robust_qualified) as u32,
        });
        for (categoria, cantidad) in &robust_groups {
            descartes.push(Descarte {
                categoria: format!("Robustez: {categoria}"),
                cantidad: *cantidad,
            });
        }
    }
    let diagnostico = BuildDiagnostic {
        semilla: bcfg.seed,
        cobertura_matriz: bcfg.cobertura_matriz,
        presupuesto: bcfg.n_iterations.max(200),
        tandas,
        candidatos_evaluados,
        pasaron_filtros,
        finalistas_robustez: robust_evaluated as u32,
        calificadas_robustez: robust_qualified as u32,
        guardadas: passed.len() as u32,
        celdas_matriz,
        descartes,
    };
    let mut summary = vec![format!(
        "Diagnóstico: semilla {}; se probaron {} candidatas en {} tandas (presupuesto {}), {} pasaron los filtros y {} quedaron guardadas.",
        diagnostico.semilla, candidatos_evaluados, tandas, diagnostico.presupuesto,
        pasaron_filtros, diagnostico.guardadas
    )];
    if diagnostico.guardadas == 0 && candidatos_evaluados > 0 {
        summary.push(
            "Que no se guarde ninguna no significa que la app falle: ninguna candidata superó todos los criterios. Abajo está qué bloqueó a cada grupo; puedes repetir la búsqueda con otra semilla o aflojar un filtro en Opciones avanzadas.".into()
        );
    }
    if bcfg.cobertura_matriz {
        summary.push(format!(
            "Cobertura equilibrada de la exploración: método de búsqueda elegido en compra {}, en venta {}; exploración libre en compra {}, en venta {}.",
            celdas_matriz[0], celdas_matriz[1], celdas_matriz[2], celdas_matriz[3]
        ));
    }
    summary.push(format!(
        "Evaluación base: {candidatos_evaluados} candidatos; {pasaron_filtros} superaron todos los filtros y el mínimo de operaciones."
    ));
    if candidatos_evaluados > 1 {
        summary.push(format!(
            "Aviso en sencillo: se probaron {candidatos_evaluados} estrategias para encontrar estas. Cuantas más se prueban, más fácil es que alguna parezca buena solo por suerte; por eso la validación OOS y el holdout final no se usan para buscar."
        ));
    }
    if candidatos_evaluados > 0 {
        summary.push(format!(
            "Mejores métricas observadas en entrenamiento: Profit factor {}, Recovery factor {}, máximo {} operaciones.",
            (mejor_profit_factor * 100.0).round() / 100.0,
            ((if mejor_recovery_factor.is_finite() { mejor_recovery_factor } else { 0.0 }) * 100.0).round() / 100.0,
            max_operaciones
        ));
    }
    if rechazos_min_trades.load(std::sync::atomic::Ordering::Relaxed) > 0
        || rechazos.iter().any(|count| count.load(std::sync::atomic::Ordering::Relaxed) > 0)
    {
        summary.push("Los descartes por criterio pueden solaparse; un candidato puede incumplir varios.".into());
    }
    if min_trades_rejected > 0 {
        summary.push(format!(
            "Mínimo de operaciones (< {}): {min_trades_rejected} candidatos descartados.",
            bcfg.min_trades
        ));
    }
    for (idx, filter) in bcfg.filters.iter().enumerate() {
        let rejected = rechazos[idx].load(std::sync::atomic::Ordering::Relaxed);
        if rejected > 0 {
            let label = robust::METRICAS.iter()
                .find(|(key, _, _)| *key == filter.metric)
                .map(|(_, label, _)| *label)
                .unwrap_or(&filter.metric);
            summary.push(format!(
                "Filtro {label} {} {}: {rejected} candidatos descartados.",
                filter.op, filter.value
            ));
        }
    }
    if bcfg.por_robustez {
        let message = if pasaron_filtros == 0 {
            "Robustez estricta: no se evaluaron finalistas porque ningún candidato superó los filtros base.".to_string()
        } else {
            robust_summary.unwrap_or_else(|| format!(
                "Robustez estricta: {robust_qualified} de {robust_evaluated} candidatos superaron todas las pruebas."
            ))
        };
        summary.push(message);
    }
    let result_count = passed.len() as u32;
    if reporter.cancelled() {
        summary.push(format!("Generación cancelada; quedaron {result_count} estrategias calificadas."));
    } else if result_count >= n_target {
        summary.push(format!("Objetivo alcanzado: {result_count}/{n_target} estrategias."));
    } else {
        summary.push(format!(
            "No se alcanzó el objetivo de {n_target} estrategias: solo {result_count} superaron todos los criterios con el presupuesto de búsqueda configurado."
        ));
    }

    BuildOutcome {
        strategies: passed,
        summary: summary.join("\n"),
        candidatos_evaluados,
        pasaron_filtros,
        diagnostico,
    }
}

/// mutación gaussiana determinística por seed (mismo seed → mismos params)
#[cfg(test)]
fn mutate(base: [f64; 3], strength: f64, seed: u64) -> [f64; 3] {
    let mut s = xorshift(seed);
    base.map(|v| {
        if v == 0.0 { return 0.0 }
        let noise = (rnd(&mut s) - 0.5) * 2.0 * strength * v.abs() + (rnd(&mut s) - 0.5) * strength;
        let n = v + noise;
        n.max(2.0).min(400.0)
    })
}

fn xorshift(mut x: u64) -> u64 {
    x ^= x << 13; x ^= x >> 7; x ^= x << 17; x
}
fn rnd(state: &mut u64) -> f64 {
    *state = xorshift(*state);
    (*state % 10_000) as f64 / 10_000.0
}

// ── tests del generador ───────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;
    use super::super::types::Metrics;

    /// Serie sintética con cruces (igual que la de backtest; aquí duplicada
    /// porque los mod test no se ven entre sí).
    fn serie(n: usize) -> Vec<Bar> {
        let t0 = 1_700_000_000i64;
        (0..n).map(|i| {
            let w = i as f64 / 24.0;
            let base = 1.1000 + i as f64 * 0.00002;
            let onda = (w * core::f64::consts::TAU).sin() * 0.0008;
            let o = base + onda;
            let c = base + (w * core::f64::consts::TAU + 0.35).sin() * 0.0008;
            Bar {
                time: t0 + (i as i64) * 60,
                open: o,
                high: o.max(c) + 0.0003,
                low: o.min(c) - 0.0003,
                close: c,
                volume: 100.0,
            }
        }).collect()
    }

    /// Reporter mudo para los tests.
    struct SilentReporter;

    impl BuildReporter for SilentReporter {
        fn report(&self, _l: &str, _m: &str, _p: u32, _t: u32, _g: f64) {}
        fn cancelled(&self) -> bool { false }
    }

    #[test]
    fn build_es_deterministico_mismo_config_mismo_resultado() {
        let bars = serie(800);
        let cfg = EngineCfg::default();
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 4;
        bcfg.n_iterations = 500;
        bcfg.template_id = 1;   // MaCross

        let r1 = build(&bars, &cfg, &bcfg, &SilentReporter);
        let r2 = build(&bars, &cfg, &bcfg, &SilentReporter);

        // mismo equilibrio de supervivientes y mismos params en el mismo orden
        assert_eq!(r1.strategies.len(), r2.strategies.len(), "mismo nº de pasadas");
        for (a, b) in r1.strategies.iter().zip(r2.strategies.iter()) {
            assert_eq!(a.rule, b.rule, "reglas idénticas");
            assert_eq!(a.result.metrics.profit_factor, b.result.metrics.profit_factor);
        }
    }

    #[test]
    fn h6_el_holdout_no_influye_en_busqueda_ni_ranking() {
        let bars = serie(1600);
        let mut alteradas = bars.clone();
        // Solo cambia el holdout final (último 20 %): ni la selección ni
        // el orden pueden enterarse.
        for bar in alteradas.iter_mut().skip(1280) {
            bar.open *= 1.05; bar.high *= 1.06; bar.low *= 1.04; bar.close *= 1.05;
        }
        let cfg = EngineCfg::default();
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 4;
        bcfg.n_iterations = 500;
        bcfg.template_id = 1;
        let a = build(&bars, &cfg, &bcfg, &SilentReporter);
        let b = build(&alteradas, &cfg, &bcfg, &SilentReporter);
        assert_eq!(a.candidatos_evaluados, b.candidatos_evaluados);
        assert_eq!(a.strategies.len(), b.strategies.len());
        for (x, y) in a.strategies.iter().zip(b.strategies.iter()) {
            assert_eq!(x.rule, y.rule);
            assert_eq!(x.robust.score, y.robust.score);
            assert_eq!(x.robust.calificado, y.robust.calificado);
        }
        assert!(a.summary.contains("se probaron"), "aviso de comparaciones múltiples");
    }

    #[test]
    fn build_respeta_los_filtros_por_cualquier_metrica() {
        let bars = serie(800);
        let cfg = EngineCfg::default();
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 10;
        bcfg.n_iterations = 600;
        bcfg.template_id = 1;
        bcfg.filters = vec![
            MetricFilter::new("profitFactor", ">=", 1.0),
            MetricFilter::new("maxDD", "<=", 20.0),
        ];

        let out = build(&bars, &cfg, &bcfg, &SilentReporter);
        for s in out.strategies.iter() {
            assert!(s.result.metrics.profit_factor >= 1.0);
            assert!(s.result.metrics.max_dd <= 20.0, "DD {} > 20", s.result.metrics.max_dd);
            assert!(s.result.metrics.n_trades >= bcfg.min_trades);
        }
        assert!(out.strategies.len() as u32 <= bcfg.n_target);
    }

    #[test]
    fn un_filtro_por_sharpe_tambien_se_respeta() {
        let bars = serie(800);
        let cfg = EngineCfg::default();
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 6;
        bcfg.n_iterations = 600;
        bcfg.template_id = 1;
        bcfg.filters = vec![MetricFilter::new("sharpe", ">=", 0.5)];

        let out = build(&bars, &cfg, &bcfg, &SilentReporter);
        for s in out.strategies.iter() {
            assert!(s.result.metrics.sharpe >= 0.5, "sharpe {}", s.result.metrics.sharpe);
        }
    }

    #[test]
    fn build_resume_el_objetivo_y_cuantos_candidatos_bloqueo_cada_filtro() {
        let bars = serie(800);
        let cfg = EngineCfg::default();
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 10;
        bcfg.n_iterations = 200;
        bcfg.template_id = 1;
        bcfg.min_trades = 10_000;
        bcfg.por_robustez = false;
        bcfg.filters = vec![
            MetricFilter::new("profitFactor", ">=", 1_000_000_000.0),
            MetricFilter::new("maxDD", "<=", -1.0),
        ];

        let outcome = build(&bars, &cfg, &bcfg, &SilentReporter);

        assert!(outcome.strategies.is_empty());
        assert!(outcome.summary.contains("Evaluación base:"));
        assert!(outcome.summary.contains("Mínimo de operaciones (< 10000)"));
        assert!(outcome.summary.contains("Filtro Profit factor >= 1000000000"));
        assert!(outcome.summary.contains("Filtro Drawdown máximo (%) <= -1"));
        assert!(outcome.summary.contains("pueden solaparse"));
        assert!(outcome.summary.contains("Mejores métricas observadas en entrenamiento:"));
        assert!(outcome.summary.contains("No se alcanzó el objetivo de 10 estrategias"));
    }

    #[test]
    fn la_busqueda_sigue_explorando_desde_las_mejores_candidatas_no_calificadas() {
        let elite = GenStrat {
            rule: Rule::from_template(Template::MaCross, [8.0, 22.0, 0.0], Direction::Long),
            name: "elite".into(),
            result: BacktestOutput {
                metrics: Metrics { profit_factor: 1.15, n_trades: 250, ..Default::default() },
                ..Default::default()
            },
            robust: Robustness::default(),
        };
        let bcfg = BuildConfig {
            min_trades: 300,
            filters: vec![MetricFilter::new("profitFactor", ">=", 1.2)],
            ..Default::default()
        };

        assert!(base_filter_rank(&elite, &bcfg).0 < 2);
        let (next, _celdas) = next_generation(0, &bcfg, &[], &[elite]);

        // el hijo impar muta desde la élite; los pares exploran reglas nuevas
        assert_eq!(next[1], mutate_rule(
            &Rule::from_template(Template::MaCross, [8.0, 22.0, 0.0], Direction::Long), 1));
        // la población explora venta y nunca pasa de 3 condiciones
        assert!(next.iter().any(|r| r.direction == Direction::Short));
        assert!(next.iter().all(|r| (1..=MAX_ENTRY_CONDITIONS).contains(&r.conditions.len())
            && r.validate().is_ok()));
    }

    #[test]
    fn las_elites_priorizan_candidatos_mas_cercanos_a_los_filtros() {
        let candidate = |profit_factor| GenStrat {
            rule: Rule::from_template(Template::MaCross, [10.0, 30.0, 0.0], Direction::Long),
            name: "candidate".into(),
            result: BacktestOutput {
                metrics: Metrics { profit_factor, n_trades: 300, ..Default::default() },
                ..Default::default()
            },
            robust: Robustness::default(),
        };
        let bcfg = BuildConfig {
            min_trades: 300,
            filters: vec![MetricFilter::new("profitFactor", ">=", 1.2)],
            ..Default::default()
        };
        let near = base_filter_rank(&candidate(1.1), &bcfg);
        let far = base_filter_rank(&candidate(0.5), &bcfg);

        assert!(near.0 == far.0);
        assert!(near.1 > far.1);
    }

    #[test]
    fn la_seleccion_no_premia_pf_absurdo_con_pocas_operaciones() {
        let candidata = |pf: f64, trades: u32, dd: f64| GenStrat {
            rule: Rule::from_template(Template::MaCross, [10.0, 30.0, 0.0], Direction::Long),
            name: "c".into(),
            result: BacktestOutput {
                metrics: Metrics {
                    profit_factor: pf, n_trades: trades, max_dd: dd,
                    net_profit: 100.0, ..Default::default()
                },
                ..Default::default()
            },
            robust: Robustness::default(),
        };
        // PF 999 con 21 operaciones (suerte) frente a PF 1,5 con 300.
        assert!(candidate_score(&candidata(1.5, 300, 10.0))
            > candidate_score(&candidata(999.0, 21, 10.0)));
        // Y a igualdad, menos drawdown gana.
        assert!(candidate_score(&candidata(1.5, 300, 5.0))
            > candidate_score(&candidata(1.5, 300, 25.0)));
    }

    #[test]
    fn por_robustez_las_estrategias_vienen_ordenadas_por_score() {
        let bars = serie(800);
        let cfg = EngineCfg::default();
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 8;
        bcfg.n_iterations = 1200;
        bcfg.template_id = 1;
        bcfg.filters = vec![MetricFilter::new("profitFactor", ">=", 0.9)];
        bcfg.por_robustez = true;

        let out = build(&bars, &cfg, &bcfg, &SilentReporter);
        // El modo estricto puede devolver cero: nunca debe incluir una candidata
        // que no haya superado cada criterio.
        for s in out.strategies.iter() {
            assert!(s.robust.calificado, "candidato no calificado: {}", s.name);
            assert!(s.robust.wfe <= 150.0 && s.robust.mc_survival >= 0.0);
            assert!(s.robust.mc_survival <= 100.0);
        }
        // y van ordenadas de mas a menos score
        for w in out.strategies.windows(2) {
            assert!(
                w[0].robust.score >= w[1].robust.score,
                "orden roto: {} vs {}",
                w[0].robust.score,
                w[1].robust.score
            );
        }
        // todas llevan el score avanzado (SPP + perfil).
        for s in out.strategies.iter() {
            assert!(s.robust.avanzado, "falta el score avanzado en {}", s.name);
        }
    }

    #[test]
    fn sin_robustez_se_ordena_por_profit_factor() {
        let bars = serie(800);
        let cfg = EngineCfg::default();
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 8;
        bcfg.n_iterations = 1200;
        bcfg.template_id = 1;
        bcfg.filters = vec![MetricFilter::new("profitFactor", ">=", 0.9)];
        bcfg.por_robustez = false;

        let out = build(&bars, &cfg, &bcfg, &SilentReporter);
        for w in out.strategies.windows(2) {
            assert!(
                w[0].result.metrics.profit_factor >= w[1].result.metrics.profit_factor,
                "orden por PF roto"
            );
        }
    }

    #[test]
    fn el_generador_nunca_produce_mas_de_3_ni_0_condiciones() {
        // población amplia: reglas aleatorias y mutaciones encadenadas
        for seed in 0..500u64 {
            let dir = direction_seed(seed as usize);
            let plantilla = [None, Some(Template::MaCross),
                Some(Template::RsiReversion), Some(Template::AtrBreakout)][seed as usize % 4];
            let mut rule = random_rule(dir, seed + 1, plantilla);
            for paso in 0..10u64 {
                assert!((1..=MAX_ENTRY_CONDITIONS).contains(&rule.conditions.len()),
                    "seed {seed} paso {paso}: {} condiciones", rule.conditions.len());
                rule.validate().unwrap();
                rule = mutate_rule(&rule, seed * 31 + paso);
            }
        }
        // y lo que sale de una búsqueda completa también cumple
        let bars = serie(800);
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 6;
        bcfg.n_iterations = 600;
        bcfg.template_id = 0;
        bcfg.por_robustez = false;
        bcfg.filters = vec![MetricFilter::new("profitFactor", ">=", 0.5)];
        bcfg.min_trades = 1;
        let out = build(&bars, &EngineCfg::default(), &bcfg, &SilentReporter);
        for s in &out.strategies {
            assert!((1..=MAX_ENTRY_CONDITIONS).contains(&s.rule.conditions.len()));
            s.rule.validate().unwrap();
            assert!(s.name.contains(s.rule.direction.label_es()), "nombre: {}", s.name);
        }
    }

    #[test]
    fn r36_la_matriz_reparte_metodo_y_direccion_por_igual() {
        // población inicial: 6 por celda, método elegido también en venta
        let bcfg = BuildConfig::default();
        let (reglas, celdas) = poblacion_inicial(&bcfg);
        assert_eq!(celdas, [6, 6, 6, 6]);
        assert_eq!(reglas.iter().filter(|r| r.direction == Direction::Long).count(), 12);
        assert_eq!(reglas.iter().filter(|r| r.direction == Direction::Short).count(), 12);
        // exploración de la siguiente generación: 3 por celda
        let elite = GenStrat {
            rule: Rule::from_template(Template::MaCross, [8.0, 22.0, 0.0], Direction::Long),
            name: "elite".into(),
            result: BacktestOutput::default(),
            robust: Robustness::default(),
        };
        let (_next, celdas) = next_generation(0, &bcfg, &[], &[elite]);
        assert_eq!(celdas, [3, 3, 3, 3]);
        // sin matriz se reproduce la asignación histórica correlacionada
        let historica = BuildConfig { cobertura_matriz: false, ..BuildConfig::default() };
        let (_reglas, celdas) = poblacion_inicial(&historica);
        assert_eq!(celdas, [12, 0, 0, 12]);
    }

    #[test]
    fn r36_matriz_metodo_direccion_timeframe_sin_ramas_por_par() {
        // R3.6: el mismo motor para los 3 métodos × compra/venta × los 7
        // timeframes de la interfaz y dos especificaciones de símbolo
        // (pip de 4 y de 2 decimales): cambiar de par/TF no toca código
        let metodos = [Template::MaCross, Template::RsiReversion, Template::AtrBreakout];
        let minutos = [1i64, 5, 15, 30, 60, 240, 1440];
        let mut casos = 0;
        for metodo in metodos {
            for dir in [Direction::Long, Direction::Short] {
                for paso in minutos {
                    let mut bars = serie(600);
                    for (i, b) in bars.iter_mut().enumerate() {
                        b.time = 1_700_000_000 + i as i64 * paso * 60;
                    }
                    for pip_size in [0.0001, 0.01] {
                        let cfg = EngineCfg { pip_size, tick_size: pip_size / 10.0, ..Default::default() };
                        let rule = Rule::from_template(metodo, metodo.default_params(), dir);
                        assert!((1..=MAX_ENTRY_CONDITIONS).contains(&rule.conditions.len()));
                        let out = backtest::run_rule(&bars, &rule, &cfg).unwrap();
                        assert!(out.metrics.net_profit.is_finite());
                        assert!(out.trades.iter().all(|t| t.direction == dir));
                        casos += 1;
                    }
                }
            }
        }
        assert_eq!(casos, 3 * 2 * 7 * 2);
    }

    #[test]
    fn r38_misma_semilla_mismas_candidatas_y_otra_semilla_otras() {
        let bcfg = BuildConfig::default();
        let (a, _) = poblacion_inicial(&bcfg);
        let (b, _) = poblacion_inicial(&bcfg);
        assert_eq!(a, b, "misma semilla, misma población");
        let otra = BuildConfig { seed: 7, ..BuildConfig::default() };
        let (c, _) = poblacion_inicial(&otra);
        assert_ne!(a, c, "otra semilla explora otras candidatas");
        // y la búsqueda completa se reproduce con la semilla visible
        let bars = serie(800);
        let mut cfg_busqueda = BuildConfig {
            n_target: 4, n_iterations: 240, seed: 42, ..BuildConfig::default()
        };
        cfg_busqueda.filters = vec![MetricFilter::new("profitFactor", ">=", 0.5)];
        cfg_busqueda.min_trades = 1;
        cfg_busqueda.por_robustez = false;
        let r1 = build(&bars, &EngineCfg::default(), &cfg_busqueda, &SilentReporter);
        let r2 = build(&bars, &EngineCfg::default(), &cfg_busqueda, &SilentReporter);
        assert_eq!(r1.diagnostico, r2.diagnostico);
        assert_eq!(r1.diagnostico.semilla, 42);
        assert_eq!(
            r1.strategies.iter().map(|s| &s.rule).collect::<Vec<_>>(),
            r2.strategies.iter().map(|s| &s.rule).collect::<Vec<_>>(),
        );
        assert!(r1.summary.contains("Diagnóstico: semilla 42"));
    }

    #[test]
    fn r38_el_presupuesto_manda_y_el_diagnostico_cuadra() {
        // filtros imposibles: se agota el presupuesto exacto, sin pasarse
        let bars = serie(800);
        let bcfg = BuildConfig {
            n_target: 10,
            n_iterations: 200,
            min_trades: 10_000,
            por_robustez: false,
            filters: vec![MetricFilter::new("profitFactor", ">=", 1_000_000_000.0)],
            ..BuildConfig::default()
        };
        let out = build(&bars, &EngineCfg::default(), &bcfg, &SilentReporter);
        let d = &out.diagnostico;
        assert_eq!(d.presupuesto, 200);
        assert_eq!(d.candidatos_evaluados, 200, "total evaluado = presupuesto");
        assert_eq!(d.pasaron_filtros, 0);
        assert_eq!(d.guardadas, 0);
        assert!(d.tandas >= 8);
        // descartes por categoría con recuento completo
        assert!(d.descartes.iter().any(|x| x.categoria.starts_with("Pocas operaciones")
            && x.cantidad == 200));
        assert!(d.descartes.iter().any(|x| x.categoria.contains("Profit factor")
            && x.cantidad == 200));
        // cobertura equilibrada también en el diagnóstico
        assert_eq!(d.celdas_matriz[0], d.celdas_matriz[1]);
        assert_eq!(d.celdas_matriz[2], d.celdas_matriz[3]);
        // cero guardadas se explica en sencillo, no parece un fallo
        assert!(out.summary.contains("no significa que la app falle"));
        assert!(out.summary.contains("Cobertura equilibrada"));
    }

    #[test]
    fn r39_atr_compartido_da_resultados_identicos() {
        // la optimización de escalado no puede cambiar ni un céntimo
        let bars = serie(2000);
        let atr = super::super::indicators::atr(&bars, 14);
        let bcfg = BuildConfig::default();
        let (reglas, _) = poblacion_inicial(&bcfg);
        for rule in &reglas {
            let a = backtest::run_rule(&bars, rule, &EngineCfg::default()).unwrap();
            let b = backtest::run_rule_with_atr(&bars, rule, &EngineCfg::default(), &atr).unwrap();
            assert_eq!(a.metrics.net_profit, b.metrics.net_profit);
            assert_eq!(a.metrics.profit_factor, b.metrics.profit_factor);
            assert_eq!(a.trades.len(), b.trades.len());
            for (x, y) in a.trades.iter().zip(b.trades.iter()) {
                assert_eq!(x.profit, y.profit);
                assert_eq!(x.open_price, y.open_price);
                assert_eq!(x.close_price, y.close_price);
            }
        }
    }

    /// Benchmark reproducible de escalado (R3.9), fuera de la suite normal:
    /// `cargo test --release benchmark_escalado -- --ignored --nocapture`.
    /// Datos sintéticos; mide generación al crecer velas y presupuesto y
    /// una corrida con robustez estricta sobre 43.000 velas (referencia
    /// R0.5). No sustituye la medición en Windows de Jesús.
    #[test]
    #[ignore]
    fn benchmark_escalado_r39() {
        use std::time::Instant;
        for n_bars in [5_000usize, 20_000, 43_000] {
            for presupuesto in [480u32, 1920] {
                let bars = serie(n_bars);
                let bcfg = BuildConfig {
                    n_target: 2000,
                    n_iterations: presupuesto,
                    min_trades: 10_000,
                    por_robustez: false,
                    filters: vec![MetricFilter::new("profitFactor", ">=", 1_000_000_000.0)],
                    ..BuildConfig::default()
                };
                let t = Instant::now();
                let out = build(&bars, &EngineCfg::default(), &bcfg, &SilentReporter);
                let ms = t.elapsed().as_millis();
                println!(
                    "R3.9 velas={n_bars} presupuesto={presupuesto} evaluadas={} tiempo={ms}ms candidatas/s={:.0}",
                    out.candidatos_evaluados,
                    out.candidatos_evaluados as f64 / (ms.max(1) as f64 / 1000.0),
                );
                assert_eq!(out.candidatos_evaluados, presupuesto);
            }
        }
        // robustez estricta sobre la referencia de 43.000 velas
        let bars = serie(43_000);
        let bcfg = BuildConfig {
            n_target: 10,
            n_iterations: 480,
            min_trades: 1,
            por_robustez: true,
            filters: vec![MetricFilter::new("profitFactor", ">=", 0.5)],
            ..BuildConfig::default()
        };
        let t = Instant::now();
        let out = build(&bars, &EngineCfg::default(), &bcfg, &SilentReporter);
        println!(
            "R3.9 robustez estricta velas=43000 evaluadas={} guardadas={} tiempo={}ms",
            out.candidatos_evaluados, out.strategies.len(), t.elapsed().as_millis(),
        );
    }

    #[test]
    fn mutate_mismo_seed_mismos_params() {
        let base = [14.0, 45.0, 2.0];
        assert_eq!(mutate(base, 0.2, 42), mutate(base, 0.2, 42));
        assert_ne!(mutate(base, 0.2, 42), mutate(base, 0.2, 43));
    }
    #[test]
    fn diagnostico_agrupa_fallos_por_criterio_sin_detalle_por_parametro() {
        // Como el informe real del 2026-12-28: cientos de líneas por
        // parámetro deben quedar en un puñado de categorías con conteos.
        let candidata = |fallos: &[&str]| fallos.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        let fallos = vec![
            candidata(&[
                "Perfil fuera de meseta: p1 · MACD 13/33/12 · parámetro 1 (puntual)",
                "Perfil fuera de meseta: p2 · MACD 13/33/12 · parámetro 2 (puntual)",
                "SPP: perturbación de parámetros fail (impacto 52.9 %)",
                "validación OOS no rentable (beneficio -593.72, PF 0.80)",
                "WFE inferior al 50 %",
            ]),
            candidata(&[
                "Perfil fuera de meseta: p1 · RSI 13 (34/57) · parámetro 1 (puntual)",
                "SPP: perturbación de parámetros warn (impacto 24.1 %)",
                "sin evidencia suficiente: 19 de 30 operaciones en validación OOS",
                "Monte Carlo: drawdown",
            ]),
            candidata(&[
                "Perfil fuera de meseta: p4 · Stop loss (×ATR) (unimodal)",
                "Monte Carlo: drawdown",
                "Monte Carlo: shuffle",
            ]),
        ];
        let grupos = agrupar_fallos(fallos.iter().map(|f| f.as_slice()));
        // 11 fallos detallados -> 8 categorías; la primera candidata cuenta
        // una sola vez en pico puntual aunque falle en dos parámetros
        assert_eq!(grupos.len(), 8, "{grupos:?}");
        let conteo = |nombre: &str| grupos.iter()
            .find(|(c, _)| c.contains(nombre)).map(|(_, n)| *n);
        assert_eq!(conteo("pico puntual"), Some(2));
        assert_eq!(conteo("SPP"), Some(2));
        assert_eq!(conteo("Monte Carlo: drawdown"), Some(2));
        assert_eq!(conteo("Monte Carlo: shuffle"), Some(1));
        assert_eq!(conteo("No rentable en validación"), Some(1));
        assert_eq!(conteo("sin evidencia"), Some(1));
        assert!(grupos.iter().all(|(c, _)| !c.contains("MACD") && !c.contains('%')));
    }
}
