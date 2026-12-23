//! export — generador de código fuente para MetaTrader 5.
//! Expert Advisors en compra o en venta (H3) con la misma lógica espejo del
//! motor: MA cross, RSI reversión, ruptura ATR. MT4 quedó retirado por la
//! decisión D4 (2026-12-23): exportar produce solo MQL5. Escrito desde cero.

use super::engine::rules::Template;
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

/// Genera el código fuente completo del EA. `name` es el nombre de la estrategia.

/// Qué ha asumido este export y qué hay que comprobar en MetaTrader.
///
/// El problema que resuelve: el backtest corre sobre barras y con un modelo de
/// costes propio; el broker corre con ticks y con sus propios costes. Si el
/// usuario no sabe qué se asumio, el "los resultados no coinciden" aparece como
/// un fallo del export en vez de como una diferencia de supuestos.
pub fn verification(tmpl: Template, p: [f64; 3], cfg: &EngineCfg, dir: Direction) -> serde_json::Value {
    let mut params = serde_json::Map::new();
    for (i, name) in tmpl.param_names().iter().enumerate() {
        if *name != "-" {
            params.insert((*name).to_string(), serde_json::json!(p[i]));
        }
    }
    let supuestos = vec![
        "Los datos son de BARRAS, no de ticks: dentro de la barra el EA ve un precio que el backtest no ve.".to_string(),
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
        "regla": tmpl.label(),
        "direccion": dir.as_str(),
        "parametros": serde_json::Value::Object(params),
        "supuestos": supuestos,
        "checklist": checklist,
        "plataforma": "MetaTrader 5",
        "documento": "replica/export-verificacion.md",
    })
}

pub fn strategy_code(platform: Platform, name: &str, tmpl: Template, p: [f64; 3], dir: Direction) -> String {
    match platform {
        Platform::Mql5 => mql5(name, tmpl, p, dir),
    }
}

fn params_block(p: [f64; 3]) -> String {
    format!(
        "input double InpP1 = {p1};\ninput double InpP2 = {p2};\ninput double InpP3 = {p3};",
        p1 = trim_num(p[0]), p2 = trim_num(p[1]), p3 = trim_num(p[2])
    )
}

fn trim_num(v: f64) -> String {
    let s = format!("{v}");
    if s.contains('.') { s } else { s + ".0" }
}

// ── MT5 ────────────────────────────────────────────────────────────

fn mql5(name: &str, tmpl: Template, p: [f64; 3], dir: Direction) -> String {
    format!(
        r#"//+------------------------------------------------------------------+
//| {name} — Expert Advisor generated by SophieQuant (MQL5)   |
//| Estrategia: {tmpl} {params}
//| Direccion: {direccion} con stop/target en ATR. Revisar antes de usar en real.|
//+------------------------------------------------------------------+
#property version   "1.00"
#property strict

#include <Trade\Trade.mqh>

input double InpLots   = 0.10;
input double InpSlAtr  = 2.0;
input double InpTpAtr  = 3.0;
input double InpTrailAtr = 0.0; // 0 = trailing desactivado
{params_block}

CTrade trade;
bool inPos = false;

int OnInit()  {{ return INIT_SUCCEEDED; }}
void OnDeinit(const int reason) {{}}

void OnTick()
{{
   if (iBars(_Symbol, PERIOD_CURRENT) < 120) return;

{indicator_logic}

   double atrCur = iATR(_Symbol, PERIOD_CURRENT, 14);
   double sl = InpSlAtr * atrCur;
   double tp = (InpTpAtr > 0.0) ? InpTpAtr * atrCur : 0.0;

{execution}
}}
"#,
        tmpl = tmpl.label(),
        params = format!("| {:?}", tmpl.default_params()),
        params_block = params_block(p),
        indicator_logic = mql5_indicator_logic(tmpl, dir),
        direccion = dir.label_es(),
        execution = mql5_execution(dir),
    )
}

fn mql5_indicator_logic(tmpl: Template, dir: Direction) -> String {
    let base = mql5_indicator_logic_long(tmpl);
    match dir {
        Direction::Long => base,
        // espejo: donde la compra entra, la venta cierra; donde la compra
        // sale, la venta entra (misma regla que evaluate_dir en el motor)
        Direction::Short => base
            .replace("bool enter =", "bool exitS =")
            .replace("bool exitL =", "bool enter =")
            .replace("bool exitS =", "bool exitL ="),
    }
}

