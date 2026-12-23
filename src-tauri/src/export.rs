//! export — generador de código fuente para MetaTrader 5.
//! Expert Advisors en compra o en venta con la regla común de H5: dirección
//! + 1..=3 condiciones de entrada del catálogo + SL/TP/trailing. La misma
//! semántica que el motor: se entra cuando todas las condiciones están
//! activas y alguna da su evento en la vela cerrada; se sale por señal
//! cuando alguna da su evento de salida. MT4 quedó retirado por D4.
//! Escrito desde cero, con handles e indicadores MQL5 de verdad.

use crate::engine::rule::{Condition, Pattern, Rule};
use crate::engine::rules::Template;
use crate::engine::types::{Direction, EngineCfg};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Platform { Mql5 }

impl Platform {
    /// Acepta mql5 y su alias mt5 en cualquier capitalización. MT4/MQL4 se
    /// rechaza: quedó retirado por D4 y no debe volver por la puerta de atrás.
    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "mql5" | "mt5" => Some(Platform::Mql5),
            _ => None,
        }
    }

    /// Nombre canónico que se guarda en la tabla de exportaciones.
    pub fn as_str(&self) -> &'static str {
        match self { Platform::Mql5 => "mql5" }
    }

    /// Extensión del fichero del EA en MetaEditor.
    pub fn extension(&self) -> &'static str {
        match self { Platform::Mql5 => "mq5" }
    }
}

/// Qué ha asumido este export y qué hay que comprobar en MetaTrader.
pub fn verification_rule(rule: &Rule, cfg: &EngineCfg) -> serde_json::Value {
    let dir = rule.direction;
    let supuestos = vec![
        "Las señales se calculan con velas cerradas y se ejecutan al abrir la vela siguiente, como en el backtest sobre ticks.".to_string(),
        format!(
            "El backtest aplico {} pips de spread, {} de slippage y {} por lote de comision; el broker puede aplicar otros.",
            cfg.spread, cfg.slippage, cfg.commission_per_lot
        ),
        format!(
            "El tamano de posicion fue fijo ({} lotes) y el balance inicial {} USD: no hay gestion de capital dinamica.",
            cfg.fixed_lots, cfg.initial_balance
        ),
        format!(
            "La estrategia opera en {}: {}.",
            dir.label_es().to_lowercase(),
            match dir {
                Direction::Long => "compra esperando que el precio suba; stop debajo de la entrada y objetivo encima",
                Direction::Short => "vende esperando que el precio baje; stop encima de la entrada y objetivo debajo",
            }
        ),
        format!(
            "Condiciones de entrada: {} de 3 ({}). Stop, objetivo y trailing no cuentan en ese máximo.",
            rule.conditions.len(),
            rule.conditions.iter().map(|c| c.label_es()).collect::<Vec<_>>().join(" + ")
        ),
        "No se aplicaron horarios ni filtros de sesion: la regla actua en todas las barras.".to_string(),
        "El diagnostico de intervalos no conoce las sesiones del simbolo; compara el historico con el calendario de negociacion antes de concluir que faltan barras.".to_string(),
    ];
    let checklist = vec![
        "Carga el EA en MT5 con los valores por defecto que trae el archivo (no los cambies todavia).".to_string(),
        "Usa el MISMO simbolo y la MISMA temporalidad que en el backtest.".to_string(),
        "Comprueba el spread real del broker ahora y comparalo con el supuesto: si difiere mucho, el resultado cambiara.".to_string(),
        "Comprueba si tu broker cobra comision por lote: si la cobra, ajustala en el input del EA antes de comparar.".to_string(),
        "Cuenta las operaciones: deben ser similares a las del backtest. Si difieren mucho, la logica no esta bien portada.".to_string(),
        "Mira el informe del tester de MT5 (informe de operaciones) y compara el equity linea a linea con el del backtest.".to_string(),
        "Las barras ausentes durante horas de negociacion pueden afectar las senales; los intervalos estimados tambien pueden corresponder a cierres normales del mercado.".to_string(),
        "Recuerda: el backtest es de posicion fija y una posicion cada vez. Si en el EA anades gestion de capital o varias posiciones, los numeros dejan de ser comparables.".to_string(),
    ];
    serde_json::json!({
        "regla": rule.summary_name(),
        "direccion": dir.as_str(),
        "condiciones": rule.conditions.iter().map(|c| c.label_es()).collect::<Vec<_>>(),
        "nCondiciones": rule.conditions.len(),
        "maxCondiciones": 3,
        "salida": {
            "slAtr": rule.exit.sl_atr_mult,
            "tpAtr": rule.exit.tp_atr_mult,
            "trailingAtr": rule.exit.trailing_atr_mult,
        },
        "supuestos": supuestos,
        "checklist": checklist,
        "plataforma": "MetaTrader 5",
        "documento": "replica/export-verificacion.md",
    })
}

