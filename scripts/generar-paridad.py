#!/usr/bin/env python3
"""Genera src/data/parity.json, los datos de la pantalla S25 «Paridad».

Uso:  python3 scripts/generar-paridad.py

Origen de cada bloque (nada se inventa aquí):
- Puntuaciones, áreas, must-haves y pendientes: calculados con
  .claude/skills/replica-diff/parity.py sobre replica/features.csv.
  «Dentro del alcance» repite el cálculo excluyendo las 3 filas aplazadas
  por decisión del propietario (feeds Dukascopy/Yahoo y licencias por
  tiers), igual que replica/parity-scores.json y replica/parity.md.
- fuera_de_alcance: filas con clone=skip de la misma matriz.
- layout: 17,8/100, medido el 20-10-2026 con imgdiff.py contra el recorte
  público del original (replica/parity.md §1-2). No se recalcula aquí
  porque la captura de referencia no se distribuye en el repo.
- cadena_validacion: tabla de replica/parity.md §1 actualizada con lo
  construido después del diff (§4.bis y §5: editor que guarda y filtrado
  por cualquier métrica ya son reales).

El fichero generado SÍ se versiona: sin él, un clon limpio no compila
(la regla de .gitignore para datos locales está anclada a la raíz).
"""

import importlib.util
import json
import sys
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Filas excluidas del cálculo «dentro del alcance» (replica/parity.md §1).
APLAZADAS = ("Dukascopy", "Yahoo Finance", "Licencias por tiers")

# Medido el 20-10-2026 con imgdiff.py (replica/parity.md §1-2).
LAYOUT = {"puntuacion": 17.8}

# replica/parity.md §1 + §4.bis/§5 (editor y filtrado ya reales).
CADENA_VALIDACION = [
    {"paso": "Generar estrategias (genético)", "estado": "real"},
    {"paso": "Filtrar por cualquier métrica", "estado": "real"},
    {"paso": "Backtest con métricas completas", "estado": "real"},
    {"paso": "Retesteo en otro mercado", "estado": "real"},
    {"paso": "Refinador de estrategia", "estado": "real"},
    {"paso": "Optimizador simple y walk-forward", "estado": "real"},
    {"paso": "Matriz walk-forward", "estado": "real"},
    {"paso": "Monte Carlo (9 tests)", "estado": "real"},
    {"paso": "SPP (permutaciones de parámetros)", "estado": "real"},
    {"paso": "Perfil de optimización", "estado": "real"},
    {"paso": "Cartera y correlación", "estado": "real"},
    {"paso": "Laboratorio de análisis", "estado": "real"},
    {"paso": "Exportar a MQL4/MQL5", "estado": "real"},
    {"paso": "Editar estrategia sin código (guardado real)", "estado": "real"},
]


def cargar_parity():
    sys.dont_write_bytecode = True  # no tocar el __pycache__ versionado
    ruta = ROOT / ".claude/skills/replica-diff/parity.py"
    spec = importlib.util.spec_from_file_location("parity", ruta)
    modulo = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(modulo)
    return modulo


def main():
    parity = cargar_parity()
    filas = parity.load(str(ROOT / "replica/features.csv"))
    total = parity.score(filas)
    alcance = parity.score(
        [f for f in filas if not any(a in f["feature"] for a in APLAZADAS)]
    )

    datos = {
        "paridad_global": total["feature_score"],
        "paridad_alcance": alcance["feature_score"],
        "must_haves": {
            "hechos": total["must_have_done"],
            "total": total["must_have_total"],
        },
        "layout": LAYOUT,
        "fecha": date.today().strftime("%d-%m-%Y"),
        "generado_por": "scripts/generar-paridad.py (parity.py sobre replica/features.csv)",
        "funciones_contadas": total["counted"],
        "cadena_validacion": CADENA_VALIDACION,
        "areas": [
            {"area": a["area"], "score": a["score"]} for a in total["by_area"]
        ],
        "pendientes_must": [
            {"feature": m["feature"], "clone": m["clone"], "notes": m["notes"]}
            for m in total["missing"]
            if m["priority"] == "must"
        ],
        "fuera_de_alcance": [s["feature"] for s in total["skipped"]],
    }

    destino = ROOT / "src/data/parity.json"
    destino.parent.mkdir(parents=True, exist_ok=True)
    destino.write_text(
        json.dumps(datos, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(
        f"{destino.relative_to(ROOT)}: paridad {datos['paridad_global']}/100 "
        f"(alcance {datos['paridad_alcance']}), must-haves "
        f"{datos['must_haves']['hechos']}/{datos['must_haves']['total']}, "
        f"{datos['funciones_contadas']} funciones contadas"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
