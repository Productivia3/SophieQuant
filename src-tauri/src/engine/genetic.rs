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
    // menos overfitting (D5)
    (passed, proximity, metrics.profit_factor,
     -(candidate.rule.conditions.len() as f64))
}

/// La población inicial explora compra y venta por igual (mitad y mitad).
fn direction_seed(i: usize) -> Direction {
    if i % 2 == 0 { Direction::Long } else { Direction::Short }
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
    template_id: i64,
    passed: &[GenStrat],
    elites: &[GenStrat],
) -> Vec<Rule> {
    let plantilla = if template_id > 0 { Template::from_id(template_id) } else { None };
    (0..24)
        .map(|i| {
            let seed = generation as u64 * 97 + i as u64;
            if !passed.is_empty() && i % 2 == 1 {
                mutate_rule(&passed[i % passed.len()].rule, seed)
            } else if passed.is_empty() && !elites.is_empty() && i % 2 == 1 {
                mutate_rule(&elites[(generation + i) % elites.len()].rule, seed)
            } else {
                // exploración amplia: reglas nuevas del catálogo completo;
                // la plantilla elegida orienta como primera condición en
                // la mitad de las semillas
                let semilla = if i % 2 == 0 { plantilla } else { None };
                random_rule(direction_seed(i), seed.wrapping_add(1000), semilla)
            }
        })
        .collect()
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
            };
        }
        &bars[..cut]
    } else {
        bars
    };

    // población inicial: reglas del catálogo completo, mitad compra y
    // mitad venta; la plantilla elegida orienta la mitad de las semillas
    let plantilla = if bcfg.template_id > 0 { Template::from_id(bcfg.template_id) } else { None };
    let seeds: Vec<Rule> = (0..24)
        .map(|i| {
            let semilla = if i % 2 == 0 { plantilla } else { None };
            random_rule(direction_seed(i), 1000 + i as u64, semilla)
        })
        .collect();

    let mut current_gen: Vec<Rule> = seeds;

    // contador de rechazos por filtro: al final se dice cual esta bloqueando
    let rechazos: Vec<std::sync::atomic::AtomicU32> =
        (0..bcfg.filters.len().max(1)).map(|_| std::sync::atomic::AtomicU32::new(0)).collect();
    let rechazos_min_trades = std::sync::atomic::AtomicU32::new(0);
    let mut candidatos_evaluados = 0u32;
    let mut pasaron_filtros = 0u32;
    let mut elites: Vec<GenStrat> = Vec::new();
    let mut mejor_profit_factor = 0.0f64;
    let mut mejor_recovery_factor = f64::NEG_INFINITY;
    let mut max_operaciones = 0u32;

    for gen in 0.. {
        if passed.len() >= n_target as usize || iterations_left <= 0 || reporter.cancelled() { break }
        // pausa: esperar sin gastar CPU hasta reanudar o cancelar
        while reporter.paused() && !reporter.cancelled() {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }

        let evaluated: Vec<GenStrat> = current_gen
            .par_iter()
            .map(|rule| {
                let r = backtest::run_rule(search_bars, rule, cfg).unwrap_or_default();
                let filter_results = robust::filter_report(&r.metrics, &bcfg.filters);
                for (idx, result) in filter_results.iter().enumerate() {
                    if result["ok"] == false {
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
        passed.extend(batch.into_iter()
            .take(n_target as usize - passed.len().min(n_target as usize)));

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
        current_gen = next_generation(gen as usize, bcfg.template_id, &passed, &elites);
    }

    // ── seleccion ──────────────────────────────────────────────────────
    // Con el modo estricto solo se conservan candidatos que pasan todas las
    // validaciones; el score ordena los que ya han quedado calificados.
    let mut robust_evaluated = 0usize;
    let mut robust_qualified = 0usize;
    let mut robust_summary = None;
    if bcfg.por_robustez && !passed.is_empty() {
        let evaluated = passed.len();
        robust_evaluated = evaluated;
        reporter.report(
            "info",
            &format!("evaluando robustez estricta de {evaluated} candidatos..."),
            0,
            bcfg.n_target,
            0.95,
        );
        passed = passed
            .into_par_iter()
            .map(|mut s| {
                s.robust = robust::full_rule(bars, &s.rule, cfg);
                if !bcfg.monte_carlo {
                    s.robust.fallos.push("Monte Carlo integrado desactivado".into());
                    s.robust.calificado = false;
                }
                if s.robust.calificado {
                    s.result = backtest::run_rule(bars, &s.rule, cfg).unwrap_or_default();
                }
                s
            })
            .collect();
        let qualified = passed.iter().filter(|s| s.robust.calificado).count();
        let mut robust_failures = std::collections::BTreeMap::<String, u32>::new();
        for candidate in &passed {
            for failure in &candidate.robust.fallos {
                *robust_failures.entry(failure.clone()).or_default() += 1;
            }
        }
        let detail = robust_failures.iter()
            .map(|(reason, count)| format!("{reason}: {count}"))
            .collect::<Vec<_>>()
            .join("; ");
        passed.retain(|s| s.robust.calificado);
        if qualified < evaluated {
            reporter.report(
                "warn",
                &format!("robustez estricta: {qualified}/{evaluated} candidatos calificados; fallos por criterio (pueden solaparse): {detail}"),
                qualified as u32, bcfg.n_target, 1.0,
            );
        }
        robust_qualified = qualified;
        robust_summary = Some(format!(
            "Robustez estricta: {qualified} de {evaluated} candidatos superaron todas las pruebas.{}",
            if detail.is_empty() { String::new() } else { format!(" Fallos por criterio (pueden solaparse): {detail}.") }
        ));
        passed.sort_by(|a, b| {
            b.robust.score.partial_cmp(&a.robust.score).unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.rule.conditions.len().cmp(&b.rule.conditions.len()))
        });
    } else {
        // orden: mejor PF primero
        passed.sort_by(|a, b| b.result.metrics.profit_factor
            .partial_cmp(&a.result.metrics.profit_factor).unwrap_or(std::cmp::Ordering::Equal));
    }
    let mut summary = vec![format!(
        "Evaluación base: {candidatos_evaluados} candidatos; {pasaron_filtros} superaron todos los filtros y el mínimo de operaciones."
    )];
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
    let min_trades_rejected = rechazos_min_trades.load(std::sync::atomic::Ordering::Relaxed);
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
    }
}

/// mutación gaussiana determinística por seed (mismo seed → mismos params)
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
        let next = next_generation(0, 1, &[], &[elite]);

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
    fn mutate_mismo_seed_mismos_params() {
        let base = [14.0, 45.0, 2.0];
        assert_eq!(mutate(base, 0.2, 42), mutate(base, 0.2, 42));
        assert_ne!(mutate(base, 0.2, 42), mutate(base, 0.2, 43));
    }
}