/// Compatibilidad: verificación de una plantilla histórica.
pub fn verification(tmpl: Template, p: [f64; 3], cfg: &EngineCfg, dir: Direction) -> serde_json::Value {
    let mut rule = Rule::from_template(tmpl, p, dir);
    rule.exit.sl_atr_mult = cfg.sl_atr_mult;
    rule.exit.tp_atr_mult = cfg.tp_atr_mult;
    rule.exit.trailing_atr_mult = cfg.trailing_atr_mult;
    let mut v = verification_rule(&rule, cfg);
    // parámetros con nombre, como antes de H5
    let mut params = serde_json::Map::new();
    for (i, name) in tmpl.param_names().iter().enumerate() {
        if *name != "-" {
            params.insert((*name).to_string(), serde_json::json!(p[i]));
        }
    }
    v["parametros"] = serde_json::Value::Object(params);
    v
}

/// Genera el EA de una regla común. Una regla inválida (más de 3
/// condiciones, patrón incompatible, parámetros fuera de rango) se rechaza
/// con el mismo error que en generador y editor: nada de aproximaciones.
pub fn strategy_code_rule(platform: Platform, name: &str, rule: &Rule) -> Result<String, String> {
    rule.validate()?;
    match platform {
        Platform::Mql5 => Ok(mql5(name, rule)),
    }
}

/// Compatibilidad: EA de una plantilla histórica.
pub fn strategy_code(platform: Platform, name: &str, tmpl: Template, p: [f64; 3], dir: Direction) -> String {
    let rule = Rule::from_template(tmpl, p, dir);
    strategy_code_rule(platform, name, &rule)
        .unwrap_or_else(|e| format!("// No se pudo exportar: {e}\n"))
}

fn trim_num(v: f64) -> String {
    let s = format!("{v}");
    if s.contains('.') { s } else { s + ".0" }
}

// ── MT5 ───────────────────────────────────────────────────────────────