fn mql5_indicator_logic_long(tmpl: Template) -> String {
    match tmpl {
        Template::MaCross => r#"   double e1 = iMA(_Symbol, PERIOD_CURRENT, (int)InpP1, 0, MODE_EMA, PRICE_CLOSE, 1);
   double e2 = iMA(_Symbol, PERIOD_CURRENT, (int)InpP1, 0, MODE_EMA, PRICE_CLOSE, 2);
   double s1 = iMA(_Symbol, PERIOD_CURRENT, (int)InpP2, 0, MODE_SMA, PRICE_CLOSE, 1);
   double s2 = iMA(_Symbol, PERIOD_CURRENT, (int)InpP2, 0, MODE_SMA, PRICE_CLOSE, 2);
   bool enter = (e2 <= s2 && e1 > s1);
   bool exitL = (e2 >= s2 && e1 < s1);"#
            .to_string(),
        Template::RsiReversion => r#"   double r1 = iRSI(_Symbol, PERIOD_CURRENT, (int)InpP1, PRICE_CLOSE, 1);
   double r2 = iRSI(_Symbol, PERIOD_CURRENT, (int)InpP1, PRICE_CLOSE, 2);
   bool enter = (r2 >= InpP2 && r1 < InpP2);
   bool exitL = (r2 <= InpP3 && r1 > InpP3);"#
            .to_string(),
        Template::AtrBreakout => r#"   int hiIdx  = iHighest(_Symbol, PERIOD_CURRENT, MODE_HIGH, (int)InpP1, 1);
   int loIdx  = iLowest(_Symbol, PERIOD_CURRENT, MODE_LOW, (int)InpP1, 1);
   double hh  = iHigh(_Symbol, PERIOD_CURRENT, hiIdx);
   double ll  = iLow(_Symbol, PERIOD_CURRENT, loIdx);
   bool enter = (iClose(_Symbol, PERIOD_CURRENT, 1) > hh);
   bool exitL = (iClose(_Symbol, PERIOD_CURRENT, 1) < ll);"#
            .to_string(),
    }
}

