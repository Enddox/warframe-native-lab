#!/usr/bin/env python3
"""
Actualiza las tablas de armas de la app nativa Rust (Warframe Native Lab) desde la
WARFRAME Wiki.

Descarga el CSV de comparacion de armas (Primary, Secondary, Melee y Robotic) mediante
la Action API (Scribunto) y escribe los JSON embebidos en `assets/data/`:

    assets/data/primary_weapons.json
    assets/data/secondary_weapons.json
    assets/data/melee_weapons.json
    assets/data/robotic_weapons.json

`Robotic` es el slot que usa la wiki para las armas de centinela/companero
(Verglas Prime, Sweeper Prime, Cryotra, Artax, Deconstructor...). El modulo
`Module:Weapons/csv` las sirve con `_csvGunComparisonTable('Robotic')`, que lee la
particion `Module:Weapons/data/companion`. Los campos se normalizan al mismo esquema
que el resto de tablas.

El esquema coincide con el que consume `warframe-core` (`source`, `api`, `dataset`,
`downloaded_at_utc`, `count`, `weapons`) y se guarda minificado (una sola linea),
igual que el snapshot original.

Requisito:
    python -m pip install requests

Uso (desde cualquier carpeta):
    python scripts/update_weapons.py                 # actualiza todas las tablas
    python scripts/update_weapons.py --slot Robotic  # solo una
    python scripts/update_weapons.py --dry-run       # descarga y muestra el diff sin escribir
    python scripts/update_weapons.py --check         # sale con codigo 1 si hay cambios

Tras actualizar, recompila la app (los JSON van embebidos con include_str!) y pasa
los tests:

    cargo test --workspace
    cargo build --release -p warframe-native
"""

import argparse
import csv
import html
import io
import json
import os
import re
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import quote

import requests

API_URL = "https://wiki.warframe.com/api.php"
USER_AGENT = "WarframeNativeLabDataUpdater/1.0 (personal research script)"
SOURCE_URL = "https://wiki.warframe.com/w/Weapon_Comparison/CSV"

SLOTS = {
    "Primary": {
        "file": "primary_weapons.json",
        "dataset": "Primary Weapon Comparison",
        "question": "= require('Module:Weapons/csv')._csvGunComparisonTable('Primary')",
    },
    "Secondary": {
        "file": "secondary_weapons.json",
        "dataset": "Secondary Weapon Comparison",
        "question": "= require('Module:Weapons/csv')._csvGunComparisonTable('Secondary')",
    },
    "Melee": {
        "file": "melee_weapons.json",
        "dataset": "Melee Weapon Comparison",
        "question": "= require('Module:Weapons/csv')._csvMeleeComparisonTable()",
    },
    "Robotic": {
        "file": "robotic_weapons.json",
        "dataset": "Robotic Weapon Comparison",
        "question": "= require('Module:Weapons/csv')._csvGunComparisonTable('Robotic')",
    },
}


def get_csrf_token(session: requests.Session) -> str:
    response = session.get(
        API_URL,
        params={"action": "query", "format": "json", "meta": "tokens", "type": "csrf"},
        timeout=30,
    )
    response.raise_for_status()
    payload = response.json()
    try:
        return payload["query"]["tokens"]["csrftoken"]
    except (KeyError, TypeError):
        raise RuntimeError(
            "La API no devolvio un token CSRF. Respuesta: "
            + json.dumps(payload, ensure_ascii=False)[:1000]
        )


def fetch_csv(session: requests.Session, token: str, question: str) -> str:
    response = session.post(
        API_URL,
        data={
            "action": "scribunto-console",
            "format": "json",
            "title": "Module:Weapons/csv",
            "content": "",
            "question": question,
            "clear": "1",
            "token": token,
        },
        timeout=120,
    )
    response.raise_for_status()
    payload = response.json()
    if payload.get("type") == "error" or payload.get("error"):
        raise RuntimeError(
            "La API de la wiki devolvio un error: "
            + json.dumps(payload, ensure_ascii=False)[:2000]
        )
    csv_text = payload.get("return")
    if not isinstance(csv_text, str) or not csv_text.strip():
        raise RuntimeError(
            "La API no devolvio el CSV esperado. Respuesta: "
            + json.dumps(payload, ensure_ascii=False)[:2000]
        )
    return csv_text