fn mql5(name: &str, rule: &Rule) -> String {
    let dir = rule.direction;
    let mut inputs = String::new();
    let mut handles = String::new();
    let mut init = String::new();
    let mut logica = String::new();
    let mut activas: Vec<String> = Vec::new();
    let mut entradas: Vec<String> = Vec::new();
    let mut salidas: Vec<String> = Vec::new();
    let mut patrones: Vec<Pattern> = Vec::new();

    for (i, cond) in rule.conditions.iter().enumerate() {
        for (j, v) in cond.numeric_params().iter().enumerate() {
            inputs.push_str(&format!(
                "input double InpC{}P{} = {}; // {}\n",
                i + 1, j + 1, trim_num(*v), cond.label_es()
            ));
        }
        let (h, ini, log) = condition_mql5(i, cond, dir);
        handles.push_str(&h);
        init.push_str(&ini);
        logica.push_str(&log);
        activas.push(format!("activa{}", i + 1));
        entradas.push(format!("entrada{}", i + 1));
        salidas.push(format!("salida{}", i + 1));
        if let Condition::Pattern { pattern } = cond {
            if !patrones.contains(pattern) { patrones.push(*pattern); }
            if let Some(opp) = pattern.opposite() {
                if !patrones.contains(&opp) { patrones.push(opp); }
            }
        }
    }
    let funciones_patrones: String = patrones.iter()
        .map(|p| pattern_mql5(*p))
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        r#"//+------------------------------------------------------------------+
//| {name} — Expert Advisor generated by SophieQuant (MQL5)   |
//| Regla: {regla}
//| Condiciones de entrada: {n} de 3. Direccion: {direccion}.        |
//| Stop/objetivo/trailing en ATR; no cuentan como condiciones.      |
//+------------------------------------------------------------------+
#property version   "1.00"
#property strict

#include <Trade\Trade.mqh>

input double InpLots     = 0.10;
input double InpSlAtr    = {sl};
input double InpTpAtr    = {tp};
input double InpTrailAtr = {trail}; // 0 = trailing desactivado
{inputs}
CTrade trade;
int hAtr = INVALID_HANDLE;
{handles}
datetime ultimaVela = 0;

double Valor(int handle, int buffer, int shift)
{{
   double v[];
   if (handle == INVALID_HANDLE || CopyBuffer(handle, buffer, shift, 1, v) < 1)
      return EMPTY_VALUE;
   return v[0];
}}

int OnInit()
{{
   hAtr = iATR(_Symbol, PERIOD_CURRENT, 14);
{init}   if (hAtr == INVALID_HANDLE) return INIT_FAILED;
   return INIT_SUCCEEDED;
}}
void OnDeinit(const int reason) {{}}

void OnTick()
{{
   if (iBars(_Symbol, PERIOD_CURRENT) < 450) return;
   double atrCur = Valor(hAtr, 0, 1);
   if (atrCur == EMPTY_VALUE || atrCur <= 0.0) return;
   double sl = InpSlAtr * atrCur;
   double tp = (InpTpAtr > 0.0) ? InpTpAtr * atrCur : 0.0;

{logica}
   bool enter = ({activas}) && ({entradas});
   bool exitL = ({salidas});

   // señales solo una vez por vela, con la vela anterior ya cerrada
   datetime velaActual = iTime(_Symbol, PERIOD_CURRENT, 0);
   bool nuevaVela = (velaActual != ultimaVela);
   if (nuevaVela) ultimaVela = velaActual;
   bool inPos = PositionSelect(_Symbol);

{execution}
{funciones_patrones}
"#,
        regla = rule.summary_name(),
        n = rule.conditions.len(),
        direccion = dir.label_es(),
        sl = trim_num(rule.exit.sl_atr_mult),
        tp = trim_num(rule.exit.tp_atr_mult),
        trail = trim_num(rule.exit.trailing_atr_mult),
        activas = activas.join(" && "),
        entradas = entradas.join(" || "),
        salidas = salidas.join(" || "),
        execution = mql5_execution(dir),
    )
}

/// Código de una condición: handles, inicialización y las tres booleanas
/// activa/entrada/salida en el sentido de la estrategia.
fn condition_mql5(i: usize, cond: &Condition, dir: Direction) -> (String, String, String) {
    let n = i + 1;
    let p = |j: usize| format!("InpC{n}P{}", j + 1);
    // expresiones en orientación compra; la venta es el espejo
    let (handles, init, logica_larga) = match cond {
        Condition::MaCross { .. } => (
            format!("int hC{n}a = INVALID_HANDLE;\nint hC{n}b = INVALID_HANDLE;\n"),
            format!(
                "   hC{n}a = iMA(_Symbol, PERIOD_CURRENT, (int){}, 0, MODE_EMA, PRICE_CLOSE);\n\
                 \x20  hC{n}b = iMA(_Symbol, PERIOD_CURRENT, (int){}, 0, MODE_SMA, PRICE_CLOSE);\n\
                 \x20  if (hC{n}a == INVALID_HANDLE || hC{n}b == INVALID_HANDLE) return INIT_FAILED;\n",
                p(0), p(1)
            ),
            format!(
                "   double c{n}f1 = Valor(hC{n}a, 0, 1); double c{n}f2 = Valor(hC{n}a, 0, 2);\n\
                 \x20  double c{n}s1 = Valor(hC{n}b, 0, 1); double c{n}s2 = Valor(hC{n}b, 0, 2);\n\
                 \x20  bool activaL{n} = (c{n}f1 != EMPTY_VALUE && c{n}s1 != EMPTY_VALUE && c{n}f1 > c{n}s1);\n\
                 \x20  bool activaS{n} = (c{n}f1 != EMPTY_VALUE && c{n}s1 != EMPTY_VALUE && c{n}f1 < c{n}s1);\n\
                 \x20  bool entradaL{n} = (c{n}f2 <= c{n}s2 && c{n}f1 > c{n}s1);\n\
                 \x20  bool salidaL{n} = (c{n}f2 >= c{n}s2 && c{n}f1 < c{n}s1);\n"
            ),
        ),
        Condition::PriceVsEma { .. } | Condition::PriceVsSma { .. } => {
            let modo = if matches!(cond, Condition::PriceVsEma { .. }) { "MODE_EMA" } else { "MODE_SMA" };
            (
                format!("int hC{n}a = INVALID_HANDLE;\n"),
                format!(
                    "   hC{n}a = iMA(_Symbol, PERIOD_CURRENT, (int){}, 0, {modo}, PRICE_CLOSE);\n\
                     \x20  if (hC{n}a == INVALID_HANDLE) return INIT_FAILED;\n",
                    p(0)
                ),
                format!(
                    "   double c{n}m1 = Valor(hC{n}a, 0, 1); double c{n}m2 = Valor(hC{n}a, 0, 2);\n\
                     \x20  double c{n}c1 = iClose(_Symbol, PERIOD_CURRENT, 1);\n\
                     \x20  double c{n}c2 = iClose(_Symbol, PERIOD_CURRENT, 2);\n\
                     \x20  bool activaL{n} = (c{n}m1 != EMPTY_VALUE && c{n}c1 > c{n}m1);\n\
                     \x20  bool activaS{n} = (c{n}m1 != EMPTY_VALUE && c{n}c1 < c{n}m1);\n\
                     \x20  bool entradaL{n} = (c{n}c2 <= c{n}m2 && c{n}c1 > c{n}m1);\n\
                     \x20  bool salidaL{n} = (c{n}c2 >= c{n}m2 && c{n}c1 < c{n}m1);\n"
                ),
            )
        }
        Condition::RsiReversion { .. } => (
            format!("int hC{n}a = INVALID_HANDLE;\n"),
            format!(
                "   hC{n}a = iRSI(_Symbol, PERIOD_CURRENT, (int){}, PRICE_CLOSE);\n\
                 \x20  if (hC{n}a == INVALID_HANDLE) return INIT_FAILED;\n",
                p(0)
            ),
            format!(
                "   double c{n}r1 = Valor(hC{n}a, 0, 1); double c{n}r2 = Valor(hC{n}a, 0, 2);\n\
                 \x20  bool activaL{n} = (c{n}r1 != EMPTY_VALUE && c{n}r1 < {});\n\
                 \x20  bool activaS{n} = (c{n}r1 != EMPTY_VALUE && c{n}r1 > {});\n\
                 \x20  bool entradaL{n} = (c{n}r2 >= {lo} && c{n}r1 < {lo});\n\
                 \x20  bool salidaL{n} = (c{n}r2 <= {hi} && c{n}r1 > {hi});\n",
                p(1), p(2), lo = p(1), hi = p(2)
            ),
        ),
        Condition::MacdCross { .. } => (
            format!("int hC{n}a = INVALID_HANDLE;\n"),
            format!(
                "   hC{n}a = iMACD(_Symbol, PERIOD_CURRENT, (int){}, (int){}, (int){}, PRICE_CLOSE);\n\
                 \x20  if (hC{n}a == INVALID_HANDLE) return INIT_FAILED;\n",
                p(0), p(1), p(2)
            ),
            format!(
                "   double c{n}l1 = Valor(hC{n}a, 0, 1); double c{n}l2 = Valor(hC{n}a, 0, 2);\n\
                 \x20  double c{n}g1 = Valor(hC{n}a, 1, 1); double c{n}g2 = Valor(hC{n}a, 1, 2);\n\
                 \x20  bool activaL{n} = (c{n}l1 != EMPTY_VALUE && c{n}g1 != EMPTY_VALUE && c{n}l1 > c{n}g1);\n\
                 \x20  bool activaS{n} = (c{n}l1 != EMPTY_VALUE && c{n}g1 != EMPTY_VALUE && c{n}l1 < c{n}g1);\n\
                 \x20  bool entradaL{n} = (c{n}l2 <= c{n}g2 && c{n}l1 > c{n}g1);\n\
                 \x20  bool salidaL{n} = (c{n}l2 >= c{n}g2 && c{n}l1 < c{n}g1);\n"
            ),
        ),
        Condition::CciReversion { .. } => (
            format!("int hC{n}a = INVALID_HANDLE;\n"),
            format!(
                "   hC{n}a = iCCI(_Symbol, PERIOD_CURRENT, (int){}, PRICE_TYPICAL);\n\
                 \x20  if (hC{n}a == INVALID_HANDLE) return INIT_FAILED;\n",
                p(0)
            ),
            format!(
                "   double c{n}v1 = Valor(hC{n}a, 0, 1); double c{n}v2 = Valor(hC{n}a, 0, 2);\n\
                 \x20  bool activaL{n} = (c{n}v1 != EMPTY_VALUE && c{n}v1 > {});\n\
                 \x20  bool activaS{n} = (c{n}v1 != EMPTY_VALUE && c{n}v1 < {});\n\
                 \x20  bool entradaL{n} = (c{n}v2 <= {lo} && c{n}v1 > {lo});\n\
                 \x20  bool salidaL{n} = (c{n}v2 >= {hi} && c{n}v1 < {hi});\n",
                p(1), p(2), lo = p(1), hi = p(2)
            ),
        ),
        Condition::Breakout { .. } => (
            String::new(),
            String::new(),
            format!(
                "   int c{n}hi = iHighest(_Symbol, PERIOD_CURRENT, MODE_CLOSE, (int){}, 2);\n\
                 \x20  int c{n}lo = iLowest(_Symbol, PERIOD_CURRENT, MODE_CLOSE, (int){}, 2);\n\
                 \x20  double c{n}hh = (c{n}hi >= 0) ? iClose(_Symbol, PERIOD_CURRENT, c{n}hi) : EMPTY_VALUE;\n\
                 \x20  double c{n}ll = (c{n}lo >= 0) ? iClose(_Symbol, PERIOD_CURRENT, c{n}lo) : EMPTY_VALUE;\n\
                 \x20  double c{n}c1 = iClose(_Symbol, PERIOD_CURRENT, 1);\n\
                 \x20  bool activaL{n} = (c{n}ll != EMPTY_VALUE && c{n}c1 >= c{n}ll);\n\
                 \x20  bool activaS{n} = (c{n}hh != EMPTY_VALUE && c{n}c1 <= c{n}hh);\n\
                 \x20  bool entradaL{n} = (c{n}hh != EMPTY_VALUE && c{n}c1 > c{n}hh);\n\
                 \x20  bool salidaL{n} = (c{n}ll != EMPTY_VALUE && c{n}c1 < c{n}ll);\n",
                p(0), p(0)
            ),
        ),
        Condition::AtrVolatility { .. } => (
            format!("int hC{n}a = INVALID_HANDLE;\n"),
            format!(
                "   hC{n}a = iATR(_Symbol, PERIOD_CURRENT, (int){});\n\
                 \x20  if (hC{n}a == INVALID_HANDLE) return INIT_FAILED;\n",
                p(0)
            ),
            format!(
                "   double c{n}a1 = Valor(hC{n}a, 0, 1); double c{n}a2 = Valor(hC{n}a, 0, 2);\n\
                 \x20  double c{n}media1 = 0.0; double c{n}media2 = 0.0;\n\
                 \x20  for (int k = 1; k <= (int){}; k++) c{n}media1 += Valor(hC{n}a, 0, k);\n\
                 \x20  for (int k = 2; k <= (int){} + 1; k++) c{n}media2 += Valor(hC{n}a, 0, k);\n\
                 \x20  c{n}media1 /= {}; c{n}media2 /= {};\n\
                 \x20  bool activaL{n} = (c{n}a1 != EMPTY_VALUE && c{n}a1 > c{n}media1);\n\
                 \x20  bool activaS{n} = activaL{n};\n\
                 \x20  bool entradaL{n} = (c{n}a2 <= c{n}media2 && activaL{n});\n\
                 \x20  bool salidaL{n} = (c{n}a2 >= c{n}media2 && c{n}a1 < c{n}media1);\n",
                p(1), p(1), p(1), p(1)
            ),
        ),
        Condition::Pattern { pattern } => {
            let nombre = pattern_fn_name(*pattern);
            let contrario = pattern.opposite()
                .map(|o| format!("{}()", pattern_fn_name(o)))
                .unwrap_or_else(|| "false".to_string());
            // orientación compra: entra el patrón alcista (o doji), sale el
            // bajista contrario; en venta el patrón es bajista y el espejo
            // de abajo hace el resto. El doji entra en ambas y no da salida.
            let (alcista, bajista) = match pattern.polarity() {
                crate::engine::rule::PatternPolarity::Bullish =>
                    (format!("{nombre}()"), contrario),
                crate::engine::rule::PatternPolarity::Bearish =>
                    (contrario, format!("{nombre}()")),
                crate::engine::rule::PatternPolarity::Neutral =>
                    (format!("{nombre}()"), format!("{nombre}()")),
            };
            let neutro = pattern.polarity() == crate::engine::rule::PatternPolarity::Neutral;
            (
                String::new(),
                String::new(),
                format!(
                    "   bool c{n}alc = {alcista}; bool c{n}baj = {bajista};\n\
                     \x20  bool activaL{n} = c{n}alc;\n\
                     \x20  bool activaS{n} = c{n}baj;\n\
                     \x20  bool entradaL{n} = c{n}alc;\n\
                     \x20  bool salidaL{n} = {};\n",
                    if neutro { "false".to_string() } else { format!("c{n}baj") }
                ),
            )
        }
    };
    // espejo a la dirección de la estrategia; el doji es el caso especial:
    // entra también en venta aunque su salidaL sea false
    let es_doji = matches!(cond, Condition::Pattern { pattern: Pattern::Doji });
    let logica = match dir {
        Direction::Long => format!(
            "{logica_larga}   bool activa{n} = activaL{n};\n\
             \x20  bool entrada{n} = entradaL{n};\n\
             \x20  bool salida{n} = salidaL{n};\n"
        ),
        Direction::Short => format!(
            "{logica_larga}   bool activa{n} = activaS{n};\n\
             \x20  bool entrada{n} = {};\n\
             \x20  bool salida{n} = {};\n",
            if es_doji { format!("activaS{n}") } else { format!("salidaL{n}") },
            if es_doji { "false".to_string() } else { format!("entradaL{n}") },
        ),
    };
    (handles, init, logica)
}

fn pattern_fn_name(pattern: Pattern) -> &'static str {
    match pattern {
        Pattern::Doji => "PatronDoji",
        Pattern::Hammer => "PatronMartillo",
        Pattern::ShootingStar => "PatronEstrellaFugaz",
        Pattern::BullishEngulfing => "PatronEngulfingAlcista",
        Pattern::BearishEngulfing => "PatronEngulfingBajista",
        Pattern::BullishHarami => "PatronHaramiAlcista",
        Pattern::BearishHarami => "PatronHaramiBajista",
        Pattern::MorningStar => "PatronMorningStar",
        Pattern::EveningStar => "PatronEveningStar",
        Pattern::PiercingLine => "PatronPiercingLine",
        Pattern::DarkCloudCover => "PatronDarkCloudCover",
    }
}