fn mql5_execution(dir: Direction) -> String {
    // Compra: entra al ask, stop debajo y objetivo encima.
    // Venta: entra al bid, stop encima y objetivo debajo (espejo).
    let apertura = match dir {
        Direction::Long => r#"   if (!inPos && enter)
   {{
      double ask = SymbolInfoDouble(_Symbol, SYMBOL_ASK);
      double slP = ask - sl;
      double tpP = (tp > 0.0) ? ask + tp : 0.0;
      trade.Buy(NormalizeLot(InpLots), _Symbol, 0.0, NormalizePrice(slP), NormalizePrice(tpP));
      inPos = true;
   }}"#,
        Direction::Short => r#"   if (!inPos && enter)
   {{
      double bid = SymbolInfoDouble(_Symbol, SYMBOL_BID);
      double slP = bid + sl;
      double tpP = (tp > 0.0) ? bid - tp : 0.0;
      trade.Sell(NormalizeLot(InpLots), _Symbol, 0.0, NormalizePrice(slP), NormalizePrice(tpP));
      inPos = true;
   }}"#,
    };
    let trailing = match dir {
        Direction::Long => r#"   if (inPos && InpTrailAtr > 0.0 && PositionSelect(_Symbol))
   {{
      double bid = SymbolInfoDouble(_Symbol, SYMBOL_BID);
      double nuevoSl = NormalizePrice(bid - InpTrailAtr * atrCur);
      double slActual = PositionGetDouble(POSITION_SL);
      if (nuevoSl > slActual)
         trade.PositionModify(_Symbol, nuevoSl, PositionGetDouble(POSITION_TP));
   }}"#,
        Direction::Short => r#"   if (inPos && InpTrailAtr > 0.0 && PositionSelect(_Symbol))
   {{
      double ask = SymbolInfoDouble(_Symbol, SYMBOL_ASK);
      double nuevoSl = NormalizePrice(ask + InpTrailAtr * atrCur);
      double slActual = PositionGetDouble(POSITION_SL);
      if (slActual == 0.0 || nuevoSl < slActual)
         trade.PositionModify(_Symbol, nuevoSl, PositionGetDouble(POSITION_TP));
   }}"#,
    };
    format!(
        r#"{apertura}
   else if (inPos && exitL)
   {{
      trade.PositionClose(_Symbol);
      inPos = false;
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

// ── tests de export (golden mínimo: estructura esperada por plataforma) ─
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_str_acepta_alias_y_rechaza_raro() {
        assert_eq!(Platform::from_str("mql5"), Some(Platform::Mql5));
        assert_eq!(Platform::from_str("MT5"), Some(Platform::Mql5));
        // D4: MT4 retirado, también como alias
        assert_eq!(Platform::from_str("mql4"), None);
        assert_eq!(Platform::from_str("MT4"), None);
        assert_eq!(Platform::from_str("weird"), None);
    }

    #[test]
    fn mql5_tiene_inputs_con_defaults_y_ontick() {
        let code = strategy_code(Platform::Mql5, "S001 MA cross", Template::MaCross, [12.0, 48.0, 0.0], Direction::Long);
        assert!(code.contains("input double InpP1 = 12.0"), "P1 default inyectado");
        assert!(code.contains("input double InpP2 = 48.0"));
        assert!(code.contains("OnTick"), "MQL5 usa OnTick: {}", code);
        // nombre de estrategia embebido como comentario
        assert!(code.contains("MA cross"));
        // ningún placeholder sin sustituir
        assert!(!code.contains("{params_block}"), "placeholder params_block sin inyectar");
        assert!(!code.contains("{indicator_logic}"), "placeholder indicator_logic sin inyectar");
        assert!(!code.contains("{execution}"), "placeholder execution sin inyectar");
    }

    #[test]
    fn exportar_produce_solo_mql5() {
        // Regresión D4: el único export es MQL5, sin restos de la API de MT4.
        let code = strategy_code(Platform::Mql5, "S001", Template::RsiReversion, [14.0, 30.0, 70.0], Direction::Long);
        assert!(code.contains("(MQL5)"), "cabecera MQL5");
        assert!(code.contains("PositionClose") || code.contains("trade"), "MQL5 usa CTrade o gestión moderna");
        assert!(!code.contains("OrderClose"), "sin API antigua de órdenes de MT4");
        assert!(!code.contains("MQL4"), "sin menciones a MQL4 en el EA");
        assert_eq!(Platform::Mql5.as_str(), "mql5");
        assert_eq!(Platform::Mql5.extension(), "mq5");
    }

    #[test]
    fn los_tres_templates_generan_logica_propia() {
        let a = strategy_code(Platform::Mql5, "x", Template::MaCross, [12.0, 48.0, 0.0], Direction::Long);
        let b = strategy_code(Platform::Mql5, "x", Template::RsiReversion, [14.0, 30.0, 70.0], Direction::Long);
        let c = strategy_code(Platform::Mql5, "x", Template::AtrBreakout, [20.0, 2.0, 3.0], Direction::Long);
        assert_ne!(a, b);
        assert_ne!(b, c);
        assert_ne!(a, c);
    }

    #[test]
    fn verification_no_afirma_que_los_intervalos_sean_datos_perdidos() {
        let report = verification(Template::MaCross, [12.0, 48.0, 0.0], &EngineCfg::default(), Direction::Long);
        let text = report.to_string();
        assert!(text.contains("no conoce las sesiones del simbolo"));
        assert!(text.contains("pueden corresponder a cierres normales"));
        assert!(!text.contains("relleno de forma continua"));
        assert!(!text.contains("mas optimista que el real"));
    }

    #[test]
    fn export_short_vende_con_stop_encima_y_objetivo_debajo() {
        let code = strategy_code(Platform::Mql5, "S002", Template::MaCross, [12.0, 48.0, 0.0], Direction::Short);
        assert!(code.contains("trade.Sell("), "la venta abre con Sell: {code}");
        assert!(!code.contains("trade.Buy("), "sin compras en una estrategia de venta");
        // stop encima de la entrada (bid + sl) y objetivo debajo (bid - tp)
        assert!(code.contains("double slP = bid + sl;"), "SL encima");
        assert!(code.contains("double tpP = (tp > 0.0) ? bid - tp : 0.0;"), "TP debajo");
        assert!(code.contains("Direccion: Venta"), "cabecera en sencillo");
        // espejo de la señal: vende en el cruce a la baja de medias
        assert!(code.contains("bool enter = (e2 >= s2 && e1 < s1);"), "entrada short en cruce bajista");
        assert!(code.contains("bool exitL = (e2 <= s2 && e1 > s1);"), "cierre short en cruce alcista");
        // trailing espejo disponible como input desactivado por defecto
        assert!(code.contains("input double InpTrailAtr = 0.0;"));
        assert!(code.contains("nuevoSl < slActual"), "trailing short solo baja el stop");
    }

    #[test]
    fn export_long_sigue_comprando_como_siempre() {
        let code = strategy_code(Platform::Mql5, "S001", Template::MaCross, [12.0, 48.0, 0.0], Direction::Long);
        assert!(code.contains("trade.Buy("));
        assert!(!code.contains("trade.Sell("));
        assert!(code.contains("double slP = ask - sl;"), "SL debajo");
        assert!(code.contains("double tpP = (tp > 0.0) ? ask + tp : 0.0;"), "TP encima");
        assert!(code.contains("bool enter = (e2 <= s2 && e1 > s1);"));
        let v = verification(Template::MaCross, [12.0, 48.0, 0.0], &EngineCfg::default(), Direction::Short);
        assert_eq!(v["direccion"], "short");
        assert!(v.to_string().contains("stop encima de la entrada"));
    }
}