def csv_to_records(csv_text: str) -> tuple[list[dict], list[str]]:
    csv_text = csv_text.lstrip("\ufeff\r\n\t ")
    reader = csv.reader(io.StringIO(csv_text))
    try:
        header = [h.strip() for h in next(reader)]
    except StopIteration:
        raise RuntimeError("El CSV no contiene una fila de encabezados.")

    # Some ForcedProcs cells contain commas and split into extra cells; join them back.
    forced_idx = header.index("ForcedProcs") if "ForcedProcs" in header else None
    records: list[dict] = []
    for cells in reader:
        extra = len(cells) - len(header)
        if extra > 0 and forced_idx is not None:
            cells = (
                cells[:forced_idx]
                + [" ".join(cells[forced_idx : forced_idx + extra + 1])]
                + cells[forced_idx + extra + 1 :]
            )
        cleaned = {
            key: (cells[n].strip() if n < len(cells) else "")
            for n, key in enumerate(header)
        }
        if any(value != "" for value in cleaned.values()):
            records.append(cleaned)

    if not records:
        raise RuntimeError(
            "Se recibieron encabezados, pero no se detectaron filas de armas. "
            "Comprueba si la wiki cambio el formato de su CSV."
        )
    return records, header


def row_key(row: dict) -> tuple[str, str, str]:
    return (
        str(row.get("Name", "")),
        str(row.get("AttackName", "")),
        str(row.get("Slot", "")),
    )


def wiki_url(name: str) -> str:
    """Wiki page URL used by the app when the CSV no longer includes a `Wiki` column."""
    base = re.sub(r" \(.*\)$", "", name).strip().replace(" ", "_")
    return "https://wiki.warframe.com/w/" + quote(base, safe="_!.'()")


def strip_html(text: str) -> str:
    text = re.sub(r"<[^>]+>", "", text)
    text = html.unescape(text).replace("\xa0", " ")
    return " ".join(text.split())


def normalize_records(
    records: list[dict], old_doc: dict | None
) -> list[dict]:
    """Adapt the current wiki CSV schema to the schema embedded in the app.

    The wiki CSV renamed `ForcedProcs` to `ForcedProcsPlainText` (plain text, moved
    earlier) and dropped the `Wiki` column. We restore the original field order,
    keep the previous HTML `ForcedProcs` when its stripped text is unchanged, and
    reuse/derive the `Wiki` URL.
    """
    old_rows = (old_doc or {}).get("weapons", []) or []
    old_map = {row_key(r): r for r in old_rows}
    old_fields = list(old_rows[0].keys()) if old_rows else None
    out: list[dict] = []
    for raw in records:
        r = dict(raw)
        if "ForcedProcsPlainText" in r:
            plain = r.pop("ForcedProcsPlainText")
            r["ForcedProcs"] = plain
        prev = old_map.get(row_key(r))
        if prev is not None:
            prev_forced = str(prev.get("ForcedProcs", ""))
            new_forced = str(r.get("ForcedProcs", ""))
            if "<" in prev_forced and strip_html(prev_forced) == " ".join(new_forced.split()):
                r["ForcedProcs"] = prev_forced
        if not r.get("Wiki"):
            r["Wiki"] = (prev or {}).get("Wiki") or wiki_url(str(r.get("Name", "")))
        if old_fields:
            ordered = {k: r.get(k, "") for k in old_fields}
            for k, v in r.items():
                if k not in ordered:
                    ordered[k] = v
            r = ordered
        out.append(r)
    return out