/// Función MQL5 de un patrón con los mismos criterios OHLC que el motor,
/// sobre velas cerradas (shift 1 es la última cerrada).
fn pattern_mql5(pattern: Pattern) -> String {
    let nombre = pattern_fn_name(pattern);
    let cuerpo = match pattern {
        Pattern::Doji => "   double rango = iHigh(_Symbol, PERIOD_CURRENT, 1) - iLow(_Symbol, PERIOD_CURRENT, 1);\n\
            \x20  if (rango <= 0.0) return false;\n\
            \x20  return MathAbs(iClose(_Symbol, PERIOD_CURRENT, 1) - iOpen(_Symbol, PERIOD_CURRENT, 1)) <= 0.10 * rango;",
        Pattern::Hammer => "   double o = iOpen(_Symbol, PERIOD_CURRENT, 1), c = iClose(_Symbol, PERIOD_CURRENT, 1);\n\
            \x20  double h = iHigh(_Symbol, PERIOD_CURRENT, 1), l = iLow(_Symbol, PERIOD_CURRENT, 1);\n\
            \x20  double cuerpo = MathAbs(c - o), rango = h - l;\n\
            \x20  if (rango <= 0.0) return false;\n\
            \x20  return cuerpo >= 0.05 * rango && (MathMin(o, c) - l) >= 2.0 * cuerpo\n\
            \x20      && (h - MathMax(o, c)) <= cuerpo && MathMin(o, c) >= l + 0.66 * rango;",
        Pattern::ShootingStar => "   double o = iOpen(_Symbol, PERIOD_CURRENT, 1), c = iClose(_Symbol, PERIOD_CURRENT, 1);\n\
            \x20  double h = iHigh(_Symbol, PERIOD_CURRENT, 1), l = iLow(_Symbol, PERIOD_CURRENT, 1);\n\
            \x20  double cuerpo = MathAbs(c - o), rango = h - l;\n\
            \x20  if (rango <= 0.0) return false;\n\
            \x20  return cuerpo >= 0.05 * rango && (h - MathMax(o, c)) >= 2.0 * cuerpo\n\
            \x20      && (MathMin(o, c) - l) <= cuerpo && MathMax(o, c) <= l + 0.34 * rango;",
        Pattern::BullishEngulfing => "   double po = iOpen(_Symbol, PERIOD_CURRENT, 2), pc = iClose(_Symbol, PERIOD_CURRENT, 2);\n\
            \x20  double o = iOpen(_Symbol, PERIOD_CURRENT, 1), c = iClose(_Symbol, PERIOD_CURRENT, 1);\n\
            \x20  return pc < po && c > o && o <= pc && c >= po && MathAbs(c - o) > MathAbs(pc - po);",
        Pattern::BearishEngulfing => "   double po = iOpen(_Symbol, PERIOD_CURRENT, 2), pc = iClose(_Symbol, PERIOD_CURRENT, 2);\n\
            \x20  double o = iOpen(_Symbol, PERIOD_CURRENT, 1), c = iClose(_Symbol, PERIOD_CURRENT, 1);\n\
            \x20  return pc > po && c < o && o >= pc && c <= po && MathAbs(c - o) > MathAbs(pc - po);",
        Pattern::BullishHarami => "   double po = iOpen(_Symbol, PERIOD_CURRENT, 2), pc = iClose(_Symbol, PERIOD_CURRENT, 2);\n\
            \x20  double o = iOpen(_Symbol, PERIOD_CURRENT, 1), c = iClose(_Symbol, PERIOD_CURRENT, 1);\n\
            \x20  return pc < po && c >= o && MathAbs(c - o) < MathAbs(pc - po)\n\
            \x20      && MathMax(o, c) <= po && MathMin(o, c) >= pc;",
        Pattern::BearishHarami => "   double po = iOpen(_Symbol, PERIOD_CURRENT, 2), pc = iClose(_Symbol, PERIOD_CURRENT, 2);\n\
            \x20  double o = iOpen(_Symbol, PERIOD_CURRENT, 1), c = iClose(_Symbol, PERIOD_CURRENT, 1);\n\
            \x20  return pc > po && c <= o && MathAbs(c - o) < MathAbs(pc - po)\n\
            \x20      && MathMax(o, c) <= pc && MathMin(o, c) >= po;",
        Pattern::MorningStar => "   double ao = iOpen(_Symbol, PERIOD_CURRENT, 3), ac = iClose(_Symbol, PERIOD_CURRENT, 3);\n\
            \x20  double bo = iOpen(_Symbol, PERIOD_CURRENT, 2), bc = iClose(_Symbol, PERIOD_CURRENT, 2);\n\
            \x20  double o = iOpen(_Symbol, PERIOD_CURRENT, 1), c = iClose(_Symbol, PERIOD_CURRENT, 1);\n\
            \x20  double acuerpo = MathAbs(ac - ao);\n\
            \x20  return ac < ao && acuerpo >= 0.5 * (iHigh(_Symbol, PERIOD_CURRENT, 3) - iLow(_Symbol, PERIOD_CURRENT, 3))\n\
            \x20      && MathAbs(bc - bo) <= 0.3 * acuerpo && MathMax(bo, bc) <= ac\n\
            \x20      && c > o && c >= (ao + ac) / 2.0;",
        Pattern::EveningStar => "   double ao = iOpen(_Symbol, PERIOD_CURRENT, 3), ac = iClose(_Symbol, PERIOD_CURRENT, 3);\n\
            \x20  double bo = iOpen(_Symbol, PERIOD_CURRENT, 2), bc = iClose(_Symbol, PERIOD_CURRENT, 2);\n\
            \x20  double o = iOpen(_Symbol, PERIOD_CURRENT, 1), c = iClose(_Symbol, PERIOD_CURRENT, 1);\n\
            \x20  double acuerpo = MathAbs(ac - ao);\n\
            \x20  return ac > ao && acuerpo >= 0.5 * (iHigh(_Symbol, PERIOD_CURRENT, 3) - iLow(_Symbol, PERIOD_CURRENT, 3))\n\
            \x20      && MathAbs(bc - bo) <= 0.3 * acuerpo && MathMin(bo, bc) >= ac\n\
            \x20      && c < o && c <= (ao + ac) / 2.0;",
        Pattern::PiercingLine => "   double po = iOpen(_Symbol, PERIOD_CURRENT, 2), pc = iClose(_Symbol, PERIOD_CURRENT, 2);\n\
            \x20  double o = iOpen(_Symbol, PERIOD_CURRENT, 1), c = iClose(_Symbol, PERIOD_CURRENT, 1);\n\
            \x20  return pc < po && c > o && o < iLow(_Symbol, PERIOD_CURRENT, 2)\n\
            \x20      && c > (po + pc) / 2.0 && c < po;",
        Pattern::DarkCloudCover => "   double po = iOpen(_Symbol, PERIOD_CURRENT, 2), pc = iClose(_Symbol, PERIOD_CURRENT, 2);\n\
            \x20  double o = iOpen(_Symbol, PERIOD_CURRENT, 1), c = iClose(_Symbol, PERIOD_CURRENT, 1);\n\
            \x20  return pc > po && c < o && o > iHigh(_Symbol, PERIOD_CURRENT, 2)\n\
            \x20      && c < (po + pc) / 2.0 && c > po;",
    };
    format!("bool {nombre}()\n{{\n{cuerpo}\n}}\n")
}

