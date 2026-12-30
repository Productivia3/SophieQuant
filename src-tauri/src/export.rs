//! export — generador de código fuente para MetaTrader 5.
//! Expert Advisors en compra o en venta con la regla común de H5: dirección
//! + 1..=3 condiciones de entrada del catálogo + SL/TP/trailing. La misma
//! semántica que el motor: se entra cuando todas las condiciones están
//! activas y alguna da su evento en la vela cerrada; se sale por señal
//! cuando alguna da su evento de salida. MT4 quedó retirado por D4.
//! Escrito desde cero, con handles e indicadores MQL5 de verdad.

use crate::engine::rule::{Condition, Pattern, Rule};
#[cfg(test)]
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

/// Versión del formato de EA generado. Sube cuando cambia el código que
/// emite el exportador, para saber qué EA corresponde a qué generación.
pub const EXPORT_FORMAT_VERSION: &str = "H7-1";

/// Identidad de la estrategia exportada: quién es, dónde debe operar.
/// Sin esto el EA operaría en cualquier gráfico donde se le coloque.
#[derive(Debug, Clone, Default)]
pub struct ExportContext {
    pub strategy_id: Option<i64>,
    pub symbol: String,
    pub timeframe: String,
}

fn fnv1a64(texto: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in texto.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Número mágico del EA: estable entre exportaciones de la misma
/// estrategia y distinto entre estrategias. Se deriva del id de la
/// estrategia (no de la regla): si editas la regla y reexportas, el EA
/// nuevo sigue reconociendo las posiciones que abrió el anterior. Si
/// cambias el magic a mano en MT5, el EA dejará de ver sus posiciones.
/// Sin id (plantilla histórica), se deriva del nombre y la regla.
pub fn magic_number(ctx: &ExportContext, name: &str, rule: &Rule) -> i64 {
    match ctx.strategy_id {
        Some(id) if id > 0 => 910_000_000 + id,
        _ => 820_000_000 + (fnv1a64(&format!("{name}|{}|{}|{:?}", ctx.symbol, ctx.timeframe, rule)) % 90_000_000) as i64,
    }
}

/// Huella de estrategia + configuración: cambia si cambia la regla, el
/// símbolo/timeframe o cualquier coste/tamaño relevante del backtest.
/// Sirve para comprobar que el EA que tienes en MT5 es el que exportaste.
pub fn strategy_hash(ctx: &ExportContext, rule: &Rule, cfg: &EngineCfg) -> String {
    let canonico = format!(
        "{EXPORT_FORMAT_VERSION}|{}|{}|{}|{}",
        ctx.symbol,
        ctx.timeframe,
        serde_json::to_string(rule).unwrap_or_default(),
        serde_json::to_string(cfg).unwrap_or_default(),
    );
    format!("{:016x}", fnv1a64(&canonico))
}

/// Espejo en Rust del cálculo de lotes del EA, para poder testear la
/// decisión sin MetaEditor. Riesgo % > 0: lotes para que perder hasta el
/// stop cueste ese % del equity. Riesgo 0: lote fijo. Se redondea hacia
/// abajo al paso del broker y se limita al máximo; si queda bajo el
/// mínimo permitido devuelve None: el EA no opera a ciegas con un tamaño
/// que el broker rechazaría o que arriesga más de lo pedido.
#[allow(dead_code)] // espejo testeado del EA; el motor sigue con lote fijo
pub fn calcular_lotes(
    riesgo_pct: f64, equity: f64, distancia_stop: f64,
    tick_value: f64, tick_size: f64, lote_fijo: f64,
    vol_min: f64, vol_max: f64, vol_step: f64,
) -> Option<f64> {
    if vol_step <= 0.0 || vol_min <= 0.0 || vol_max < vol_min { return None; }
    let bruto = if riesgo_pct > 0.0 {
        if equity <= 0.0 || distancia_stop <= 0.0 || tick_value <= 0.0 || tick_size <= 0.0 {
            return None;
        }
        let perdida_por_lote = distancia_stop / tick_size * tick_value;
        equity * riesgo_pct / 100.0 / perdida_por_lote
    } else {
        lote_fijo
    };
    if !bruto.is_finite() || bruto <= 0.0 { return None; }
    let normalizado = (bruto / vol_step).floor() * vol_step;
    if normalizado < vol_min { return None; }
    Some(normalizado.min(vol_max))
}

/// Qué ha asumido este export y qué hay que comprobar en MetaTrader.
pub fn verification_rule(name: &str, rule: &Rule, cfg: &EngineCfg, ctx: &ExportContext) -> serde_json::Value {
    let dir = rule.direction;
    let supuestos = vec![
        "Las señales se calculan con velas cerradas y se ejecutan al abrir la vela siguiente, como en el backtest sobre ticks.".to_string(),
        format!(
            "El backtest aplico {} pips de spread, {} de slippage y {} por lote de comision; el broker puede aplicar otros.",
            cfg.spread, cfg.slippage, cfg.commission_per_lot
        ),
        format!(
            "El tamano de posicion del backtest fue fijo ({} lotes) y el balance inicial {} USD. El EA trae ese lote fijo por defecto; si activas InpRiesgoPct en MT5, el tamano pasa a ser por riesgo y los numeros ya no son comparables con el backtest.",
            cfg.fixed_lots, cfg.initial_balance
        ),
        format!(
            "El EA solo gestiona posiciones con su numero magico {} en {} {}: ignora posiciones manuales y de otros EA. No lo coloques dos veces en el mismo simbolo.",
            magic_number(ctx, name, rule),
            if ctx.symbol.is_empty() { "el simbolo del grafico" } else { &ctx.symbol },
            ctx.timeframe.to_uppercase(),
        ),
        "En cuentas netting hay una sola posicion neta por simbolo: si ya existe una posicion que no es del EA, este no abrira otra para no mezclarla. En hedging cada posicion va por separado y el magic las distingue.".to_string(),
        "Si el broker rechaza una orden (volumen, distancia minima de stop, mercado cerrado), el EA lo escribe en el registro de MT5 con el motivo y no reintenta aperturas a ciegas.".to_string(),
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
        "Compila el .mq5 en MetaEditor: debe terminar con 0 errores. Si sale algun warning, anotalo y pasaselo a Sophie antes de seguir.".to_string(),
        "Carga el EA en MT5 con los valores por defecto que trae el archivo (no los cambies todavia).".to_string(),
        format!(
            "Colocalo en {} {}: si lo pones en otro simbolo o temporalidad, el EA avisa en el registro y no opera. Si tu broker usa sufijo (por ejemplo GBPUSD.r), ajusta el input del simbolo esperado al nombre exacto.",
            if ctx.symbol.is_empty() { "el simbolo del backtest" } else { &ctx.symbol },
            ctx.timeframe.to_uppercase(),
        ),
        "En Strategy Tester usa ticks reales (cada tick basado en ticks reales), el mismo periodo y el mismo balance inicial que el backtest.".to_string(),
        "Para comparar con «Probar sobre ticks» pon Retrasos a 0 ms (sin retraso): con 500 ms MT5 ejecuta medio segundo tarde y los precios ya no son los mismos.".to_string(),
        "Lee bien el informe: «posiciones largas/cortas» de MT5 puede contar tratos de compra y venta, incluidos los cierres de una estrategia que solo compra; compáralo con las operaciones de SophieQuant contando aperturas, no tratos.".to_string(),
        "Al terminar, guarda el informe del tester anonimizado (sin numero de cuenta) junto con broker, zona horaria del servidor y especificacion del simbolo.".to_string(),
        "Comprueba el spread real del broker ahora y comparalo con el supuesto: si difiere mucho, el resultado cambiara.".to_string(),
        "Comprueba si tu broker cobra comision por lote: si la cobra, ajustala en el input del EA antes de comparar.".to_string(),
        "Cuenta las operaciones: deben ser similares a las del backtest. Si difieren mucho, la logica no esta bien portada.".to_string(),
        "Mira el informe del tester de MT5 (informe de operaciones) y compara el equity linea a linea con el del backtest.".to_string(),
        "Las barras ausentes durante horas de negociacion pueden afectar las senales; los intervalos estimados tambien pueden corresponder a cierres normales del mercado.".to_string(),
        "Recuerda: el backtest es de posicion fija y una posicion cada vez. Si activas el lotaje por riesgo en el EA, los numeros dejan de ser comparables.".to_string(),
        "Registro demo automatico: todos los EA escriben en el mismo MQL5/Files/SophieQuant/demo.csv, cada linea con su magic. Descargalo de donde corra MT5, importalo en «Seguimiento demo» y SophieQuant filtra por estrategia; reimportarlo cada semana solo anade lo nuevo. Sin registro manual y sin datos de cuenta.".to_string(),
        "Este EA no garantiza rentabilidad: es la traduccion de la regla probada, nada mas.".to_string(),
    ];
    serde_json::json!({
        "regla": rule.summary_name(),
        "magic": magic_number(ctx, name, rule),
        "simbolo": ctx.symbol,
        "timeframe": ctx.timeframe,
        "hash": strategy_hash(ctx, rule, cfg),
        "versionMotor": env!("CARGO_PKG_VERSION"),
        "versionExport": EXPORT_FORMAT_VERSION,
        "lotaje": {
            "modo": "fijo por defecto; riesgo porcentual si InpRiesgoPct > 0",
            "lotesFijos": cfg.fixed_lots,
            "riesgoPct": 0.0,
        },
        "direccion": dir.as_str(),
        "condiciones": rule.conditions.iter().map(|c| c.label_es()).collect::<Vec<_>>(),
        "nCondiciones": rule.conditions.len(),
        "maxCondiciones": 3,
        "salida": {
            "slAtr": rule.exit.sl_atr_mult,
            "tpAtr": rule.exit.tp_atr_mult,
            "trailingAtr": rule.exit.trailing_atr_mult,
        },
        // Contrato con la interfaz: parametros siempre presente (la pantalla
        // de exportar se cayó en negro el 2026-12-28 porque faltaba y el
        // mock de navegador sí lo traía). Claves como los inputs del EA.
        "parametros": parametros_regla(rule),
        "supuestos": supuestos,
        "checklist": checklist,
        "plataforma": "MetaTrader 5",
        "documento": "replica/export-verificacion.md",
    })
}


/// Parámetros numéricos de la regla con las claves de los inputs del EA
/// (c1p1, c1p2… por condición, más la salida), para la verificación.
fn parametros_regla(rule: &Rule) -> serde_json::Value {
    let mut params = serde_json::Map::new();
    for (i, cond) in rule.conditions.iter().enumerate() {
        for (j, v) in cond.numeric_params().iter().enumerate() {
            params.insert(format!("c{}p{}", i + 1, j + 1), serde_json::json!(v));
        }
    }
    params.insert("slAtr".into(), serde_json::json!(rule.exit.sl_atr_mult));
    params.insert("tpAtr".into(), serde_json::json!(rule.exit.tp_atr_mult));
    params.insert("trailingAtr".into(), serde_json::json!(rule.exit.trailing_atr_mult));
    serde_json::Value::Object(params)
}

/// Compatibilidad: verificación de una plantilla histórica.
#[cfg(test)]
pub fn verification(tmpl: Template, p: [f64; 3], cfg: &EngineCfg, dir: Direction) -> serde_json::Value {
    let mut rule = Rule::from_template(tmpl, p, dir);
    rule.exit.sl_atr_mult = cfg.sl_atr_mult;
    rule.exit.tp_atr_mult = cfg.tp_atr_mult;
    rule.exit.trailing_atr_mult = cfg.trailing_atr_mult;
    let mut v = verification_rule("plantilla", &rule, cfg, &ExportContext::default());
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
pub fn strategy_code_rule(
    platform: Platform, name: &str, rule: &Rule, cfg: &EngineCfg, ctx: &ExportContext,
) -> Result<String, String> {
    rule.validate()?;
    match platform {
        Platform::Mql5 => Ok(mql5(name, rule, cfg, ctx)),
    }
}

/// Compatibilidad: EA de una plantilla histórica.
#[cfg(test)]
pub fn strategy_code(platform: Platform, name: &str, tmpl: Template, p: [f64; 3], dir: Direction) -> String {
    let rule = Rule::from_template(tmpl, p, dir);
    strategy_code_rule(platform, name, &rule, &EngineCfg::default(), &ExportContext::default())
        .unwrap_or_else(|e| format!("// No se pudo exportar: {e}\n"))
}

fn trim_num(v: f64) -> String {
    let s = format!("{v}");
    if s.contains('.') { s } else { s + ".0" }
}

// ── MT5 ───────────────────────────────────────────────────────────────

fn mql5(name: &str, rule: &Rule, cfg: &EngineCfg, ctx: &ExportContext) -> String {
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
    let magic = magic_number(ctx, name, rule);
    let hash = strategy_hash(ctx, rule, cfg);
    let simbolo = if ctx.symbol.is_empty() { "(sin fijar)".to_string() } else { ctx.symbol.clone() };
    let timeframe = if ctx.timeframe.is_empty() { "(sin fijar)".to_string() } else { ctx.timeframe.to_uppercase() };

    format!(
        r#"//+------------------------------------------------------------------+
//| {name} — Expert Advisor generado por SophieQuant (MQL5)
//| Regla: {regla}
//| Condiciones de entrada: {n} de 3. Direccion: {direccion}.
//| Simbolo esperado: {simbolo}   Temporalidad esperada: {timeframe}
//| Numero magico: {magic} (solo gestiona posiciones con este magic)
//| Huella estrategia+configuracion: {hash}
//| Version del motor: {version_motor}   Formato de export: {version_export}
//| Supuestos del backtest: spread {spread} pips, slippage {slippage} pips,
//| comision {comision} por lote, lote fijo {lotes} y balance {balance}.
//| Senales con la vela cerrada; ejecucion al abrir la siguiente.
//| Stop/objetivo/trailing en ATR; no cuentan como condiciones.
//| Registro demo automatico: escribe cada apertura, cierre y rechazo en
//| MQL5/Files/SophieQuant/demo.csv para importarlo en SophieQuant.
//| Este EA no garantiza rentabilidad.
//+------------------------------------------------------------------+
#property version   "1.00"
#property strict
#property description "SophieQuant {hash} — {simbolo} {timeframe}, magic {magic}"

#include <Trade\Trade.mqh>

input long   InpMagic             = {magic}; // no cambiar: identifica las posiciones de este EA
input string InpSimboloEsperado   = "{simbolo_input}"; // vacio = sin guarda de simbolo
input string InpTimeframeEsperado = "{timeframe_input}"; // M1 M5 M15 M30 H1 H4 D1 W1 MN1; vacio = sin guarda
input double InpLots              = {lotes}; // lote fijo si InpRiesgoPct = 0
input double InpRiesgoPct         = 0.0; // >0: % del equity que se pierde si salta el stop
input ulong  InpDesviacionPuntos  = 10; // desviacion maxima aceptada al ejecutar
input double InpSlAtr             = {sl};
input double InpTpAtr             = {tp};
input double InpTrailAtr          = {trail}; // 0 = trailing desactivado
{inputs}
CTrade trade;
int hAtr = INVALID_HANDLE;
{handles}
datetime ultimaVela = 0;
bool cierrePendiente = false;
double distanciaTrailing = 0.0; // fijada al abrir, como en el motor de SophieQuant


// Registro demo automatico (sin registro manual): todos los EA anaden
// sus aperturas, cierres y rechazos al mismo fichero comun
// MQL5/Files/SophieQuant/demo.csv, cada linea con su magic, simbolo y
// timeframe. SophieQuant lo importa en «Seguimiento demo» filtrando por
// magic. Ningun dato de cuenta. Concurrencia: apertura compartida,
// linea completa y cierre inmediato, con reintentos breves si otro EA
// lo tiene ocupado; MQL5 no ofrece bloqueo entre EA, asi que en el
// peor caso una linea podria perderse y quedaria avisada en el registro
// de MT5, nunca se corrompe el resto del fichero.
string LimpiarCampo(string s)
{{
   StringReplace(s, ";", ",");
   StringReplace(s, "\n", " ");
   StringReplace(s, "\r", " ");
   return s;
}}

void RegistrarDemo(string evento, ulong dealTicket, ulong posicion,
                   string direccion, double lotes, double precio,
                   double beneficio, double swap, double comision,
                   string motivo, string comentario)
{{
   string ruta = "SophieQuant\\demo.csv";
   int h = INVALID_HANDLE;
   for (int intento = 0; intento < 20 && h == INVALID_HANDLE; intento++)
   {{
      ResetLastError();
      h = FileOpen(ruta, FILE_READ | FILE_WRITE | FILE_CSV | FILE_ANSI
                   | FILE_SHARE_READ | FILE_SHARE_WRITE, ';');
      if (h == INVALID_HANDLE) Sleep(50);
   }}
   if (h == INVALID_HANDLE)
   {{
      PrintFormat("SophieQuant: no se pudo escribir el registro demo %s (error %d).",
                  ruta, GetLastError());
      return;
   }}
   if (FileSize(h) == 0)
      FileWrite(h, "version", "evento", "epoch", "magic", "simbolo",
                "timeframe", "deal", "posicion", "direccion", "lotes",
                "precio", "beneficio", "swap", "comision", "motivo",
                "comentario");
   FileSeek(h, 0, SEEK_END);
   FileWrite(h, 1, evento, (long)TimeCurrent(), InpMagic, _Symbol,
             InpTimeframeEsperado, (long)dealTicket, (long)posicion,
             direccion, DoubleToString(lotes, 2),
             DoubleToString(precio, _Digits),
             DoubleToString(beneficio, 2), DoubleToString(swap, 2),
             DoubleToString(comision, 2), LimpiarCampo(motivo),
             LimpiarCampo(comentario));
   FileClose(h);
}}

string MotivoDeal(long razon)
{{
   if (razon == DEAL_REASON_SL) return "stop";
   if (razon == DEAL_REASON_TP) return "objetivo";
   if (razon == DEAL_REASON_EXPERT) return "experto";
   if (razon == DEAL_REASON_CLIENT) return "manual";
   if (razon == DEAL_REASON_MOBILE) return "movil";
   if (razon == DEAL_REASON_WEB) return "web";
   if (razon == DEAL_REASON_SO) return "stop-out";
   return "otro";
}}

// Cada deal propio queda registrado al ejecutarse: apertura si entra,
// cierre si sale (con beneficio, swap y comision reales de MT5).
void OnTradeTransaction(const MqlTradeTransaction &trans,
                        const MqlTradeRequest &request,
                        const MqlTradeResult &result)
{{
   if (trans.type != TRADE_TRANSACTION_DEAL_ADD) return;
   ulong deal = trans.deal;
   if (deal == 0 || !HistoryDealSelect(deal)) return;
   if (HistoryDealGetInteger(deal, DEAL_MAGIC) != InpMagic) return;
   if (HistoryDealGetString(deal, DEAL_SYMBOL) != _Symbol) return;
   long entrada = HistoryDealGetInteger(deal, DEAL_ENTRY);
   string evento = (entrada == DEAL_ENTRY_IN) ? "apertura" : "cierre";
   long tipo = HistoryDealGetInteger(deal, DEAL_TYPE);
   string direccion = (tipo == DEAL_TYPE_BUY) ? "compra"
                    : (tipo == DEAL_TYPE_SELL) ? "venta" : "otra";
   RegistrarDemo(evento, deal,
                 (ulong)HistoryDealGetInteger(deal, DEAL_POSITION_ID),
                 direccion,
                 HistoryDealGetDouble(deal, DEAL_VOLUME),
                 HistoryDealGetDouble(deal, DEAL_PRICE),
                 HistoryDealGetDouble(deal, DEAL_PROFIT),
                 HistoryDealGetDouble(deal, DEAL_SWAP),
                 HistoryDealGetDouble(deal, DEAL_COMMISSION),
                 MotivoDeal(HistoryDealGetInteger(deal, DEAL_REASON)),
                 HistoryDealGetString(deal, DEAL_COMMENT));
}}

double Valor(int handle, int buffer, int shift)
{{
   double v[];
   if (handle == INVALID_HANDLE || CopyBuffer(handle, buffer, shift, 1, v) < 1)
      return EMPTY_VALUE;
   return v[0];
}}

ENUM_TIMEFRAMES TimeframeEsperado()
{{
   if (InpTimeframeEsperado == "M1") return PERIOD_M1;
   if (InpTimeframeEsperado == "M5") return PERIOD_M5;
   if (InpTimeframeEsperado == "M15") return PERIOD_M15;
   if (InpTimeframeEsperado == "M30") return PERIOD_M30;
   if (InpTimeframeEsperado == "H1") return PERIOD_H1;
   if (InpTimeframeEsperado == "H4") return PERIOD_H4;
   if (InpTimeframeEsperado == "D1") return PERIOD_D1;
   if (InpTimeframeEsperado == "W1") return PERIOD_W1;
   if (InpTimeframeEsperado == "MN1" || InpTimeframeEsperado == "MN") return PERIOD_MN1;
   return PERIOD_CURRENT;
}}

int OnInit()
{{
   if (InpSimboloEsperado != "" && _Symbol != InpSimboloEsperado)
   {{
      PrintFormat("SophieQuant: simbolo incorrecto. Este EA es para %s y esta en %s. No operara.",
                  InpSimboloEsperado, _Symbol);
      return INIT_FAILED;
   }}
   if (InpTimeframeEsperado != "" && Period() != TimeframeEsperado())
   {{
      PrintFormat("SophieQuant: temporalidad incorrecta. Este EA es para %s. No operara.",
                  InpTimeframeEsperado);
      return INIT_FAILED;
   }}
   trade.SetExpertMagicNumber(InpMagic);
   trade.SetDeviationInPoints(InpDesviacionPuntos);
   trade.SetTypeFillingBySymbol(_Symbol);
   if (AccountInfoInteger(ACCOUNT_MARGIN_MODE) == ACCOUNT_MARGIN_MODE_RETAIL_NETTING)
      Print("SophieQuant: cuenta netting. Hay una sola posicion neta por simbolo; "
            "si ya existe una posicion que no es de este EA, no abrira otra.");
   hAtr = iATR(_Symbol, PERIOD_CURRENT, 14);
{init}   if (hAtr == INVALID_HANDLE) return INIT_FAILED;
   PrintFormat("SophieQuant: EA listo. Magic %I64d, huella {hash}.", InpMagic);
   RegistrarDemo("inicio", 0, 0, "", 0.0, 0.0, 0.0, 0.0, 0.0,
                 "arranque", "huella {hash}");
   return INIT_SUCCEEDED;
}}
void OnDeinit(const int reason) {{}}

// Ticket de la posicion propia (magic + simbolo), o 0 si no hay.
// Las posiciones manuales y de otros EA se ignoran siempre.
ulong TicketPropio()
{{
   for (int i = PositionsTotal() - 1; i >= 0; i--)
   {{
      ulong ticket = PositionGetTicket(i);
      if (ticket == 0) continue;
      if (PositionGetString(POSITION_SYMBOL) == _Symbol
          && PositionGetInteger(POSITION_MAGIC) == InpMagic)
         return ticket;
   }}
   return 0;
}}

// Hay una posicion en este simbolo que no es de este EA.
bool HayPosicionAjena()
{{
   for (int i = PositionsTotal() - 1; i >= 0; i--)
   {{
      ulong ticket = PositionGetTicket(i);
      if (ticket == 0) continue;
      if (PositionGetString(POSITION_SYMBOL) == _Symbol
          && PositionGetInteger(POSITION_MAGIC) != InpMagic)
         return true;
   }}
   return false;
}}

// Comprueba el resultado de una orden y deja el rechazo en el registro
// con su motivo. Nunca se reintenta una apertura dudosa: podria duplicar.
bool ComprobarResultado(string accion)
{{
   uint ret = trade.ResultRetcode();
   if (ret == TRADE_RETCODE_DONE || ret == TRADE_RETCODE_PLACED
       || ret == TRADE_RETCODE_DONE_PARTIAL)
      return true;
   PrintFormat("SophieQuant: %s rechazada por el broker. Codigo %u: %s",
               accion, ret, trade.ResultRetcodeDescription());
   RegistrarDemo("rechazo", 0, 0, "", 0.0, 0.0, 0.0, 0.0, 0.0,
                 IntegerToString(ret),
                 accion + ": " + trade.ResultRetcodeDescription());
   return false;
}}

// Lotes segun modo y limites del broker. Devuelve 0 si el tamano queda
// bajo el minimo permitido: no operar a ciegas arriesgando mas de lo pedido.
double CalcularLotes(double distanciaStop)
{{
   double volMin  = SymbolInfoDouble(_Symbol, SYMBOL_VOLUME_MIN);
   double volMax  = SymbolInfoDouble(_Symbol, SYMBOL_VOLUME_MAX);
   double volStep = SymbolInfoDouble(_Symbol, SYMBOL_VOLUME_STEP);
   if (volMin <= 0.0 || volStep <= 0.0 || volMax < volMin) return 0.0;
   double bruto = InpLots;
   if (InpRiesgoPct > 0.0)
   {{
      double tickValue = SymbolInfoDouble(_Symbol, SYMBOL_TRADE_TICK_VALUE);
      double tickSize  = SymbolInfoDouble(_Symbol, SYMBOL_TRADE_TICK_SIZE);
      if (distanciaStop <= 0.0 || tickValue <= 0.0 || tickSize <= 0.0) return 0.0;
      double perdidaPorLote = distanciaStop / tickSize * tickValue;
      bruto = AccountInfoDouble(ACCOUNT_EQUITY) * InpRiesgoPct / 100.0 / perdidaPorLote;
   }}
   double lotes = MathFloor(bruto / volStep) * volStep;
   if (lotes < volMin)
   {{
      PrintFormat("SophieQuant: el tamano calculado (%.4f) queda bajo el minimo del broker (%.4f). No se opera.",
                  bruto, volMin);
      return 0.0;
   }}
   return MathMin(lotes, volMax);
}}

double NormalizePrice(double price)
{{
   int digits = (int)SymbolInfoInteger(_Symbol, SYMBOL_DIGITS);
   return NormalizeDouble(price, digits);
}}

// Distancia minima de stop que exige el broker, en precio.
double DistanciaMinimaStop()
{{
   long nivel = SymbolInfoInteger(_Symbol, SYMBOL_TRADE_STOPS_LEVEL);
   return nivel * SymbolInfoDouble(_Symbol, SYMBOL_POINT);
}}

void OnTick()
{{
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
   ulong ticket = TicketPropio();
   bool inPos = (ticket != 0);

{execution}
{funciones_patrones}
"#,
        regla = rule.summary_name(),
        n = rule.conditions.len(),
        direccion = dir.label_es(),
        simbolo = simbolo,
        timeframe = timeframe,
        simbolo_input = ctx.symbol,
        timeframe_input = if ctx.timeframe.is_empty() { String::new() } else { ctx.timeframe.to_uppercase() },
        magic = magic,
        hash = hash,
        version_motor = env!("CARGO_PKG_VERSION"),
        version_export = EXPORT_FORMAT_VERSION,
        spread = trim_num(cfg.spread),
        slippage = trim_num(cfg.slippage),
        comision = trim_num(cfg.commission_per_lot),
        lotes = trim_num(cfg.fixed_lots),
        balance = trim_num(cfg.initial_balance),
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
                 \x20  bool c{n}ok1 = (c{n}a1 != EMPTY_VALUE); bool c{n}ok2 = (c{n}a2 != EMPTY_VALUE);\n\
                 \x20  for (int k = 1; k <= (int){}; k++) {{ double v = Valor(hC{n}a, 0, k); if (v == EMPTY_VALUE) c{n}ok1 = false; else c{n}media1 += v; }}\n\
                 \x20  for (int k = 2; k <= (int){} + 1; k++) {{ double v = Valor(hC{n}a, 0, k); if (v == EMPTY_VALUE) c{n}ok2 = false; else c{n}media2 += v; }}\n\
                 \x20  c{n}media1 /= {}; c{n}media2 /= {};\n\
                 \x20  bool activaL{n} = (c{n}ok1 && c{n}a1 > c{n}media1);\n\
                 \x20  bool activaS{n} = activaL{n};\n\
                 \x20  bool entradaL{n} = (c{n}ok2 && c{n}a2 <= c{n}media2 && activaL{n});\n\
                 \x20  bool salidaL{n} = (c{n}ok1 && c{n}ok2 && c{n}a2 >= c{n}media2 && c{n}a1 < c{n}media1);\n",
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
    // Solo se gestiona la posicion propia (magic + simbolo). Una apertura
    // rechazada se registra y no se reintenta: podria duplicar posicion.
    // Un cierre rechazado se reintenta en ticks siguientes sobre el mismo
    // ticket: cerrar lo ya cerrado no abre nada, es seguro.
    let apertura = match dir {
        Direction::Long => r#"   if (nuevaVela && !inPos && enter && !exitL)
   {
      if (AccountInfoInteger(ACCOUNT_MARGIN_MODE) == ACCOUNT_MARGIN_MODE_RETAIL_NETTING
          && HayPosicionAjena())
      {
         Print("SophieQuant: cuenta netting con una posicion ajena en el simbolo. No se abre para no mezclarla.");
      }
      else
      {
         double ask = SymbolInfoDouble(_Symbol, SYMBOL_ASK);
         double distMin = DistanciaMinimaStop();
         double distSl = MathMax(sl, distMin);
         double distTp = (tp > 0.0) ? MathMax(tp, distMin) : 0.0;
         if (distSl > sl || (tp > 0.0 && distTp > tp))
            PrintFormat("SophieQuant: stop/objetivo alejados a la distancia minima del broker (%.5f).", distMin);
         double lotes = CalcularLotes(distSl);
         if (lotes > 0.0)
         {
            if (trade.Buy(lotes, _Symbol, 0.0,
                      NormalizePrice(ask - distSl),
                      (distTp > 0.0) ? NormalizePrice(ask + distTp) : 0.0))
               distanciaTrailing = InpTrailAtr * atrCur;
            ComprobarResultado("Apertura de compra");
         }
      }
   }"#,
        Direction::Short => r#"   if (nuevaVela && !inPos && enter && !exitL)
   {
      if (AccountInfoInteger(ACCOUNT_MARGIN_MODE) == ACCOUNT_MARGIN_MODE_RETAIL_NETTING
          && HayPosicionAjena())
      {
         Print("SophieQuant: cuenta netting con una posicion ajena en el simbolo. No se abre para no mezclarla.");
      }
      else
      {
         double bid = SymbolInfoDouble(_Symbol, SYMBOL_BID);
         double distMin = DistanciaMinimaStop();
         double distSl = MathMax(sl, distMin);
         double distTp = (tp > 0.0) ? MathMax(tp, distMin) : 0.0;
         if (distSl > sl || (tp > 0.0 && distTp > tp))
            PrintFormat("SophieQuant: stop/objetivo alejados a la distancia minima del broker (%.5f).", distMin);
         double lotes = CalcularLotes(distSl);
         if (lotes > 0.0)
         {
            if (trade.Sell(lotes, _Symbol, 0.0,
                       NormalizePrice(bid + distSl),
                       (distTp > 0.0) ? NormalizePrice(bid - distTp) : 0.0))
               distanciaTrailing = InpTrailAtr * atrCur;
            ComprobarResultado("Apertura de venta");
         }
      }
   }"#,
    };
    let trailing = match dir {
        Direction::Long => r#"   if (inPos && InpTrailAtr > 0.0 && PositionSelectByTicket(ticket))
   {
      double bid = SymbolInfoDouble(_Symbol, SYMBOL_BID);
      double distTrail = (distanciaTrailing > 0.0) ? distanciaTrailing : InpTrailAtr * atrCur;
      double nuevoSl = NormalizePrice(bid - distTrail);
      double slActual = PositionGetDouble(POSITION_SL);
      // no acercar el stop mas de lo que el broker permite
      if (nuevoSl > slActual && bid - nuevoSl >= DistanciaMinimaStop())
      {
         trade.PositionModify(ticket, nuevoSl, PositionGetDouble(POSITION_TP));
         ComprobarResultado("Trailing stop");
      }
   }"#,
        Direction::Short => r#"   if (inPos && InpTrailAtr > 0.0 && PositionSelectByTicket(ticket))
   {
      double ask = SymbolInfoDouble(_Symbol, SYMBOL_ASK);
      double distTrail = (distanciaTrailing > 0.0) ? distanciaTrailing : InpTrailAtr * atrCur;
      double nuevoSl = NormalizePrice(ask + distTrail);
      double slActual = PositionGetDouble(POSITION_SL);
      if ((slActual == 0.0 || nuevoSl < slActual)
          && nuevoSl - ask >= DistanciaMinimaStop())
      {
         trade.PositionModify(ticket, nuevoSl, PositionGetDouble(POSITION_TP));
         ComprobarResultado("Trailing stop");
      }
   }"#,
    };
    format!(
        r#"{apertura}
   if (nuevaVela && inPos && exitL)
      cierrePendiente = true;
   if (cierrePendiente)
   {{
      if (!inPos)
         cierrePendiente = false;
      else
      {{
         trade.PositionClose(ticket);
         if (ComprobarResultado("Cierre por senal"))
            cierrePendiente = false;
      }}
   }}
{trailing}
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
        let code = strategy_code_rule(Platform::Mql5, "una", &una, &EngineCfg::default(), &ExportContext::default()).unwrap();
        assert!(code.contains("Condiciones de entrada: 1 de 3"));
        assert!(code.contains("bool PatronMartillo()"));
        assert!(code.contains("bool PatronEstrellaFugaz()"), "el contrario cierra");
        assert!(code.contains("bool enter = (activa1) && (entrada1);"));

        let dos = Rule::new(Direction::Long, vec![
            Condition::PriceVsEma { period: 50 },
            Condition::Pattern { pattern: Pattern::BullishEngulfing },
        ]).unwrap();
        let code = strategy_code_rule(Platform::Mql5, "dos", &dos, &EngineCfg::default(), &ExportContext::default()).unwrap();
        assert!(code.contains("Condiciones de entrada: 2 de 3"));
        assert!(code.contains("bool enter = (activa1 && activa2) && (entrada1 || entrada2);"));
        assert!(code.contains("bool PatronEngulfingAlcista()"));
        assert!(code.contains("bool PatronEngulfingBajista()"));

        let tres = Rule::new(Direction::Short, vec![
            Condition::MacdCross { fast: 12, slow: 26, signal: 9 },
            Condition::CciReversion { period: 14, low: -100.0, high: 100.0 },
            Condition::Pattern { pattern: Pattern::EveningStar },
        ]).unwrap();
        let code = strategy_code_rule(Platform::Mql5, "tres", &tres, &EngineCfg::default(), &ExportContext::default()).unwrap();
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
        let err = strategy_code_rule(Platform::Mql5, "mala", &mala, &EngineCfg::default(), &ExportContext::default()).unwrap_err();
        assert!(err.contains("máximo 3"), "{err}");
    }

    #[test]
    fn todo_el_catalogo_tiene_traduccion_mql5() {
        for dir in [Direction::Long, Direction::Short] {
            for cond in Rule::catalog(dir) {
                let rule = Rule::new(dir, vec![cond.clone()]).unwrap();
                let code = strategy_code_rule(Platform::Mql5, "cat", &rule, &EngineCfg::default(), &ExportContext::default())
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
        assert!(code.contains("NormalizePrice(bid + distSl)"), "SL encima");
        assert!(code.contains("NormalizePrice(bid - distTp)"), "TP debajo");
        assert!(code.contains("Direccion: Venta"));
        // espejo: en venta la entrada es la salidaL del cruce (cruce bajista)
        assert!(code.contains("bool entrada1 = salidaL1;"), "entrada short espejo");
        assert!(code.contains("bool salida1 = entradaL1;"), "cierre short espejo");
        assert!(code.contains("InpTrailAtr          = 0.0;"));
        assert!(code.contains("nuevoSl < slActual"), "trailing short solo baja el stop");
    }

    #[test]
    fn export_registra_demo_automatico_en_fichero_comun() {
        let code = strategy_code(Platform::Mql5, "S001", Template::MaCross, [12.0, 48.0, 0.0], Direction::Short);
        assert!(code.contains("OnTradeTransaction"), "registra deals al ejecutarse");
        assert!(code.contains(r"SophieQuant\\demo.csv"), "fichero comun en MQL5/Files/SophieQuant: {code}");
        assert!(!code.contains("demo_"), "ya no hay fichero por magic");
        assert!(code.contains("FILE_SHARE_READ | FILE_SHARE_WRITE"), "apertura compartida entre EA");
        assert!(code.contains("Sleep(50)"), "reintentos breves si esta ocupado");
        assert!(code.contains("InpMagic, _Symbol"), "cada linea lleva magic y simbolo");
        assert!(code.contains("RegistrarDemo(\"rechazo\""), "los rechazos tambien se registran");
        assert!(code.contains("DEAL_PROFIT") && code.contains("DEAL_SWAP")
            && code.contains("DEAL_COMMISSION"), "beneficio real de MT5");
    }

    #[test]
    fn export_long_sigue_comprando_como_siempre() {
        let code = strategy_code(Platform::Mql5, "S001", Template::MaCross, [12.0, 48.0, 0.0], Direction::Long);
        assert!(code.contains("trade.Buy("));
        assert!(!code.contains("trade.Sell("));
        assert!(code.contains("NormalizePrice(ask - distSl)"));
        assert!(code.contains("NormalizePrice(ask + distTp)"));
        let v = verification(Template::MaCross, [12.0, 48.0, 0.0], &EngineCfg::default(), Direction::Short);
        assert_eq!(v["direccion"], "short");
        assert!(v.to_string().contains("stop encima de la entrada"));
    }
    /// Contrato motor/EA de la estrategia del contraste de paridad del
    /// 2026-12-30 (Volatilidad ATR 12/52 + Harami alcista, compra): misma
    /// media del ATR incluyendo la vela cerrada actual, mismo Harami sobre
    /// velas cerradas, salida por Harami bajista o ATR bajo su media,
    /// trailing fijado al abrir y sin guarda arbitraria de 450 velas.
    #[test]
    fn paridad_atr_harami_motor_y_ea_dic_en_lo_mismo() {
        use crate::engine::rule::Pattern;
        let regla = Rule::new(Direction::Long, vec![
            Condition::AtrVolatility { period: 12, lookback: 52 },
            Condition::Pattern { pattern: Pattern::BullishHarami },
        ]).unwrap();
        let code = strategy_code_rule(
            Platform::Mql5, "ATR Harami", &regla, &EngineCfg::default(), &ctx(9)).unwrap();
        // media del ATR: shifts 1..=52 (incluye la última cerrada), como el
        // SmaState del motor; la anterior, shifts 2..=53
        assert!(code.contains("for (int k = 1; k <= (int)InpC1P2; k++)"), "{code}");
        assert!(code.contains("for (int k = 2; k <= (int)InpC1P2 + 1; k++)"));
        assert!(code.contains("EMPTY_VALUE) c1ok1 = false"),
            "sin historial no se suma EMPTY_VALUE a la media");
        // Harami alcista entra y el bajista sale, sobre velas cerradas
        assert!(code.contains("bool PatronHaramiAlcista()"));
        assert!(code.contains("bool PatronHaramiBajista()"));
        assert!(code.contains("iOpen(_Symbol, PERIOD_CURRENT, 2)"));
        assert!(code.contains("bool salida2 = salidaL2;"));
        // solo compra: las ventas del informe son cierres, no posiciones
        assert!(code.contains("trade.Buy(") && !code.contains("trade.Sell("));
        // divergencias corregidas el 2026-12-30
        assert!(!code.contains("iBars(_Symbol, PERIOD_CURRENT) < 450"));
        assert!(code.contains("distanciaTrailing = InpTrailAtr * atrCur;"));
        assert!(code.contains("double distTrail = (distanciaTrailing > 0.0)"));
        // checklist de comparación con el Tester
        let v = verification_rule("ATR Harami", &regla, &EngineCfg::default(), &ctx(9));
        let checklist = v["checklist"].to_string();
        assert!(checklist.contains("Retrasos a 0 ms"), "{checklist}");
        assert!(checklist.contains("incluidos los cierres"), "{checklist}");
    }

    fn ctx(id: i64) -> ExportContext {
        ExportContext { strategy_id: Some(id), symbol: "GBPUSD".into(), timeframe: "h1".into() }
    }

    #[test]
    fn h7_magic_estable_por_estrategia_y_distinto_entre_ellas() {
        let regla = Rule::new(Direction::Long, vec![Condition::PriceVsEma { period: 50 }]).unwrap();
        let otra = Rule::new(Direction::Long, vec![Condition::PriceVsEma { period: 20 }]).unwrap();
        // misma estrategia, regla editada: el magic no cambia, así el EA
        // nuevo sigue viendo las posiciones del anterior
        assert_eq!(magic_number(&ctx(7), "a", &regla), magic_number(&ctx(7), "a", &otra));
        assert_ne!(magic_number(&ctx(7), "a", &regla), magic_number(&ctx(8), "a", &regla));
        let code = strategy_code_rule(Platform::Mql5, "a", &regla, &EngineCfg::default(), &ctx(7)).unwrap();
        assert!(code.contains("input long   InpMagic             = 910000007;"), "{code}");
        assert!(code.contains("trade.SetExpertMagicNumber(InpMagic);"));
        assert!(code.contains("PositionGetInteger(POSITION_MAGIC) == InpMagic"));
        assert!(code.contains("ulong TicketPropio()"));
        assert!(!code.contains("PositionSelect(_Symbol)"), "nada de mirar cualquier posición del símbolo");
        assert!(code.contains("trade.PositionClose(ticket)"));
        assert!(code.contains("trade.PositionModify(ticket,"));
        assert!(code.contains("ACCOUNT_MARGIN_MODE_RETAIL_NETTING"));
        assert!(code.contains("HayPosicionAjena()"));
    }

    #[test]
    fn h7_hash_cambia_con_regla_y_configuracion() {
        let cfg = EngineCfg::default();
        let r1 = Rule::new(Direction::Long, vec![Condition::PriceVsEma { period: 50 }]).unwrap();
        let r2 = Rule::new(Direction::Long, vec![Condition::PriceVsEma { period: 51 }]).unwrap();
        assert_eq!(strategy_hash(&ctx(7), &r1, &cfg), strategy_hash(&ctx(7), &r1, &cfg));
        assert_ne!(strategy_hash(&ctx(7), &r1, &cfg), strategy_hash(&ctx(7), &r2, &cfg));
        let mut cfg2 = cfg.clone();
        cfg2.fixed_lots = 0.2;
        assert_ne!(strategy_hash(&ctx(7), &r1, &cfg), strategy_hash(&ctx(7), &r1, &cfg2));
        let code = strategy_code_rule(Platform::Mql5, "a", &r1, &cfg, &ctx(7)).unwrap();
        assert!(code.contains(&strategy_hash(&ctx(7), &r1, &cfg)));
        assert!(code.contains("Simbolo esperado: GBPUSD"));
        assert!(code.contains("Temporalidad esperada: H1"));
        assert!(code.contains("input string InpSimboloEsperado   = \"GBPUSD\";"));
        assert!(code.contains("input string InpTimeframeEsperado = \"H1\";"));
        assert!(code.contains("simbolo incorrecto"));
        assert!(code.contains("return INIT_FAILED;"));
    }

    #[test]
    fn h7_lotaje_por_riesgo_y_limites() {
        // equity 10000, riesgo 1% = 100; stop 0.0020, tick 0.00001 vale 1
        // por lote: pérdida por lote 200 -> 0.5 lotes
        assert_eq!(calcular_lotes(1.0, 10_000.0, 0.0020, 1.0, 0.00001, 0.1, 0.01, 50.0, 0.01), Some(0.5));
        // redondea hacia abajo al paso
        assert_eq!(calcular_lotes(1.0, 10_000.0, 0.0030, 1.0, 0.00001, 0.1, 0.01, 50.0, 0.01), Some(0.33));
        // bajo el mínimo: no operar
        assert_eq!(calcular_lotes(0.01, 100.0, 0.0020, 1.0, 0.00001, 0.1, 0.01, 50.0, 0.01), None);
        // fijo normalizado y limitado al máximo
        assert_eq!(calcular_lotes(0.0, 10_000.0, 0.0020, 1.0, 0.00001, 0.105, 0.01, 50.0, 0.01), Some(0.10));
        assert_eq!(calcular_lotes(0.0, 10_000.0, 0.0020, 1.0, 0.00001, 99.0, 0.01, 50.0, 0.01), Some(50.0));
        assert_eq!(calcular_lotes(0.0, 10_000.0, 0.0020, 1.0, 0.00001, 0.001, 0.01, 50.0, 0.01), None);
        // el EA lleva el mismo criterio y los límites del broker
        let r = Rule::new(Direction::Short, vec![
            Condition::MacdCross { fast: 12, slow: 26, signal: 9 },
            Condition::CciReversion { period: 14, low: -100.0, high: 100.0 },
            Condition::Pattern { pattern: Pattern::EveningStar },
        ]).unwrap();
        let code = strategy_code_rule(Platform::Mql5, "tres", &r, &EngineCfg::default(), &ctx(9)).unwrap();
        for trozo in ["InpRiesgoPct", "SYMBOL_VOLUME_MIN", "SYMBOL_VOLUME_MAX",
                      "SYMBOL_VOLUME_STEP", "SYMBOL_TRADE_TICK_VALUE",
                      "queda bajo el minimo del broker", "double CalcularLotes("] {
            assert!(code.contains(trozo), "falta {trozo}");
        }
    }

    #[test]
    fn h7_rechazos_visibles_y_distancia_minima() {
        let r = Rule::new(Direction::Long, vec![Condition::PriceVsEma { period: 50 }]).unwrap();
        let code = strategy_code_rule(Platform::Mql5, "a", &r, &EngineCfg::default(), &ctx(3)).unwrap();
        for trozo in ["ComprobarResultado(\"Apertura de compra\")",
                      "ComprobarResultado(\"Cierre por senal\")",
                      "ComprobarResultado(\"Trailing stop\")",
                      "trade.ResultRetcodeDescription()",
                      "SYMBOL_TRADE_STOPS_LEVEL",
                      "cierrePendiente"] {
            assert!(code.contains(trozo), "falta {trozo}");
        }
        let v = verification_rule("a", &r, &EngineCfg::default(), &ctx(3));
        // contrato con la interfaz: parametros siempre presente (su
        // ausencia dejó Exportar en negro el 2026-12-28)
        assert_eq!(v["parametros"]["c1p1"], 50.0);
        assert!(v["parametros"]["slAtr"].is_number());
        assert_eq!(v["magic"], 910000003);
        assert_eq!(v["simbolo"], "GBPUSD");
        assert_eq!(v["timeframe"], "h1");
        assert!(v["hash"].as_str().unwrap().len() == 16);
        let texto = v.to_string();
        assert!(texto.contains("MetaEditor"));
        assert!(texto.contains("ticks reales"));
        assert!(texto.contains("netting"));
        assert!(texto.contains("no garantiza rentabilidad"));
    }

}