def describe_diff(old_doc: dict | None, new_doc: dict) -> list[str]:
    if not old_doc:
        return [f"archivo nuevo: {new_doc['count']} filas"]
    old_rows = old_doc.get("weapons", [])
    new_rows = new_doc["weapons"]
    old_map = {row_key(r): r for r in old_rows}
    new_map = {row_key(r): r for r in new_rows}
    added = [k for k in new_map if k not in old_map]
    removed = [k for k in old_map if k not in new_map]
    changed = [
        k
        for k in new_map
        if k in old_map and old_map[k] != new_map[k]
    ]
    old_fields = list(old_rows[0].keys()) if old_rows else []
    new_fields = list(new_rows[0].keys()) if new_rows else []
    lines = [
        f"filas: {len(old_rows)} -> {len(new_rows)} "
        f"(+{len(added)} / -{len(removed)} / ~{len(changed)})"
    ]
    if old_fields != new_fields:
        lines.append(f"columnas: {old_fields} -> {new_fields}")
    def sample(keys):
        names = sorted({f"{k[0]} [{k[1]}]" for k in keys})
        shown = ", ".join(names[:12])
        more = "" if len(names) <= 12 else f" ... (+{len(names) - 12})"
        return shown + more
    if added:
        lines.append("  nuevas: " + sample(added))
    if removed:
        lines.append("  eliminadas: " + sample(removed))
    if changed:
        lines.append("  modificadas: " + sample(changed))
        field_counts: dict[str, int] = {}
        for k in changed:
            old_row = old_map[k]
            new_row = new_map[k]
            for field in new_row:
                if old_row.get(field) != new_row.get(field):
                    field_counts[field] = field_counts.get(field, 0) + 1
        top = sorted(field_counts.items(), key=lambda kv: -kv[1])[:12]
        if top:
            lines.append(
                "  campos modificados: " + ", ".join(f"{f} x{n}" for f, n in top)
            )
    return lines


def write_json_atomic(path: Path, doc: dict) -> None:
    text = json.dumps(doc, ensure_ascii=False, separators=(",", ":"))
    fd, tmp = tempfile.mkstemp(prefix=path.name + ".", suffix=".tmp", dir=str(path.parent))
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(text)
        os.replace(tmp, path)
    except BaseException:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def main() -> int:
    default_data = Path(__file__).resolve().parent.parent / "assets" / "data"
    parser = argparse.ArgumentParser(
        description="Actualiza assets/data/*_weapons.json de Warframe Native Lab desde la wiki."
    )
    parser.add_argument(
        "--slot",
        choices=[*SLOTS, "all"],
        default="all",
        help="Tabla a actualizar (por defecto: all).",
    )
    parser.add_argument(
        "--data-dir",
        default=str(default_data),
        help="Carpeta de datos (por defecto: assets/data del repo).",
    )
    parser.add_argument("--dry-run", action="store_true", help="No escribe los JSON.")
    parser.add_argument(
        "--check",
        action="store_true",
        help="No escribe; devuelve codigo 1 si alguna tabla cambiaria.",
    )
    args = parser.parse_args()

    data_dir = Path(args.data_dir)
    slots = list(SLOTS) if args.slot == "all" else [args.slot]
    session = requests.Session()
    session.headers.update({"User-Agent": USER_AGENT})

    any_change = False
    try:
        print("Obteniendo token de la wiki...")
        token = get_csrf_token(session)
        for slot in slots:
            cfg = SLOTS[slot]
            path = data_dir / cfg["file"]
            print(f"\n[{slot}] Descargando CSV de la wiki...")
            csv_text = fetch_csv(session, token, cfg["question"])
            records, _header = csv_to_records(csv_text)
            old_doc = None
            if path.exists():
                try:
                    old_doc = json.loads(path.read_text(encoding="utf-8"))
                except (OSError, ValueError) as exc:
                    print(f"  aviso: no se pudo leer {path.name}: {exc}")
            records = normalize_records(records, old_doc)
            new_doc = {
                "source": SOURCE_URL,
                "api": API_URL,
                "dataset": cfg["dataset"],
                "downloaded_at_utc": datetime.now(timezone.utc).isoformat(),
                "count": len(records),
                "weapons": records,
            }
            changed = old_doc is None or old_doc.get("weapons") != records
            any_change = any_change or changed
            print(f"[{slot}] {path}")
            for line in describe_diff(old_doc, new_doc):
                print("  " + line)
            if not changed:
                print("  sin cambios en las filas (se conserva el archivo actual).")
                continue
            if args.dry_run or args.check:
                print("  (no escrito: --dry-run/--check)")
            else:
                write_json_atomic(path, new_doc)
                print(f"  escrito {path.name} ({path.stat().st_size} bytes)")
        print()
        if args.check and any_change:
            print("Hay cambios pendientes en las tablas de armas.")
            return 1
        if not args.dry_run and not args.check and any_change:
            print("Datos actualizados. Recompila y prueba:")
            print("  cargo test --workspace")
            print("  cargo build --release -p warframe-native")
        elif not any_change:
            print("Todo estaba ya al dia.")
        return 0
    except requests.RequestException as exc:
        print(f"Error de conexion con la wiki: {exc}", file=sys.stderr)
        return 2
    except (ValueError, RuntimeError) as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