fn mql5_execution(dir: Direction) -> String {
    // Compra: entra al ask, stop debajo y objetivo encima.
    // Venta: entra al bid, stop encima y objetivo debajo (espejo).
    let apertura = match dir {
        Direction::Long => r#"   if (nuevaVela && !inPos && enter && !exitL)
   {
      double ask = SymbolInfoDouble(_Symbol, SYMBOL_ASK);
      double slP = ask - sl;
      double tpP = (tp > 0.0) ? ask + tp : 0.0;
      trade.Buy(NormalizeLot(InpLots), _Symbol, 0.0, NormalizePrice(slP), NormalizePrice(tpP));
   }"#,
        Direction::Short => r#"   if (nuevaVela && !inPos && enter && !exitL)
   {
      double bid = SymbolInfoDouble(_Symbol, SYMBOL_BID);
      double slP = bid + sl;
      double tpP = (tp > 0.0) ? bid - tp : 0.0;
      trade.Sell(NormalizeLot(InpLots), _Symbol, 0.0, NormalizePrice(slP), NormalizePrice(tpP));
   }"#,
    };
    let trailing = match dir {
        Direction::Long => r#"   if (inPos && InpTrailAtr > 0.0 && PositionSelect(_Symbol))
   {
      double bid = SymbolInfoDouble(_Symbol, SYMBOL_BID);
      double nuevoSl = NormalizePrice(bid - InpTrailAtr * atrCur);
      double slActual = PositionGetDouble(POSITION_SL);
      if (nuevoSl > slActual)
         trade.PositionModify(_Symbol, nuevoSl, PositionGetDouble(POSITION_TP));
   }"#,
        Direction::Short => r#"   if (inPos && InpTrailAtr > 0.0 && PositionSelect(_Symbol))
   {
      double ask = SymbolInfoDouble(_Symbol, SYMBOL_ASK);
      double nuevoSl = NormalizePrice(ask + InpTrailAtr * atrCur);
      double slActual = PositionGetDouble(POSITION_SL);
      if (slActual == 0.0 || nuevoSl < slActual)
         trade.PositionModify(_Symbol, nuevoSl, PositionGetDouble(POSITION_TP));
   }"#,
    };
    format!(
        r#"{apertura}
   else if (nuevaVela && inPos && exitL)
   {{
      trade.PositionClose(_Symbol);
   }}
{trailing}
}}

double NormalizeLot(double lots)
{{
   double step = SymbolInfoDouble(_Symbol, SYMBOL_VOLUME_STEP);
   return MathMax(step, MathFloor(lots / step) * step);
}}

double NormalizePrice(double price)
{{
   int digits = (int)SymbolInfoInteger(_Symbol, SYMBOL_DIGITS);
   return NormalizeDouble(price, digits);
}}"#
    )
}

// ── tests de export ───────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::rule::ExitManagement;

    #[test]
    fn from_str_acepta_alias_y_rechaza_raro() {
        assert_eq!(Platform::from_str("mql5"), Some(Platform::Mql5));
        assert_eq!(Platform::from_str("MT5"), Some(Platform::Mql5));
        assert_eq!(Platform::from_str("mql4"), None);
        assert_eq!(Platform::from_str("MT4"), None);
        assert_eq!(Platform::from_str("weird"), None);
    }

    #[test]
    fn mql5_tiene_inputs_con_defaults_y_ontick() {
        let code = strategy_code(Platform::Mql5, "S001 MA cross", Template::MaCross, [12.0, 48.0, 0.0], Direction::Long);
        assert!(code.contains("input double InpC1P1 = 12.0"), "parámetro inyectado: {code}");
        assert!(code.contains("input double InpC1P2 = 48.0"));
        assert!(code.contains("OnTick"));
        assert!(code.contains("Condiciones de entrada: 1 de 3"));
        assert!(!code.contains("{inputs}") && !code.contains("{logica}")
            && !code.contains("{execution}"), "sin placeholders");
        // handles MQL5 de verdad, no el estilo MQL4 de asignar iMA a double
        assert!(code.contains("hC1a = iMA("));
        assert!(code.contains("CopyBuffer"));
    }

    #[test]
    fn exportar_produce_solo_mql5() {
        let code = strategy_code(Platform::Mql5, "S001", Template::RsiReversion, [14.0, 30.0, 70.0], Direction::Long);
        assert!(code.contains("(MQL5)"));
        assert!(code.contains("trade.Buy("));
        assert!(!code.contains("OrderClose"));
        assert!(!code.contains("MQL4"));
        assert_eq!(Platform::Mql5.as_str(), "mql5");
        assert_eq!(Platform::Mql5.extension(), "mq5");
    }

    #[test]
    fn export_regla_de_1_2_y_3_condiciones() {
        let una = Rule::new(Direction::Long, vec![
            Condition::Pattern { pattern: Pattern::Hammer },
        ]).unwrap();
        let code = strategy_code_rule(Platform::Mql5, "una", &una).unwrap();
        assert!(code.contains("Condiciones de entrada: 1 de 3"));
        assert!(code.contains("bool PatronMartillo()"));
        assert!(code.contains("bool PatronEstrellaFugaz()"), "el contrario cierra");
        assert!(code.contains("bool enter = (activa1) && (entrada1);"));

        let dos = Rule::new(Direction::Long, vec![
            Condition::PriceVsEma { period: 50 },
            Condition::Pattern { pattern: Pattern::BullishEngulfing },
        ]).unwrap();
        let code = strategy_code_rule(Platform::Mql5, "dos", &dos).unwrap();
        assert!(code.contains("Condiciones de entrada: 2 de 3"));
        assert!(code.contains("bool enter = (activa1 && activa2) && (entrada1 || entrada2);"));
        assert!(code.contains("bool PatronEngulfingAlcista()"));
        assert!(code.contains("bool PatronEngulfingBajista()"));

        let tres = Rule::new(Direction::Short, vec![
            Condition::MacdCross { fast: 12, slow: 26, signal: 9 },
            Condition::CciReversion { period: 14, low: -100.0, high: 100.0 },
            Condition::Pattern { pattern: Pattern::EveningStar },
        ]).unwrap();
        let code = strategy_code_rule(Platform::Mql5, "tres", &tres).unwrap();
        assert!(code.contains("Condiciones de entrada: 3 de 3"));
        assert!(code.contains("bool enter = (activa1 && activa2 && activa3) && (entrada1 || entrada2 || entrada3);"));
        assert!(code.contains("iMACD(") && code.contains("iCCI("));
        assert!(code.contains("bool PatronEveningStar()") && code.contains("bool PatronMorningStar()"));
        assert!(code.contains("trade.Sell(") && !code.contains("trade.Buy("));
    }

    #[test]
    fn export_rechaza_mas_de_3_condiciones() {
        let mala = Rule {
            direction: Direction::Long,
            conditions: vec![
                Condition::MaCross { fast: 5, slow: 20 },
                Condition::PriceVsEma { period: 50 },
                Condition::PriceVsSma { period: 50 },
                Condition::Breakout { lookback: 20 },
            ],
            exit: ExitManagement::default(),
        };
        let err = strategy_code_rule(Platform::Mql5, "mala", &mala).unwrap_err();
        assert!(err.contains("máximo 3"), "{err}");
    }

    #[test]
    fn todo_el_catalogo_tiene_traduccion_mql5() {
        for dir in [Direction::Long, Direction::Short] {
            for cond in Rule::catalog(dir) {
                let rule = Rule::new(dir, vec![cond.clone()]).unwrap();
                let code = strategy_code_rule(Platform::Mql5, "cat", &rule)
                    .unwrap_or_else(|e| panic!("{}: {e}", cond.label_es()));
                assert!(code.contains("bool enter ="), "{}", cond.label_es());
                assert!(!code.contains("EMPTY_VALUE;") || code.contains("Valor("));
            }
        }
    }

    #[test]
    fn verification_no_afirma_que_los_intervalos_sean_datos_perdidos() {
        let report = verification(Template::MaCross, [12.0, 48.0, 0.0], &EngineCfg::default(), Direction::Long);
        let text = report.to_string();
        assert!(text.contains("no conoce las sesiones del simbolo"));
        assert!(text.contains("pueden corresponder a cierres normales"));
        assert!(!text.contains("relleno de forma continua"));
        assert_eq!(report["nCondiciones"], 1);
        assert_eq!(report["maxCondiciones"], 3);
    }

    #[test]
    fn export_short_vende_con_stop_encima_y_objetivo_debajo() {
        let code = strategy_code(Platform::Mql5, "S002", Template::MaCross, [12.0, 48.0, 0.0], Direction::Short);
        assert!(code.contains("trade.Sell("), "la venta abre con Sell: {code}");
        assert!(!code.contains("trade.Buy("));
        assert!(code.contains("double slP = bid + sl;"), "SL encima");
        assert!(code.contains("double tpP = (tp > 0.0) ? bid - tp : 0.0;"), "TP debajo");
        assert!(code.contains("Direccion: Venta"));
        // espejo: en venta la entrada es la salidaL del cruce (cruce bajista)
        assert!(code.contains("bool entrada1 = salidaL1;"), "entrada short espejo");
        assert!(code.contains("bool salida1 = entradaL1;"), "cierre short espejo");
        assert!(code.contains("input double InpTrailAtr = 0.0;"));
        assert!(code.contains("nuevoSl < slActual"), "trailing short solo baja el stop");
    }

    #[test]
    fn export_long_sigue_comprando_como_siempre() {
        let code = strategy_code(Platform::Mql5, "S001", Template::MaCross, [12.0, 48.0, 0.0], Direction::Long);
        assert!(code.contains("trade.Buy("));
        assert!(!code.contains("trade.Sell("));
        assert!(code.contains("double slP = ask - sl;"));
        assert!(code.contains("double tpP = (tp > 0.0) ? ask + tp : 0.0;"));
        let v = verification(Template::MaCross, [12.0, 48.0, 0.0], &EngineCfg::default(), Direction::Short);
        assert_eq!(v["direccion"], "short");
        assert!(v.to_string().contains("stop encima de la entrada"));
    }
}
